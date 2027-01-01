//! Running a plugin's starlark code: the clock and context it sees, the run
//! that commits what it queued in one put whose commit names the plugin,
//! and the refusal it ends with.

use board_model::{
    CapabilityName, Code, Fields, ObjectId, PluginCode, PluginName, Refusal, RefusalCode,
};
use board_plugin::{Manifest, Programs};
use board_plugin_runtime::{Ended, Limits, Reach, RunError, Runtime, Setup, function_name};
use board_validate::Schema;
use serde_json::{Map, Value, json};

use super::load::{Loaded, Parsed, Shipped, holds_copy, refused, shipped_code, unrun_copy};
use super::served::Served;
use crate::{Host, PluginError};

/// The per-call options from a capability's manifest: timeout, output schema,
/// and declared programs for `board.run`.
#[derive(Clone, Copy, Debug, Default)]
pub struct Offered<'a> {
    pub timeout: Option<std::time::Duration>,
    pub output: Option<&'a Schema>,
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

/// `ended` as Board's refusal, or the plugin's own when it refused under its
/// own namespace; `blob` is the parsed code manifest's blob.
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
pub(crate) const MOUNTS: &str = "SELECT d.logical FROM main.mounts AS m \
    CROSS JOIN temp.reached AS r ON r.source = m.source \
    CROSS JOIN main.decided AS d ON d.key = r.key AND d.path = m.path \
    WHERE d.logical IS NOT NULL \
    UNION ALL \
    SELECT f.logical FROM main.mounts AS m \
    CROSS JOIN temp.fresh AS f ON f.source = m.source AND f.path = m.path \
    WHERE f.logical IS NOT NULL";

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

/// Runs `code`'s `function` with `input`, validating output against `offered`
/// before committing queued writes in one traced put.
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
    let finished = Runtime::shared_board()
        .serve(
            &parsed.program,
            &function,
            input,
            setup,
            limits,
            &mut served,
        )
        .map_err(|error| Box::new(ended(code, Some(&parsed.blob), &error)))?;
    for line in &finished.printed {
        warn(
            host,
            Code::PluginPrinted,
            format!("the plugin {} printed: {line}", code.name),
        );
    }
    if let Some(schema) = offered.output {
        schema.validate(&finished.output).map_err(|error| {
            let msg = format!("the output is refused by its schema: {error}");
            Box::new(refused(Code::PluginBadOutput, msg, &[], None))
        })?;
    }
    if !finished.writes.is_empty() {
        let name: PluginName = code.name.parse().map_err(|_| {
            let msg = format!(
                "{} is not a plugin name, so its writes cannot be traced",
                code.name
            );
            let hint = Some("name a plugin by a slug, such as tasks");
            Box::new(refused(
                Code::PluginCodeInvalid,
                msg,
                &[("name", json!(code.name))],
                hint,
            ))
        })?;
        let report = (host.put_traced(&finished.writes, &name, &parsed.blob))
            .map_err(|error| Box::new(writes_refused(error.refusal())))?;
        for w in report.writes.iter().flat_map(|written| &written.warnings) {
            host.warn_written(&Refusal::new(w.code, w.message.clone(), &w.fields));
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

/// Runs `code`'s `capability` as a plugin call, optionally warning when the
/// board holds an unrun legacy copy at `/plugins/<name>/`, and mapping any
/// refusal into a [`PluginError`].
fn run_plugin(
    host: &dyn Host,
    (code, shipped): (&Loaded, &[&Shipped]),
    call: (&str, &Value),
    offered: Offered<'_>,
    warn_copy: bool,
) -> Result<Value, PluginError> {
    let plugin = code.name.as_str();
    if warn_copy && holds_copy(host, plugin) {
        host.warn(&unrun_copy(plugin));
    }
    run(host, (code, shipped), call, offered)
        .map(|ran| ran.output)
        .map_err(|refusal| as_plugins(plugin, *refusal))
}

/// Runs `shipped`'s capability `capability` from shipped source, warning if
/// the board holds an unrun copy at `/plugins/<name>/`.
pub fn run_shipped(
    host: &dyn Host,
    shipped: &Shipped,
    call: (&str, &Value),
    offered: Offered<'_>,
) -> Result<Value, PluginError> {
    let code = shipped_code(shipped);
    run_plugin(host, (&code, &[shipped]), call, offered, true)
}

/// Runs `capability` of a folder plugin (`manifest`) through `code`, returning
/// `<name>::run::no_code` when `code` is `None`. `programs` are the declared
/// external programs the plugin may invoke, and `warn_copy` controls whether
/// an unrun legacy copy at `/plugins/<name>/plugin` emits a warning.
pub(crate) fn call_loaded(
    host: &dyn Host,
    manifest: &Manifest,
    code: Option<(&Loaded, &[&Shipped])>,
    (capability, input): (&CapabilityName, &Value),
    programs: Option<&Programs>,
    warn_copy: bool,
) -> Result<Value, PluginError> {
    let Some(code) = code else {
        return Err(PluginError {
            code: format!("{}::run::no_code", manifest.name),
            message: format!(
                "{} ships no main.star, so it runs no capability {capability}",
                manifest.name
            ),
            fields: Map::new(),
            hint: None,
        });
    };
    let found = (manifest.capabilities.iter()).find(|offered| offered.name == *capability);
    let offered = Offered {
        timeout: found.and_then(|offered| offered.timeout),
        output: found.map(|offered| &offered.output),
        programs,
    };
    run_plugin(host, code, (capability.as_str(), input), offered, warn_copy)
}
