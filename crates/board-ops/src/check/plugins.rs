//! A plugin's own findings in `check` (docs/plugins.md, Checks): the check
//! capability of each plugin the root board enables, called with `{}`, and
//! the findings the index keeps for it until an entry of a type it reads
//! changes or `HEAD` moves. A mounted board's plugins are never called
//! (AGENTS.md rule 5), and `check` writes nothing to the board, so a
//! built-in plugin whose schemas the board holds out of date is not called.

use std::path::Path;

use board_index::View;
use board_model::{Code, Digest, LogicalPath, RecordType};
use board_plugin::{Installed, MANIFEST_FILE, Manifest, Origin, Target};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::check::{CheckError, CheckReport};
use crate::snapshot::Need;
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
type Checking = (Manifest, Origin, Vec<(RecordType, Value)>);

/// Why a check gave no findings: its code, what it says and its hint.
type Failed = (String, String, Option<String>);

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
    pub fn check_with(
        &self,
        scope: Option<&LogicalPath>,
        plugins: &Plugins<'_>,
    ) -> Result<CheckReport, CheckError> {
        let index = self.index(plugins.cache)?;
        let snapshot = self.snapshot(index, scope, Need::Check)?;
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
        let checking = self.checking(offered.unwrap_or_default());
        if checking.is_empty() {
            return Ok(report);
        }
        let _timed = self.timed("check.plugins");
        // A scoped check decides only the entries in its scope, so only an
        // unscoped one can key the findings it keeps.
        let view = (scope.is_none())
            .then(|| self.view(snapshot.decided).ok())
            .flatten();
        for (manifest, origin, schemas) in checking {
            let found = match &origin {
                Origin::BuiltIn { .. } => self.held_current(&manifest, &schemas),
                Origin::Directory(_) => {
                    (report.warnings).extend(self.schema_warnings(&manifest, &schemas));
                    Ok(())
                }
            };
            let found =
                found.and_then(|()| self.plugin_findings(&manifest, view.as_ref(), plugins));
            match found {
                Ok(Kept { findings, dropped }) => {
                    let name = manifest.name.to_string();
                    report
                        .findings
                        .extend(findings.into_iter().filter_map(|finding| {
                            let path: LogicalPath = finding.path.parse().ok()?;
                            scope
                                .is_none_or(|scope| beneath(&path, scope))
                                .then(|| Finding {
                                    plugin: name.clone(),
                                    ..finding
                                })
                        }));
                    if dropped > 0 {
                        report.dropped.push((name, dropped));
                    }
                }
                Err((code, says, hint)) => report.findings.push(Finding {
                    plugin: manifest.name.to_string(),
                    code,
                    path: manifest_path(&manifest, &origin),
                    says,
                    hint,
                    failed: true,
                }),
            }
        }
        // A check that finds nothing exits 0, and the command line masks
        // only a failed run's output.
        self.shown_warnings(&mut report.warnings);
        Ok(report)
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
    /// check, with where it is installed and the schemas it ships.
    fn checking(&self, offered: Vec<Installed>) -> Vec<Checking> {
        let enabled = &self.config().plugins;
        (offered.into_iter())
            .filter_map(|installed| {
                let manifest = installed.manifest.ok()?;
                (manifest.check.is_some() && manifest.enabling(enabled).is_some()).then_some((
                    manifest,
                    installed.origin,
                    installed.schemas,
                ))
            })
            .collect()
    }

    /// Whether the board holds current copies of the schemas `schemas`
    /// that the built-in plugin `manifest` ships. A call would replace a
    /// stale copy with a commit, which `check` must not make, so a stale
    /// one is the failed check's code, what it says and a hint naming the
    /// call that replaces it.
    fn held_current(
        &self,
        manifest: &Manifest,
        schemas: &[(RecordType, Value)],
    ) -> Result<(), Failed> {
        let reader = &mut self.repository().reader();
        let stale = (self.problems(reader, schemas).into_iter()).find(|problem| {
            matches!(
                problem.code,
                Code::PluginSchemaMissing | Code::PluginSchemaDiffers
            )
        });
        let Some(problem) = stale else {
            return Ok(());
        };
        let plugin = &manifest.name;
        let check = manifest.check.as_ref().expect("checking keeps only checks");
        let says = format!(
            "the board's copy of the {} schema at {} differs from the one the built-in {plugin} plugin ships, so board check did not run that plugin's check",
            problem.record_type, problem.path
        );
        let hint = format!(
            "run `board call {plugin}.{}` to replace the board's copies of the {plugin} plugin's schemas, then run `board check` again",
            check.capability
        );
        Err((problem.code.as_str().to_owned(), says, Some(hint)))
    }

    /// The findings of `manifest`'s check: those the index keeps under its
    /// version, the commit `HEAD` names and the digest of the entries of the
    /// types it reads, or else those a call returns, which the index then
    /// keeps. `HEAD` is in the key because a check may read history, as the
    /// loops check reads `board log`, which a rewritten commit changes
    /// while every entry stays the same. A failed call gives its code, what
    /// it says and its hint.
    fn plugin_findings(
        &self,
        manifest: &Manifest,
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
            let named = (plugin, version, self.build, head, entries);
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
        let output = match self.call(&target, b"{}", plugins) {
            Ok(report) => report.output,
            Err(failed) => {
                let refusal = failed.refusal();
                return Err((
                    refusal.code.as_str().to_owned(),
                    refusal.message,
                    refusal.hint,
                ));
            }
        };
        let kept = findings(manifest, &output).map_err(|(code, says)| {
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

/// The findings in a check's `output`, the first [`MAX_FINDINGS`] of them
/// and how many more there were, or why the output is refused: past 16 MiB,
/// not `{"findings": [...]}`, or with a finding whose path is not a board
/// path or whose code the manifest does not list.
fn findings(manifest: &Manifest, output: &Value) -> Result<Kept, (Code, String)> {
    let bytes = serde_json::to_vec(output).map_or(0, |bytes| bytes.len());
    if bytes > MAX_OUTPUT {
        return Err((Code::PluginTooLarge, format!("{bytes} bytes, past 16 MiB")));
    }
    let bad = |says: String| (Code::PluginBadOutput, says);
    let Some(listed) = output.get("findings").and_then(Value::as_array) else {
        return Err(bad("no findings list".to_owned()));
    };
    let codes = &manifest.check.as_ref().expect("a check").codes;
    let mut findings = Vec::with_capacity(listed.len().min(MAX_FINDINGS));
    for (at, item) in listed.iter().enumerate() {
        let returned = Returned::deserialize(item).map_err(|error| {
            bad(format!(
                "finding {at}, which is not a path, a code, what it says and a hint: {error}"
            ))
        })?;
        if returned.path.parse::<LogicalPath>().is_err() {
            return Err(bad(format!(
                "finding {at} at {:?}, which is not a board path such as /tasks/a",
                board_model::escaped(&returned.path)
            )));
        }
        if !codes.contains_key(&returned.code) {
            return Err(bad(format!(
                "finding {at} with the code {:?}, which its manifest's check does not list",
                board_model::escaped(&returned.code)
            )));
        }
        if findings.len() < MAX_FINDINGS {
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
    let dropped = listed.len().saturating_sub(MAX_FINDINGS);
    Ok(Kept { findings, dropped })
}

/// Whether `path` is `scope` or beneath it.
fn beneath(path: &LogicalPath, scope: &LogicalPath) -> bool {
    let mut segments = path.segments();
    scope
        .segments()
        .all(|segment| segments.next() == Some(segment))
}

/// Where the manifest of the plugin installed at `origin` is: in its
/// directory, or for a plugin built into Board, in Board's source.
fn manifest_path(manifest: &Manifest, origin: &Origin) -> String {
    match origin {
        Origin::Directory(directory) => directory.join(MANIFEST_FILE).display().to_string(),
        Origin::BuiltIn { .. } => format!("plugins/{}/{MANIFEST_FILE}", manifest.name),
    }
}
