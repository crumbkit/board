//! A plugin's own findings in `check` (docs/plugins.md, Checks): the check
//! capability of each built-in plugin the root board enables, called with
//! `{}`, and the findings the index keeps for it until an entry of a type it
//! reads changes or `HEAD` moves. A mounted board's plugins are never called
//! (AGENTS.md rule 5), nor is the copy of a built-in plugin's code that a
//! board holds, and `check` writes nothing to the board, so a built-in
//! plugin whose schemas the board holds out of date is not called.

use board_index::View;
use board_model::{Code, Digest, LogicalPath, PluginName, RecordType, Refusal};
use board_plugin::{Installed, MANIFEST_FILE, Manifest, Target};

use crate::check::findings::{Kept, beneath, findings};
use crate::check::{CheckError, CheckReport, Finding};
use crate::host::warning_line;
use crate::plugins::refresh_hint;
use crate::snapshot::Need;
use crate::starlark::{record_path, unrun_copy};
use crate::{Board, Plugins};

/// A built-in plugin that declares a check.
struct Checking {
    manifest: Manifest,
    index: usize,
    /// Whether another plugin's former name holds its name, so that a call
    /// to it is refused whatever findings the index keeps.
    contested: bool,
}

/// A check's report, or why Board could not check.
type Outcome = Result<CheckReport, CheckError>;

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

impl Board {
    /// [`Board::check`], with the index kept under `plugins.cache`, and the
    /// findings of each built-in plugin the board enables that declares a
    /// check, after its own entries. With a `scope`, only findings at or
    /// beneath it are kept, and a check whose call failed is kept whatever
    /// the scope.
    pub fn check_with(&self, scope: Option<&LogicalPath>, plugins: &Plugins<'_>) -> Outcome {
        let index = self.index(plugins.cache)?;
        let snapshot = self.snapshot(index, scope, Need::CHECK)?;
        let mut report = self.leave_out(snapshot.report);
        let offered = self.offered();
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
        for Checking {
            manifest,
            index,
            contested,
        } in checking
        {
            // A stale schema copy stops a built-in plugin's check, and
            // `stale_copies` has reported it.
            if stale.contains(&manifest.name) {
                continue;
            }
            // A check whose call another plugin's claim on the name refuses
            // runs no code of the plugin and uses no findings kept from it,
            // so there is no code to warn about.
            if !contested {
                (report.warnings).extend(self.copy_warning(&manifest.name));
            }
            let view = view.as_ref().filter(|_| !contested);
            let called = self.plugin_findings(&manifest, index, scope, view, &plugins);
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
                    let path = format!("plugins/{}/{MANIFEST_FILE}", manifest.name);
                    (report.findings).push(failed_item(&manifest.name, path, failed));
                }
            }
        }
        // A check that finds nothing exits 0, and the command line masks
        // only a failed run's output.
        self.shown_warnings(&mut report.warnings);
        Ok(report)
    }

    /// `board plugin findings`: all plugins are built into Board and run
    /// through [`Board::check_with`], so there are no separate installed
    /// plugin checks to run.
    pub fn check_installed(&self, scope: Option<&LogicalPath>, plugins: &Plugins<'_>) -> Outcome {
        let index = self.index(plugins.cache)?;
        let snapshot = self.snapshot(index, scope, Need::CHECK)?;
        let mut report = self.leave_out(snapshot.report);
        report.entries.clear();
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

    /// What decides the findings of the built-in plugin at `index` beside
    /// the board and the Board build: the code it ships.
    fn code_of(&self, index: usize) -> Vec<String> {
        let shipped = self.built_in.0[index].starlark();
        let modules = shipped.map_or(&[][..], |shipped| shipped.modules);
        let files = (shipped
            .map(|shipped| ("main.star", shipped.source))
            .into_iter())
        .chain(modules.iter().copied());
        files
            .map(|(file, text)| format!("{file} {}", Digest::of(text.as_bytes()).hex()))
            .collect()
    }

    /// Each plugin in `offered` that the board enables and that declares a
    /// check.
    fn checking(&self, offered: Vec<Installed>) -> Vec<Checking> {
        let enabled = &self.config().plugins;
        let former: Vec<PluginName> = (offered.iter())
            .flat_map(|one| one.manifest.former_names.clone())
            .collect();
        (offered.into_iter())
            .filter_map(|installed| {
                let manifest = installed.manifest;
                manifest.enabling(enabled)?;
                manifest.check.as_ref()?;
                Some(Checking {
                    contested: former.contains(&manifest.name),
                    manifest,
                    index: installed.index,
                })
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
            let manifest = &installed.manifest;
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
    /// version, its code as [`Board::code_of`] gives it for `index`, the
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
        index: usize,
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
            let code = self.code_of(index);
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
