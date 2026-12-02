//! A plugin's starlark code as Board finds it: shipped in the binary by a
//! built-in plugin, or copied or written into the board at
//! `/plugins/<name>/plugin` and `/plugins/<name>/main.star`, with the tier
//! it runs in.

use board_model::{Code, Fields, LogicalPath, Object, PluginName, Refusal, canonical_json};
use board_plugin_code::Tier;
use serde_json::{Value, json};

use super::record::{PluginRecord, copied};
use crate::{Host, Shown};

/// The starlark code a built-in plugin ships: the plugin it runs for, its
/// source, what `board plugin copy` writes in its record, the functions
/// `board plugin check` expects, one for each of the plugin's capabilities,
/// and the plugin's own record types, which its code may write.
#[derive(Debug)]
pub struct Shipped {
    pub plugin: &'static str,
    pub source: &'static str,
    pub summary: &'static str,
    pub capabilities: &'static [&'static str],
    pub types: &'static [&'static str],
}

/// Where a plugin's starlark code was found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    Shipped,
    Board,
}

/// A plugin's starlark code, found and ready to run.
#[derive(Clone, Debug)]
pub struct Loaded {
    pub name: String,
    pub origin: Origin,
    pub record: PluginRecord,
    /// The record as stored, which a review shows.
    pub raw: Value,
    pub source: String,
    /// The blob of the board's copy of the source; none for shipped code.
    pub blob: Option<String>,
}

/// `/plugins/<name>/plugin`, a plugin's record in a board.
pub fn record_path(name: &str) -> String {
    format!("/plugins/{name}/plugin")
}

/// `/plugins/<name>/main.star`, its starlark source.
pub fn source_path(name: &str) -> String {
    format!("/plugins/{name}/main.star")
}

/// Board's refusal with `code`, naming `fields`, with `hint` in place of the
/// code's when given. A `name` that is a plugin name is the failure's
/// `plugin`, which fills the code's hint.
pub(crate) fn refused(
    code: Code,
    message: impl Into<String>,
    fields: &[(&str, Value)],
    hint: Option<&str>,
) -> Refusal {
    let plugin = (fields.iter())
        .find(|(name, _)| *name == "name")
        .and_then(|(_, value)| value.as_str()?.parse::<PluginName>().ok());
    let typed = Fields {
        plugin,
        ..Fields::default()
    };
    let mut refusal = Refusal::new(code, message.into(), &typed);
    for (name, value) in fields {
        if *name == "name" && typed.plugin.is_some() {
            continue;
        }
        refusal.fields.insert((*name).to_owned(), value.clone());
    }
    if let Some(hint) = hint {
        refusal = refusal.with_hint(hint);
    }
    refusal
}

pub(crate) fn path(text: &str) -> Result<LogicalPath, Box<Refusal>> {
    text.parse().map_err(|_| {
        Box::new(refused(
            Code::PathMalformed,
            format!("{text} is not a logical path; a plugin is named by a slug, such as schedules"),
            &[],
            None,
        ))
    })
}

/// The board's copy of the plugin `name`, or none when the board holds no
/// record for it. A record without its source, or one that is no
/// `board/plugin/v1`, is `board::plugin::code_invalid`.
pub fn in_board(host: &dyn Host, name: &str) -> Result<Option<Loaded>, Box<Refusal>> {
    let paths = [path(&record_path(name))?, path(&source_path(name))?];
    let read = (host.get_each(&paths)).map_err(|error| Box::new(error.refusal("get")))?;
    let mut read = read.into_iter();
    let (record, source) = (read.next(), read.next());
    let invalid = |why: String| {
        Box::new(refused(
            Code::PluginCodeInvalid,
            format!("the plugin at {} {why}", record_path(name)),
            &[("name", json!(name)), ("path", json!(record_path(name)))],
            None,
        ))
    };
    let record = match record {
        Some(Ok(report)) => report,
        Some(Err(error)) if error.code() == Code::PathNotFound => return Ok(None),
        Some(Err(error)) => return Err(Box::new(error.refusal("get"))),
        None => return Ok(None),
    };
    let raw = (record.record)
        .map_err(|refusal| invalid(format!("is not a record: {}", refusal.message)))?;
    let read = PluginRecord::read(&raw).map_err(|why| invalid(format!("cannot be read: {why}")))?;
    let Some(Ok(source)) = source else {
        return Err(invalid(format!("has no source at {}", source_path(name))));
    };
    let blob = match &source.location.object {
        Object::Blob(blob) => Some(blob.to_string()),
        Object::Directory => None,
    };
    let source = String::from_utf8(source.bytes).map_err(|_| {
        invalid(format!(
            "has a source at {} that is not UTF-8",
            source_path(name)
        ))
    })?;
    Ok(Some(Loaded {
        name: name.to_owned(),
        origin: Origin::Board,
        record: read,
        raw,
        source,
        blob,
    }))
}

/// `shipped` as starlark code that runs in the owner tier.
pub fn shipped_code(shipped: &Shipped) -> Loaded {
    let raw = copied(shipped.summary, shipped.plugin);
    Loaded {
        name: shipped.plugin.to_owned(),
        origin: Origin::Shipped,
        record: PluginRecord::read(&raw).unwrap_or_default(),
        raw,
        source: shipped.source.to_owned(),
        blob: None,
    }
}

/// What a review shows the owner: the record, then the source.
pub fn shown(code: &Loaded) -> Shown {
    let text = format!("{}\n\n{}", canonical_json(&code.raw).as_str(), code.source);
    Shown::Text(text.into_bytes())
}

/// The tier `code` runs in: the owner's when it ships in the binary, when
/// it equals the shipped source of the plugin it customises, or when the
/// owner approved its exact record and source; the lower tier otherwise.
pub fn tier(host: &dyn Host, code: &Loaded, shipped: &[&Shipped]) -> Result<Tier, Box<Refusal>> {
    if code.origin == Origin::Shipped {
        return Ok(Tier::Owner);
    }
    let same = (code.record.customises.as_deref())
        .and_then(|customised| shipped.iter().find(|each| each.plugin == customised))
        .is_some_and(|each| each.source == code.source);
    if same {
        return Ok(Tier::Owner);
    }
    let reviewed = host.plugin_reviewed(&path(&record_path(&code.name))?, &shown(code))?;
    Ok(if reviewed { Tier::Owner } else { Tier::Lower })
}

/// The types `code` may write: those its record declares in `writes`, and
/// the own types of the plugin it customises, which `shipped` lists. Shipped
/// code customises its own plugin.
pub fn writes(code: &Loaded, shipped: &[&Shipped]) -> Vec<String> {
    let own = (code.record.customises.as_deref())
        .and_then(|plugin| shipped.iter().find(|each| each.plugin == plugin))
        .map(|each| each.types)
        .unwrap_or_default();
    let mut writes = code.record.writes.clone();
    writes.extend(own.iter().map(|each| (*each).to_owned()));
    writes.sort();
    writes.dedup();
    writes
}
