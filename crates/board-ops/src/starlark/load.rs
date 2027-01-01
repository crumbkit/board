//! A plugin's starlark code as Board finds it: shipped in the binary by a
//! built-in plugin, or copied or written into the board at
//! `/plugins/<name>/plugin` and `/plugins/<name>/main.star`. A call of a
//! built-in plugin runs only its shipped code; `board plugin run` runs a
//! board's copy.

use std::fmt::Write as _;
use std::sync::Arc;

use board_model::{Code, Fields, LogicalPath, ObjectId, PluginName, Refusal};
use board_plugin_runtime::{CodeError, Limits, Program};
use serde_json::{Value, json};

use super::record::{PluginRecord, copied};
use crate::Host;

/// The starlark code a built-in plugin ships: the plugin it runs for, its
/// source, each sibling module its source may load by file name, what
/// `board plugin copy` writes in its record, the functions
/// `board plugin check` expects, one for each of the plugin's capabilities,
/// the plugin's own record types, which its code may write, and the
/// attribute of each program its manifest declares, which its code names
/// as `programs.<attribute>`.
#[derive(Debug)]
pub struct Shipped {
    pub plugin: &'static str,
    pub source: &'static str,
    pub modules: &'static [(&'static str, &'static str)],
    pub summary: &'static str,
    pub capabilities: &'static [&'static str],
    pub types: &'static [&'static str],
    pub programs: &'static [&'static str],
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
    pub source: String,
    /// The attribute of each program the code may run: those its shipped
    /// plugin declares, and none for a board's copy, since a board's record
    /// declares no programs.
    pub programs: Vec<String>,
    /// Each sibling module shipped code may load, by file name; a board's
    /// copy reads its siblings from `/plugins/<name>/` instead.
    pub modules: Vec<(String, String)>,
}

/// `/plugins/<name>/plugin`, a plugin's record in a board.
pub fn record_path(name: &str) -> String {
    format!("/plugins/{name}/plugin")
}

/// `/plugins/<name>/main.star`, its starlark source.
pub fn source_path(name: &str) -> String {
    format!("/plugins/{name}/main.star")
}

/// `/plugins/<name>/<file>`, a sibling module of its source.
pub(crate) fn module_path(name: &str, file: &str) -> String {
    format!("/plugins/{name}/{file}")
}

/// A plugin's code, parsed, and the blob of its code manifest, which the
/// `Board-Plugin:` trailer, the `board::plugin::customised` warning and
/// `board plugin list` name.
pub(crate) struct Parsed {
    pub(crate) program: Program,
    pub(crate) blob: ObjectId,
}

/// `code` parsed within `limits`, with each sibling module it loads: the
/// shipped modules for shipped code, and the files beside the source in
/// the board for a board's copy. Blobs use the board's hash.
pub(crate) fn program(
    host: &dyn Host,
    code: &Loaded,
    limits: &Limits,
) -> Result<Parsed, CodeError> {
    let mut beside = |file: &str| sibling(host, &module_path(&code.name, file));
    parsed(code, limits, &mut beside, &|bytes| host.blob_id(bytes))
}

type ShippedFiles = Option<Arc<[(&'static str, &'static str)]>>;
type ShippedKey = (super::folder::SliceKey, super::folder::SliceKey);
static SHIPPED_FILES: super::folder::Cache<ShippedKey, ShippedFiles> = super::folder::Cache::new();

/// The blob of `shipped`'s code manifest under `blob_id`, or none on parse failure.
pub(crate) fn shipped_blob(
    shipped: &Shipped,
    blob_id: &dyn Fn(&[u8]) -> ObjectId,
) -> Option<ObjectId> {
    let key = (
        (shipped.source.as_ptr() as usize, shipped.source.len()),
        (shipped.modules.as_ptr() as usize, shipped.modules.len()),
    );
    let files = SHIPPED_FILES.get_or_init(key, || {
        let mut files = vec![("main.star", shipped.source)];
        let mut fetch = |file: &str| {
            let found = shipped.modules.iter().find(|(each, _)| *each == file);
            if let Some(&entry) = found {
                files.push(entry);
            }
            Ok(found.map(|(_, text)| (*text).to_owned()))
        };
        let path = source_path(shipped.plugin);
        Program::parse_with(&path, shipped.source, &Limits::default(), &mut fetch).ok()?;
        files.sort_unstable();
        files.dedup();
        Some(Arc::from(files))
    })?;
    let mut manifest = String::new();
    for (file, text) in files.iter() {
        let _ = writeln!(manifest, "{} {file}", blob_id(text.as_bytes()));
    }
    Some(blob_id(manifest.as_bytes()))
}

/// The blob of `code`'s code manifest under `blob_id`, or none on parse failure.
pub(crate) fn loaded_blob(code: &Loaded, blob_id: &dyn Fn(&[u8]) -> ObjectId) -> Option<ObjectId> {
    parsed(code, &Limits::default(), &mut |_| Ok(None), blob_id)
        .ok()
        .map(|parsed| parsed.blob)
}

/// `code` parsed, reading a board's copy's siblings with `beside`, and the
/// blob of its code manifest: one line `<blob> <file>` for `main.star` and
/// for each module it loads, directly or through another, in file-name
/// order, each blob given by `blob_id`. A module the source does not load
/// is left out, since it cannot change what runs.
fn parsed(
    code: &Loaded,
    limits: &Limits,
    beside: &mut dyn FnMut(&str) -> Result<Option<String>, String>,
    blob_id: &dyn Fn(&[u8]) -> ObjectId,
) -> Result<Parsed, CodeError> {
    let mut files = vec![("main.star".to_owned(), blob_id(code.source.as_bytes()))];
    let mut fetch = |file: &str| -> Result<Option<String>, String> {
        let text = match code.origin {
            Origin::Shipped => Ok((code.modules.iter())
                .find(|(each, _)| each == file)
                .map(|(_, text)| text.clone())),
            Origin::Board => beside(file),
        };
        if let Ok(Some(text)) = &text {
            files.push((file.to_owned(), blob_id(text.as_bytes())));
        }
        text
    };
    let attributes: Vec<&str> = code.programs.iter().map(String::as_str).collect();
    let program = Program::parse_with(&source_path(&code.name), &code.source, limits, &mut fetch)?
        .with_programs(&attributes);
    files.sort();
    files.dedup();
    let mut manifest = String::new();
    for (file, blob) in &files {
        let _ = writeln!(manifest, "{blob} {file}");
    }
    Ok(Parsed {
        program,
        blob: blob_id(manifest.as_bytes()),
    })
}

/// The UTF-8 text of the file at `at`, none when nothing is there, or why
/// it cannot be read.
fn sibling(host: &dyn Host, at: &str) -> Result<Option<String>, String> {
    let at: LogicalPath = at
        .parse()
        .map_err(|_| format!("{at} is not a logical path"))?;
    let read = host
        .get_each(std::slice::from_ref(&at))
        .map_err(|error| error.refusal("get").message)?;
    match read.into_iter().next() {
        Some(Ok(report)) => String::from_utf8(report.bytes)
            .map(Some)
            .map_err(|_| format!("{at} is not UTF-8")),
        Some(Err(error)) if error.code() == Code::PathNotFound => Ok(None),
        Some(Err(error)) => Err(error.refusal("get").message),
        None => Ok(None),
    }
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
            format!("{text} is not a logical path; a plugin is named by a slug, such as tasks"),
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
        source,
        programs: Vec::new(),
        modules: Vec::new(),
    }))
}

/// The warning that the board holds its own copy of `name` at `/plugins/<name>/`.
pub(crate) fn unrun_copy(name: &str) -> Refusal {
    let message = format!(
        "the board holds its own copy of the {name} plugin's code at /plugins/{name}/, and Board ran its built-in code instead"
    );
    let hint = format!(
        "another person may have written the copy, and `git log -- plugins/{name}` in the board's folder shows who added it; to stop this warning, remove /plugins/{name}/"
    );
    Refusal::new(Code::PluginCustomised, message, &Fields::default()).with_hint(hint)
}

/// Whether the board holds a copy of `name` at `/plugins/<name>/plugin`.
pub(crate) fn holds_copy(host: &dyn Host, name: &str) -> bool {
    let Ok(at) = record_path(name).parse::<LogicalPath>() else {
        return false;
    };
    let read = host.get_each(std::slice::from_ref(&at));
    matches!(
        read.ok().and_then(|read| read.into_iter().next()),
        Some(Ok(_) | Err(crate::ReadError::NotARecord { .. }))
    )
}

/// `shipped` as starlark code to run.
pub fn shipped_code(shipped: &Shipped) -> Loaded {
    let raw = copied(shipped.summary, shipped.plugin);
    Loaded {
        name: shipped.plugin.to_owned(),
        origin: Origin::Shipped,
        record: PluginRecord::read(&raw).unwrap_or_default(),
        source: shipped.source.to_owned(),
        programs: shipped.programs.iter().map(|a| (*a).to_owned()).collect(),
        modules: shipped
            .modules
            .iter()
            .map(|(f, t)| ((*f).to_owned(), (*t).to_owned()))
            .collect(),
    }
}

/// The types `code` may write: its declared `writes`, or the customised
/// built-in plugin's own types.
pub fn writes(code: &Loaded, shipped: &[&Shipped]) -> Vec<String> {
    let mut writes = match code.record.customises.as_deref() {
        None => code.record.writes.clone(),
        Some(customised) => shipped
            .iter()
            .find(|each| each.plugin == customised)
            .map_or(&[][..], |each| each.types)
            .iter()
            .map(|each| (*each).to_owned())
            .collect(),
    };
    writes.sort();
    writes.dedup();
    writes
}
