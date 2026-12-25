//! Running a plugin's starlark code: the clock and context it sees, the run
//! that commits what it queued in one put whose commit names the plugin,
//! and the refusal it ends with.

use board_model::{Code, Fields, ObjectId, PluginCode, PluginName, Refusal, RefusalCode};
use board_plugin::Programs;
use board_plugin_runtime::{Ended, Limits, Reach, RunError, Runtime, Setup, function_name};
use serde_json::{Map, Value, json};

use super::load::{Loaded, Parsed, Shipped, holds_copy, refused, shipped_code, unrun_copy};
use super::served::Served;
use crate::{Host, PluginError};

/// What the caller of a run asks of it beside its input: the capability's
/// `timeout` from its manifest, which sets the evaluation deadline and the
/// call's ceiling as [`Limits::with_timeout`] does, the output schema the
/// returned value must pass before anything the run queued is committed,
/// and the programs the plugin's manifest declares, which `board.run`
/// starts.
#[derive(Clone, Copy, Debug, Default)]
pub struct Offered<'a> {
    pub timeout: Option<std::time::Duration>,
    pub output: Option<&'a Value>,
    pub programs: Option<&'a Programs>,
}

/// What a run returned.
#[derive(Debug)]
pub struct Ran {
    pub output: Value,
}

/// The local date at `seconds` after the epoch, `offset` seconds east of
/// UTC, for a day that starts `start` seconds after midnight.
fn today(seconds: i64, offset: i32, start: i64) -> Option<String> {
    let local = seconds
        .saturating_add(i64::from(offset))
        .saturating_sub(start);
    let at = jiff::Timestamp::from_second(local).ok()?;
    Some(at.to_zoned(jiff::tz::TimeZone::UTC).date().to_string())
}

/// `HH:MM`, when the day starts, as seconds after midnight; midnight when
/// unset or unreadable.
fn day_start(setting: Option<&str>) -> i64 {
    let parsed = setting.and_then(|text| {
        let (hours, minutes) = text.split_once(':')?;
        Some(hours.parse::<i64>().ok()? * 3600 + minutes.parse::<i64>().ok()? * 60)
    });
    parsed.unwrap_or(0)
}

/// The pinned clock: now, the local offset, when the day starts, and the
/// local date at which the person's day falls now.
fn clock(host: &dyn Host) -> Value {
    let settings = host.settings();
    let seconds = match settings
        .now
        .duration_since(std::time::SystemTime::UNIX_EPOCH)
    {
        Ok(after) => i64::try_from(after.as_secs()).unwrap_or(i64::MAX),
        Err(before) => -i64::try_from(before.duration().as_secs()).unwrap_or(i64::MAX),
    };
    let start = day_start(settings.day_start.as_deref());
    json!({
        "now": board_model::utc_seconds(settings.now),
        "utc_offset": settings.utc_offset,
        "day_start": settings.day_start,
        "today": today(seconds, settings.utc_offset, start),
    })
}

/// `ended` as Board's refusal, or as the plugin's own when the code
/// refused with a code under its name. A code under another name is
/// `board::plugin::bad_output`, keeping the code in `fields.code`, since a
/// plugin refuses only with its own codes. `blob` is the code blob of the
/// parsed code, which the `Board-Plugin:` trailer names; a parse refusal
/// has none, since the modules `main.star` loads are unknown until it
/// parses.
fn ended(code: &Loaded, blob: Option<&ObjectId>, ended: &Ended) -> Refusal {
    let mut fields = Map::new();
    let plugin = code.name.parse::<PluginName>().ok();
    if plugin.is_none() {
        fields.insert("name".to_owned(), json!(code.name));
    }
    if let Some(line) = ended.line() {
        fields.insert("line".to_owned(), json!(line));
    }
    if let Some(blob) = blob {
        fields.insert("blob".to_owned(), json!(blob.to_string()));
    }
    let at = (ended.line()).map_or_else(String::new, |line| format!(" (line {line})"));
    let message = format!("{ended}{at}");
    let text = ended.code();
    // A run error carries its Board code; a refusal carries the code the
    // plugin or the host gave, which may be the plugin's own.
    let board = match ended {
        Ended::Run(error) => Some(error.code()),
        Ended::Refused(_) => Code::parse(text),
    };
    let own = (plugin.as_ref()).and_then(|name| PluginCode::parse(name, text.to_owned()).ok());
    let typed = Fields {
        plugin,
        ..Fields::default()
    };
    let mut refusal = match (board, own) {
        (Some(board), _) => Refusal::new(board, message, &typed),
        // The plugin's own refusal keeps its message and the fields it named.
        (None, Some(own)) => match ended {
            Ended::Refused(refused) => {
                Refusal::plugin(own, refused.message.clone(), refused.fields.clone())
            }
            Ended::Run(_) => Refusal::plugin(own, message, Map::new()),
        },
        (None, None) => {
            fields.insert("code".to_owned(), json!(text));
            let message = format!(
                "{} refused with {text}, which is not under its own name {}::: {message}",
                code.name, code.name
            );
            Refusal::new(Code::PluginBadOutput, message, &Fields::default()).with_hint(format!(
                "refuse with a code under {}::, such as {}::run::invalid",
                code.name, code.name
            ))
        }
    };
    refusal.fields.extend(fields);
    if let Some(plugin) = &typed.plugin {
        refusal
            .fields
            .insert("plugin".to_owned(), json!(plugin.as_str()));
    }
    // A reach refusal takes its code's hint, which names the plugin; a
    // Board refusal inside the code keeps the hint Board gave it, and so
    // does a copy's undeclared write, since a copy cannot declare a type.
    let keeps = match ended {
        Ended::Refused(_) => true,
        Ended::Run(RunError::Reach { code: reach, .. }) => {
            code.record.customises.is_some() && *reach == Code::PluginUndeclaredWrite
        }
        Ended::Run(_) => false,
    };
    if keeps && let Some(hint) = ended.hint() {
        refusal = refusal.with_hint(hint);
    }
    refusal
}

/// The logical path of each mount in the board, as the rules plugin reads
/// them, so the reach check keeps a mounted board's `effects` and `orders`
/// out of reach, and foreign refs name a target in a mount.
pub(crate) const MOUNTS: &str = "SELECT e.logical FROM mounts m \
    JOIN entries e ON e.source = m.source AND e.path = m.path \
    WHERE e.logical IS NOT NULL";

fn mounts(host: &dyn Host) -> Result<Vec<String>, Box<Refusal>> {
    let report =
        (host.query(MOUNTS, crate::Limit::ALL)).map_err(|error| Box::new(error.refusal()))?;
    Ok((report.rows.iter())
        .filter_map(|row| row.first().and_then(Value::as_str).map(str::to_owned))
        .collect())
}

/// Warns with `code`, naming what the plugin's code did.
fn warn(host: &dyn Host, code: Code, message: String) {
    host.warn(&Refusal::new(code, message, &Fields::default()));
}

/// The limits of a run that `offered` asks for.
fn limits(offered: &Offered<'_>) -> Limits {
    match offered.timeout {
        Some(timeout) => Limits::default().with_timeout(timeout),
        None => Limits::default(),
    }
}

/// `code` parsed within `limits`, or the refusal its parse ends with.
fn parse(host: &dyn Host, code: &Loaded, limits: &Limits) -> Result<Parsed, Box<Refusal>> {
    super::load::program(host, code, limits)
        .map_err(|error| Box::new(ended(code, None, &Ended::Run(error.into()))))
}

/// Runs `code`'s `function` with `input`, and commits what it queued in
/// one put whose commit names the plugin and the blob of its code manifest
/// (docs/plugins/starlark.md, Writes). It writes only the types
/// [`super::writes`] gives, and its own `/plugins/<name>/data/`. Each line
/// it printed is a warning. The output is checked against `offered`'s
/// schema before the commit, so an output the schema refuses leaves nothing
/// written.
pub fn run(
    host: &dyn Host,
    (code, shipped): (&Loaded, &[&Shipped]),
    call: (&str, &Value),
    offered: Offered<'_>,
) -> Result<Ran, Box<Refusal>> {
    let limits = limits(&offered);
    let parsed = parse(host, code, &limits)?;
    run_parsed(host, (code, &parsed, shipped), call, offered, &limits)
}

/// [`run`], with `code` already parsed as `parsed`.
fn run_parsed(
    host: &dyn Host,
    (code, parsed, shipped): (&Loaded, &Parsed, &[&Shipped]),
    (function, input): (&str, &Value),
    offered: Offered<'_>,
    limits: &Limits,
) -> Result<Ran, Box<Refusal>> {
    let setup = Setup {
        reach: Reach {
            name: code.name.clone(),
            writes: super::writes(code, shipped),
            customises: code.record.customises.clone(),
            mounts: mounts(host)?,
        },
        clock: clock(host),
    };
    let mut served = Served {
        host,
        traced: (code.name.parse().ok()).map(|name| (name, parsed.blob)),
        plugin: &code.name,
        programs: offered.programs,
    };
    let function = function_name(function);
    let finished = (Runtime::board().serve(
        &parsed.program,
        &function,
        input,
        setup,
        limits,
        &mut served,
    ))
    .map_err(|error| Box::new(ended(code, Some(&parsed.blob), &error)))?;
    for line in &finished.printed {
        let message = format!("the plugin {} printed: {line}", code.name);
        warn(host, Code::PluginPrinted, message);
    }
    if let Some(schema) = offered.output {
        super::commands::admitted(schema, &finished.output, Code::PluginBadOutput, "output")?;
    }
    if !finished.writes.is_empty() {
        let name: PluginName = (code.name.parse()).map_err(|_| {
            Box::new(refused(
                Code::PluginCodeInvalid,
                format!(
                    "{} is not a plugin name, so its writes cannot be traced",
                    code.name
                ),
                &[("name", json!(code.name))],
                Some("name a plugin by a slug, such as tasks"),
            ))
        })?;
        let report = (host.put_traced(&finished.writes, &name, &parsed.blob))
            .map_err(|error| Box::new(writes_refused(error.refusal())))?;
        for warning in report.writes.iter().flat_map(|written| &written.warnings) {
            host.warn_written(&Refusal::new(
                warning.code,
                warning.message.clone(),
                &warning.fields,
            ));
        }
    }
    Ok(Ran {
        output: finished.output,
    })
}

/// Board's `refusal` of a call's queued writes. A stale put means another
/// writer changed a record the code read after it read it, and the code
/// read the board before it queued its writes, so the hint says to run the
/// command again, which reads the board afresh, in place of Board's hint to
/// put one record again. Board refuses a batch as invalid when a check of
/// `board.absent` finds a file, so its lines are read too.
pub(super) fn writes_refused(mut refusal: Refusal) -> Refusal {
    let stale = Code::PutStale.as_str();
    let lines = refusal.fields.get("refusals").and_then(Value::as_array);
    let every = lines
        .is_some_and(|lines| !lines.is_empty() && lines.iter().all(|line| line["code"] == stale));
    if refusal.code.as_str() == stale || every {
        refusal.hint = Some(
            "another writer changed a record this call read before its writes committed, so \
             nothing was written; run the same command again, which reads the board afresh"
                .to_owned(),
        );
    }
    refusal
}

/// `refusal` as the built-in plugin `plugin` gives it: its own code as it
/// is, and Board's as `<plugin>::board::refused` with the code in
/// `fields.code`, as docs/plugins/starlark/builtins.md describes a refusal
/// of a `board` command.
fn as_plugins(plugin: &str, refusal: Refusal) -> PluginError {
    let mut fields = refusal.fields;
    let code = match refusal.code {
        RefusalCode::Plugin(own) if own.as_str().starts_with(&format!("{plugin}::")) => {
            own.as_str().to_owned()
        }
        other => {
            fields.insert("code".to_owned(), json!(other.as_str()));
            format!("{plugin}::board::refused")
        }
    };
    PluginError {
        code,
        message: refusal.message,
        fields,
        hint: refusal.hint,
    }
}

/// Runs `shipped`'s capability `capability` with `input` from the shipped
/// source. When the board holds its own copy of the plugin's code at
/// `/plugins/<name>/`, it warns that the copy did not run and how to see
/// who added it; nothing a board holds runs here, whoever
/// started the call. A built-in plugin whose [`crate::Plugin::starlark`]
/// gives `shipped` calls this from its `call`, with the capability's
/// `timeout` and output schema from its manifest in `offered`.
pub fn run_shipped(
    host: &dyn Host,
    shipped: &Shipped,
    (capability, input): (&str, &Value),
    offered: Offered<'_>,
) -> Result<Value, PluginError> {
    let plugin = shipped.plugin;
    if holds_copy(host, plugin) {
        host.warn(&unrun_copy(plugin));
    }
    let ran = (|| {
        let code = shipped_code(shipped);
        let limits = limits(&offered);
        let parsed = parse(host, &code, &limits)?;
        let call = (capability, input);
        run_parsed(host, (&code, &parsed, &[shipped]), call, offered, &limits)
    })();
    ran.map(|ran| ran.output)
        .map_err(|refusal| as_plugins(plugin, *refusal))
}
