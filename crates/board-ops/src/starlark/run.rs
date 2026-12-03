//! Running a plugin's starlark code: the clock and context it sees, the run
//! that commits what it queued in one put whose commit names the plugin,
//! and the refusal it ends with.

use board_model::{Code, Fields, PluginCode, PluginName, Refusal, RefusalCode};
use board_plugin_code::{Ended, Limits, Program, Reach, Runtime, Setup, Tier};
use serde_json::{Map, Value, json};

use super::load::{Loaded, Shipped, in_board, record_path, refused, shipped_code, source_path};
use super::served::Served;
use crate::{Host, PluginError};

/// What the caller of a run asks of it beside its input: the capability's
/// `timeout` from its manifest, which raises the evaluation deadline as
/// [`Limits::with_timeout`] does, and the output schema the returned value
/// must pass before anything the run queued is committed.
#[derive(Clone, Copy, Debug, Default)]
pub struct Offered<'a> {
    pub timeout: Option<std::time::Duration>,
    pub output: Option<&'a Value>,
}

/// What a run returned, and the tier it ran in.
#[derive(Debug)]
pub struct Ran {
    pub output: Value,
    pub tier: Tier,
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
/// plugin refuses only with its own codes.
fn ended(code: &Loaded, ended: &Ended) -> Refusal {
    let mut fields = Map::new();
    let plugin = code.name.parse::<PluginName>().ok();
    if plugin.is_none() {
        fields.insert("name".to_owned(), json!(code.name));
    }
    if let Some(line) = ended.line() {
        fields.insert("line".to_owned(), json!(line));
    }
    if let Some(blob) = &code.blob {
        fields.insert("blob".to_owned(), json!(blob));
    }
    let at = (ended.line()).map_or_else(String::new, |line| format!(" (line {line})"));
    let message = format!("{ended}{at}");
    let text = ended.code();
    let own = (plugin.as_ref()).and_then(|name| PluginCode::parse(name, text.to_owned()).ok());
    let typed = Fields {
        plugin,
        ..Fields::default()
    };
    let mut refusal = match (Code::parse(text), own) {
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
    // A tier's refusal takes its code's hint, which names the plugin; a
    // Board refusal inside the code keeps the hint Board gave it.
    if let (Ended::Refused(_), Some(hint)) = (ended, ended.hint()) {
        refusal = refusal.with_hint(hint);
    }
    refusal
}

/// The logical path of each mount in the board, as the rules plugin reads
/// them, so the tier keeps a mounted board's `effects` and `orders` out of
/// reach.
const MOUNTS: &str = "SELECT e.logical FROM mounts m \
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

/// Runs `code`'s `function` with `input` in `tier`, and commits what it
/// queued in one put whose commit names the plugin and the blob of its
/// source. It writes only the types [`super::writes`] gives, and its own
/// `/plugins/<name>/data/`. Each line it printed is a warning. The output
/// is checked against `offered`'s schema before the commit, so an output the
/// schema refuses leaves nothing written.
pub fn run(
    host: &dyn Host,
    (code, shipped): (&Loaded, &[&Shipped]),
    tier: Tier,
    (function, input): (&str, &Value),
    offered: Offered<'_>,
) -> Result<Ran, Box<Refusal>> {
    let limits = match offered.timeout {
        Some(timeout) => Limits::default().with_timeout(timeout),
        None => Limits::default(),
    };
    let program = Program::parse(&source_path(&code.name), &code.source, &limits)
        .map_err(|error| Box::new(ended(code, &Ended::Run(error.into()))))?;
    let setup = Setup {
        reach: Reach {
            name: code.name.clone(),
            tier,
            writes: super::writes(code, shipped),
            mounts: mounts(host)?,
        },
        clock: clock(host),
    };
    let mut served = Served {
        host,
        traced: (code.name.parse().ok()).map(|name| (name, code.source.as_bytes())),
    };
    let function = function.replace('-', "_");
    let finished =
        (Runtime::board().serve(&program, &function, input, setup, &limits, &mut served))
            .map_err(|error| Box::new(ended(code, &error)))?;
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
                Some("name a plugin by a slug, such as schedules"),
            ))
        })?;
        (host.put_traced(&finished.writes, &name, code.source.as_bytes()))
            .map_err(|error| Box::new(error.refusal()))?;
    }
    Ok(Ran {
        output: finished.output,
        tier,
    })
}

/// `refusal` as the built-in plugin `plugin` gives it: its own code as it
/// is, and Board's as `<plugin>::board::refused` with the code in
/// `fields.code`, as [`PluginError::board_refused`] gives a refusal of a
/// `board` command.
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

/// Runs `shipped`'s capability `capability` with `input`: from the board's
/// copy when the board holds one, warning that it does and naming its blob
/// and tier, else from the shipped source in the owner tier. A built-in
/// plugin whose [`crate::Plugin::starlark`] gives `shipped` calls this from
/// its `call`, with the capability's `timeout` and output schema from its
/// manifest in `offered`.
pub fn run_shipped(
    host: &dyn Host,
    shipped: &Shipped,
    (capability, input): (&str, &Value),
    offered: Offered<'_>,
) -> Result<Value, PluginError> {
    let plugin = shipped.plugin;
    let ran = (|| {
        let (code, tier) = match in_board(host, plugin)? {
            Some(copy) => {
                let tier = super::tier(host, &copy, &[shipped])?;
                let message = format!(
                    "{plugin} runs the board's copy at {} (blob {}) in the {} tier",
                    record_path(plugin),
                    copy.blob.as_deref().unwrap_or("unknown"),
                    tier.as_str()
                );
                warn(host, Code::PluginCustomised, message);
                (copy, tier)
            }
            None => (shipped_code(shipped), Tier::Owner),
        };
        run(
            host,
            (&code, &[shipped]),
            tier,
            (capability, input),
            offered,
        )
    })();
    ran.map(|ran| ran.output)
        .map_err(|refusal| as_plugins(plugin, *refusal))
}
