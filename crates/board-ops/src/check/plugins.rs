//! A plugin's own findings in `check` (docs/plugins.md, Checks): the check
//! capability of each plugin the root board enables, called with `{}`, and
//! the findings the index keeps for it until an entry of a type it reads
//! changes or `HEAD` moves. A mounted board's plugins are never called
//! (AGENTS.md rule 5), nor is the copy of a built-in plugin's code that a
//! board holds, and `check` writes nothing to the board, so a built-in
//! plugin whose schemas the board holds out of date is not called.

use std::path::Path;

use board_index::View;
use board_model::{Code, Digest, LogicalPath, PluginName, RecordType, Refusal};
use board_plugin::{CallError, Installed, MANIFEST_FILE, Manifest, ManifestError, Origin, Target};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::check::{CheckError, CheckReport};
use crate::host::warning_line;
use crate::plugins::refresh_hint;
use crate::snapshot::Need;
use crate::starlark::{record_path, unrun_copy};
use crate::{Board, Plugins};

/// The most findings `check` lists from one plugin's check.
pub const MAX_FINDINGS: usize = 1000;
/// The most bytes a check's output may take as JSON, as a process plugin's
/// output may.
const MAX_OUTPUT: usize = 16 << 20;
/// The plugin a finding names when Board could not list the plugins
/// directory, so it cannot tell which checks to call.
const BOARD: &str = "board";

/// One finding a plugin's check reported, or, when `failed`, why the check
/// gave none: its code is then Board's or the plugin's refusal, and its
/// path the plugin's manifest.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Finding {
    #[serde(skip)]
    pub plugin: String,
    pub code: String,
    pub path: String,
    pub says: String,
    #[serde(default)]
    pub hint: Option<String>,
    #[serde(skip)]
    pub failed: bool,
}

/// What the index keeps of one check: the findings it listed and how many
/// it dropped past [`MAX_FINDINGS`].
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Kept {
    findings: Vec<Finding>,
    dropped: usize,
}

/// A plugin that declares a check, where it is installed, and the schemas
/// it ships.
struct Checking {
    manifest: Manifest,
    origin: Origin,
    schemas: Vec<(RecordType, Value)>,
    /// Whether another install holds its name, so that a call to it is
    /// refused whatever findings the index keeps.
    contested: bool,
}

/// Why a check gave no findings: its code, what it says and its hint.
type Failed = (String, String, Option<String>);

/// `refusal` as a failed check reports it.
fn failed(refusal: Refusal) -> Failed {
    (
        refusal.code.as_str().to_owned(),
        refusal.message,
        refusal.hint,
    )
}

/// The one item of `plugin`, whose manifest is at `path` and whose check
/// gave no findings.
fn failed_item(plugin: &PluginName, path: String, (code, says, hint): Failed) -> Finding {
    Finding {
        plugin: plugin.to_string(),
        code,
        path,
        says,
        hint,
        failed: true,
    }
}

/// A finding as a check returns it: `hint` may be left out.
#[derive(Deserialize)]
struct Returned {
    path: String,
    code: String,
    says: String,
    #[serde(default)]
    hint: Option<String>,
}

impl Board {
    /// [`Board::check`], with the index kept under `plugins.cache`, and the
    /// findings of each plugin the board enables that declares a check,
    /// after its own entries. With a `scope`, only findings at or beneath it
    /// are kept, and a check whose call failed is kept whatever the scope.
    /// An enabled plugin whose manifest is refused is a failed check too,
    /// because Board cannot tell whether it declares one.
    pub fn check_with(
        &self,
        scope: Option<&LogicalPath>,
        plugins: &Plugins<'_>,
    ) -> Result<CheckReport, CheckError> {
        let index = self.index(plugins.cache)?;
        let snapshot = self.snapshot(index, scope, Need::CHECK)?;
        let mut report = snapshot.report;
        let offered = self.offered(plugins.directory).or_else(|error| {
            let directory = plugins.directory.unwrap_or(Path::new(""));
            report.findings.push(Finding {
                plugin: BOARD.to_owned(),
                code: error.code().as_str().to_owned(),
                path: directory.display().to_string(),
                says: error.to_string(),
                hint: None,
                failed: true,
            });
            crate::plugins::offered(self.built_in, None)
        });
        let offered = offered.unwrap_or_default();
        let stale = self.stale_copies(&offered, scope, &mut report.findings);
        let checking = self.checking(offered);
        if checking.is_empty() {
            return Ok(report);
        }
        let _timed = self.timed("check.plugins");
        // Every call from here on, and each that a called plugin makes,
        // refuses a built-in plugin's stale schema copies, since a check
        // must not commit.
        let mut plugins = plugins.clone();
        plugins.environment.check = Some("1".into());
        // A scoped check decides only the entries in its scope, so only an
        // unscoped one can key the findings it keeps.
        let view = (scope.is_none())
            .then(|| self.view(snapshot.decided).ok())
            .flatten();
        for checking in checking {
            let Checking {
                manifest,
                origin,
                schemas,
                contested,
            } = match checking {
                Ok(checking) => checking,
                Err(refused) => {
                    report.findings.push(refused);
                    continue;
                }
            };
            match &origin {
                // A stale schema copy stops a built-in plugin's check, and
                // `stale_copies` has reported it.
                Origin::BuiltIn { .. } if stale.contains(&manifest.name) => continue,
                // A check whose call another install's claim on the name
                // refuses runs no code of the plugin and uses no findings
                // kept from it, so there is no code to warn about.
                Origin::BuiltIn { .. } if !contested => {
                    (report.warnings).extend(self.copy_warning(&manifest.name));
                }
                Origin::BuiltIn { .. } => {}
                Origin::Directory(_) => {
                    (report.warnings).extend(self.schema_warnings(&manifest, &schemas));
                }
            }
            let view = view.as_ref().filter(|_| !contested);
            let called = self.plugin_findings(&manifest, &origin, scope, view, &plugins);
            match called {
                Ok(Kept { findings, dropped }) => {
                    let plugin = manifest.name.to_string();
                    (report.findings).extend(findings.into_iter().map(|finding| Finding {
                        plugin: plugin.clone(),
                        ..finding
                    }));
                    if dropped > 0 {
                        report.dropped.push((plugin, dropped));
                    }
                }
                Err(failed) => {
                    let path = manifest_path(&manifest.name, &origin);
                    (report.findings).push(failed_item(&manifest.name, path, failed));
                }
            }
        }
        // A check that finds nothing exits 0, and the command line masks
        // only a failed run's output.
        self.shown_warnings(&mut report.warnings);
        Ok(report)
    }

    /// The warning that the board holds its own copy of the code of the
    /// built-in plugin `name`, which this check does not run. It is read
    /// from the board, not from the call, so a check whose findings the
    /// index keeps gives it too; a check that runs no code of the plugin
    /// does not ask for it.
    fn copy_warning(&self, name: &PluginName) -> Option<String> {
        let at = [record_path(name.as_str()).parse().ok()?];
        let read = self.get_each(&at).ok()?.next()?;
        read.is_ok()
            .then(|| warning_line(&unrun_copy(name.as_str())))
    }

    /// What decides the findings of the plugin at `origin` beside the board
    /// and the Board build: for an installed plugin its directory and its
    /// manifest's bytes, and for a built-in one the code it ships. `None`
    /// when the manifest cannot be read, so that nothing is kept.
    fn code_of(&self, origin: &Origin) -> Option<Vec<String>> {
        match origin {
            Origin::Directory(directory) => {
                let manifest = std::fs::read(directory.join(MANIFEST_FILE)).ok()?;
                Some(vec![
                    directory.display().to_string(),
                    Digest::of(&manifest).hex(),
                ])
            }
            Origin::BuiltIn { index, .. } => {
                let shipped = self.built_in.0[*index].starlark();
                let modules = shipped.map_or(&[][..], |shipped| shipped.modules);
                let files = (shipped
                    .map(|shipped| ("main.star", shipped.source))
                    .into_iter())
                .chain(modules.iter().copied());
                Some(
                    files
                        .map(|(file, text)| format!("{file} {}", Digest::of(text.as_bytes()).hex()))
                        .collect(),
                )
            }
        }
    }

    /// The warning for each of `schemas`, those the installed plugin
    /// `manifest` ships, that the board lacks or holds a different copy of.
    /// They are read from the board, not from the call, so a check whose
    /// findings the index keeps gives them too. A code the board's `refuse`
    /// list names at the schema's path fails the call instead.
    fn schema_warnings(&self, manifest: &Manifest, schemas: &[(RecordType, Value)]) -> Vec<String> {
        let reader = &mut self.repository().reader();
        (self.problems(reader, schemas).iter())
            .filter(|problem| !self.config().refuses(problem.code, &problem.path))
            .filter_map(|problem| problem.check_warning(&manifest.name))
            .collect()
    }

    /// Each plugin in `offered` that the board enables and that declares a
    /// check, or the failed item of one whose manifest is refused or whose
    /// check only an installed copy of a built-in plugin declares.
    fn checking(&self, offered: Vec<Installed>) -> Vec<Result<Checking, Finding>> {
        let enabled = &self.config().plugins;
        let names: Vec<String> = offered.iter().map(|one| one.name.clone()).collect();
        let former: Vec<PluginName> = (offered.iter())
            .filter_map(|one| one.manifest.as_ref().ok())
            .flat_map(|manifest| manifest.former_names.clone())
            .collect();
        (offered.into_iter())
            .filter_map(|installed| {
                let origin = installed.origin;
                let manifest = match installed.manifest {
                    Ok(manifest) => manifest,
                    Err(source) => {
                        let plugin = refused_name(&installed.name, &source, enabled, &names)?;
                        let path = manifest_path(plugin, &origin);
                        let plugin = plugin.clone();
                        let error = CallError::BadManifest {
                            plugin: plugin.clone(),
                            source,
                        };
                        return Some(Err(failed_item(&plugin, path, failed(error.refusal()))));
                    }
                };
                manifest.enabling(enabled)?;
                if manifest.check.is_none() {
                    let directory = origin.shadows().filter(|copy| may_check(copy))?;
                    let error = CallError::Duplicate {
                        plugin: manifest.name.clone(),
                        directory: directory.to_path_buf(),
                    };
                    let path = manifest_path(&manifest.name, &origin);
                    return Some(Err(failed_item(
                        &manifest.name,
                        path,
                        failed(error.refusal()),
                    )));
                }
                Some(Ok(Checking {
                    contested: origin.shadows().is_some() || former.contains(&manifest.name),
                    manifest,
                    origin,
                    schemas: installed.schemas,
                }))
            })
            .collect()
    }

    /// One finding for each schema that an enabled built-in plugin in
    /// `offered` ships and the board lacks or holds a stale copy of, which
    /// a call would replace with a commit that `check` must not make, and
    /// the names of those plugins, whose checks `check` does not call. The
    /// first finding of a plugin that declares a check is its failed check,
    /// which is kept whatever the `scope`; with a `scope`, another finding
    /// is kept only when its copy lies at or beneath it.
    fn stale_copies(
        &self,
        offered: &[Installed],
        scope: Option<&LogicalPath>,
        findings: &mut Vec<Finding>,
    ) -> Vec<PluginName> {
        let reader = &mut self.repository().reader();
        let mut stale = Vec::new();
        for installed in offered {
            let (Origin::BuiltIn { .. }, Ok(manifest)) = (&installed.origin, &installed.manifest)
            else {
                continue;
            };
            if manifest.enabling(&self.config().plugins).is_none() {
                continue;
            }
            let problems = self.stale_problems(reader, &installed.schemas);
            for (at, problem) in problems.iter().enumerate() {
                let (plugin, record_type, path) =
                    (&manifest.name, &problem.record_type, &problem.path);
                let mut says = match problem.code {
                    Code::PluginSchemaMissing => format!(
                        "the board holds no copy of the {record_type} schema at {path} that the built-in {plugin} plugin ships"
                    ),
                    _ => format!(
                        "the board's copy of the {record_type} schema at {path} differs from the one the built-in {plugin} plugin ships"
                    ),
                };
                if manifest.check.is_some() {
                    says.push_str(", so board check did not run that plugin's check");
                }
                let failed = at == 0 && manifest.check.is_some();
                let within = || {
                    let copy = LogicalPath::of_physical(path);
                    scope.is_none_or(|scope| copy.is_ok_and(|copy| beneath(&copy, scope)))
                };
                if !failed && !within() {
                    continue;
                }
                findings.push(Finding {
                    plugin: plugin.to_string(),
                    code: problem.code.as_str().to_owned(),
                    path: path.clone(),
                    says,
                    hint: Some(refresh_hint(manifest)),
                    failed,
                });
            }
            if !problems.is_empty() {
                stale.push(manifest.name.clone());
            }
        }
        stale
    }

    /// The findings of `manifest`'s check: those the index keeps under its
    /// version, its code as [`Board::code_of`] gives it for `origin`, the
    /// commit `HEAD` names and the digest of the entries of the types it
    /// reads, or else those a call returns, which the index then keeps.
    /// `HEAD` is in the key because a check may read history, as the
    /// loops check reads `board log`, which a rewritten commit changes
    /// while every entry stays the same. A failed call gives its code, what
    /// it says and its hint. With a `scope`, they are those at or beneath
    /// it, and `view` is `None`: a check of one path neither reads nor
    /// replaces the kept findings, which are always the whole board's.
    fn plugin_findings(
        &self,
        manifest: &Manifest,
        origin: &Origin,
        scope: Option<&LogicalPath>,
        view: Option<&View>,
        plugins: &Plugins<'_>,
    ) -> Result<Kept, Failed> {
        let check = manifest.check.as_ref().expect("checking keeps only checks");
        let plugin = manifest.name.as_str();
        let version = manifest.version.as_str();
        // A check that names no type has nothing to key its findings by.
        let keyed = view.filter(|_| !check.types.is_empty()).and_then(|view| {
            let types: Vec<&str> = check.types.iter().map(RecordType::as_str).collect();
            let entries = view.typed_entries(&types).ok()?;
            let head = self.repository().head().ok()?.map(|id| id.to_string());
            let code = self.code_of(origin)?;
            let named = (plugin, version, self.build, code, head, entries);
            let bytes = serde_json::to_vec(&named).expect("strings always serialize");
            Some((view, Digest::of(&bytes).hex()))
        });
        if let Some((view, digest)) = &keyed
            && let Ok(Some(text)) = view.kept_findings(plugin, version, digest)
            && let Ok(kept) = serde_json::from_str::<Kept>(&text)
        {
            return Ok(kept);
        }
        let target = Target::Named {
            plugin: manifest.name.clone(),
            capability: check.capability.clone(),
        };
        let output = (self.call(&target, b"{}", plugins))
            .map_err(|refused| failed(refused.refusal()))?
            .output;
        let kept = findings(manifest, scope, &output).map_err(|(code, says)| {
            let says = format!("the {plugin} plugin's check returned {says}");
            (code.as_str().to_owned(), says, None)
        })?;
        if let Some((view, digest)) = keyed {
            let text = serde_json::to_string(&kept).expect("strings always serialize");
            // The index is a cache: a findings row it fails to keep is
            // only called for again.
            let _kept = view.keep_findings(plugin, version, &digest, &text);
        }
        Ok(kept)
    }
}

/// The findings in a check's `output` at or beneath `scope`, the first
/// [`MAX_FINDINGS`] of them and how many more there were, or why the output
/// is refused: past 16 MiB, not `{"findings": [...]}`, or with a finding,
/// in the scope or not, whose path is not a board path or whose code the
/// manifest does not list.
fn findings(
    manifest: &Manifest,
    scope: Option<&LogicalPath>,
    output: &Value,
) -> Result<Kept, (Code, String)> {
    let bytes = serde_json::to_vec(output).map_or(0, |bytes| bytes.len());
    if bytes > MAX_OUTPUT {
        return Err((Code::PluginTooLarge, format!("{bytes} bytes, past 16 MiB")));
    }
    let bad = |says: String| (Code::PluginBadOutput, says);
    let Some(listed) = output.get("findings").and_then(Value::as_array) else {
        return Err(bad("no findings list".to_owned()));
    };
    let codes = &manifest.check.as_ref().expect("a check").codes;
    let (mut findings, mut dropped) = (Vec::new(), 0);
    for (at, item) in listed.iter().enumerate() {
        let returned = Returned::deserialize(item).map_err(|error| {
            bad(format!(
                "finding {at}, which is not a path, a code, what it says and a hint: {error}"
            ))
        })?;
        let Ok(path) = returned.path.parse::<LogicalPath>() else {
            return Err(bad(format!(
                "finding {at} at {:?}, which is not a board path such as /tasks/a",
                board_model::escaped(&returned.path)
            )));
        };
        if !codes.contains_key(&returned.code) {
            return Err(bad(format!(
                "finding {at} with the code {:?}, which its manifest's check does not list",
                board_model::escaped(&returned.code)
            )));
        }
        // The cap counts only what the scope holds, so findings outside it
        // never push out one inside it.
        if scope.is_some_and(|scope| !beneath(&path, scope)) {
            continue;
        }
        if findings.len() == MAX_FINDINGS {
            dropped += 1;
        } else {
            findings.push(Finding {
                plugin: String::new(),
                code: returned.code,
                path: returned.path,
                says: returned.says,
                hint: returned.hint,
                failed: false,
            });
        }
    }
    Ok(Kept { findings, dropped })
}

/// Whether `path` is `scope` or beneath it.
fn beneath(path: &LogicalPath, scope: &LogicalPath) -> bool {
    let mut segments = path.segments();
    scope
        .segments()
        .all(|segment| segments.next() == Some(segment))
}

/// The plugin of `enabled` whose manifest `error` refuses: the one named
/// as its directory, `directory`, or else the one the manifest names when
/// no plugin in `names` has that name, as in a directory renamed or in
/// another case.
fn refused_name<'e>(
    directory: &str,
    error: &ManifestError,
    enabled: &'e [PluginName],
    names: &[String],
) -> Option<&'e PluginName> {
    (enabled.iter()).find(|plugin| {
        plugin.as_str() == directory
            || matches!(error, ManifestError::Directory { name, .. } if name == *plugin)
                && !names.iter().any(|name| name == plugin.as_str())
    })
}

/// Whether the plugin installed at `directory` declares a check, or may,
/// since its manifest is refused.
fn may_check(directory: &Path) -> bool {
    let beside = directory.parent().map(board_plugin::installed);
    (beside.into_iter().flatten().flatten())
        .filter(|copy| copy.origin == Origin::Directory(directory.to_path_buf()))
        .any(|copy| !matches!(copy.manifest, Ok(manifest) if manifest.check.is_none()))
}

/// Where the manifest of `plugin`, installed at `origin`, is: in its
/// directory, or for a plugin built into Board, in Board's source.
fn manifest_path(plugin: &PluginName, origin: &Origin) -> String {
    match origin {
        Origin::Directory(directory) => directory.join(MANIFEST_FILE).display().to_string(),
        Origin::BuiltIn { .. } => format!("plugins/{plugin}/{MANIFEST_FILE}"),
    }
}
