//! The manifest parses as Board reads it, the committed schema is what the
//! record struct generates, only a record the owner signed is trusted, a
//! run refuses while another holds the lock, `add` writes only a signed
//! record, and the agent's plist and launchctl calls. The rounds over real
//! boards, git and gitleaks are in board-cli's
//! `src/tests/built_in/autosync.rs`.

use std::cell::RefCell;
use std::ffi::OsString;
use std::path::Path;
use std::time::{Duration, SystemTime};

use board_model::{LogicalPath, Refusal, canonical_json};
use board_ops::{
    Absent, DecideReport, Elsewhere, GetReport, Limit, MountError, MountUpdateReport,
    OwnerWriteError, PutError, PutReport, QueryError, QueryReport, ReadError, RefsError,
    RefsReport, Run, Settings, Shown, SyncError, Synced, Variables,
};
use board_plugin::child::{Exited, ProcessError};
use serde_json::json;

use super::*;

/// The committed schema file holds, byte for byte, the canonical JSON of
/// the schema the struct generates. `SNAPSHOTS=overwrite` rewrites it.
#[expect(
    clippy::disallowed_methods,
    reason = "the schema file is a golden, selected and written as crumbkit-test's are"
)]
#[test]
fn the_committed_schema_is_what_its_struct_generates() {
    for (record_type, schema) in Autosync.schemas() {
        let file = (Path::new(env!("CARGO_MANIFEST_DIR")).join("types"))
            .join(format!("{}.schema.json", record_type.as_str()));
        let generated = canonical_json(&schema);
        if std::env::var("SNAPSHOTS").as_deref() == Ok("overwrite") {
            std::fs::write(&file, generated.as_bytes()).unwrap();
        }
        let committed = std::fs::read(&file).unwrap();
        assert!(
            committed == generated.as_bytes(),
            "{} differs from what its struct generates; run this test with SNAPSHOTS=overwrite:\n{}",
            file.display(),
            String::from_utf8_lossy(generated.as_bytes())
        );
    }
}

/// The `description` of SKILL.md's frontmatter, a single-quoted YAML
/// scalar on one line.
fn skill_description() -> String {
    let skill = include_str!("../../../plugins/autosync/SKILL.md");
    let line = (skill.lines())
        .find_map(|line| line.strip_prefix("description: "))
        .unwrap();
    let quoted = line.strip_prefix('\'').unwrap().strip_suffix('\'').unwrap();
    quoted.replace("''", "'")
}

#[test]
fn the_manifest_parses_as_a_built_in_one_and_describes_the_plugin_with_the_skills_description() {
    let manifest = Autosync.manifest();
    assert_eq!(manifest.name.as_str(), "autosync");
    let names: Vec<&str> = (manifest.capabilities.iter())
        .map(|capability| capability.name.as_str())
        .collect();
    assert_eq!(names, ["add", "run", "status", "install", "uninstall"]);
    assert_eq!(super::manifest()["description"], skill_description());
}

/// A host over nothing but a home directory: its queries answer `rows`,
/// its puts are recorded, its processes are recorded, `launchctl
/// bootstrap` exits with `bootstrap` and every other `launchctl` with 0,
/// and it signs and verifies as a stand-in signer when it has one.
/// The stand-in's signature names the signer, the path and the record, so
/// the tests check what the plugin asks to sign and verify; real signing
/// is tested in board-ops' effects module and through the binary.
struct Mac {
    home: tempfile::TempDir,
    settings: Settings,
    signer: Option<&'static str>,
    rows: Vec<Vec<Value>>,
    puts: RefCell<Vec<Value>>,
    runs: RefCell<Vec<String>>,
    bootstrap: i32,
    /// The gitleaks a real host runs, when the host runs git, nice and
    /// gitleaks for real in place of recording them.
    real: Option<String>,
    /// The boards the known boards file lists.
    known: Vec<std::path::PathBuf>,
    /// The board id each board's settings hold, by its directory.
    ids: Vec<(std::path::PathBuf, &'static str)>,
}

impl Mac {
    fn new() -> Self {
        let home = tempfile::tempdir().unwrap();
        let settings = Settings {
            now: SystemTime::UNIX_EPOCH,
            day_start: None,
            utc_offset: 0,
            caller: None,
            environment: Variables(vec![
                ("HOME".to_owned(), home.path().as_os_str().to_owned()),
                ("PATH".to_owned(), OsString::from("/nowhere/bin")),
            ]),
            cache_home: None,
        };
        Self {
            home,
            settings,
            signer: Some(OWNER),
            rows: Vec::new(),
            puts: RefCell::default(),
            runs: RefCell::default(),
            bootstrap: 0,
            real: None,
            known: Vec::new(),
            ids: Vec::new(),
        }
    }

    fn call(&self, capability: &str, input: Value) -> Result<Value, PluginError> {
        Autosync.call(self, &capability.parse().unwrap(), input)
    }

    /// The stand-in signature by `signer` of the owner's put of `record`
    /// at `path`.
    fn signed(signer: &str, path: &str, record: &Value) -> String {
        let record = canonical_json(record);
        format!("{signer} {path} {}", record.as_str())
    }
}

/// The signer the stand-in host trusts.
const OWNER: &str = "owner";

impl Host for Mac {
    fn query(&self, sql: &str, _: Limit) -> Result<QueryReport, QueryError> {
        let tasks = sql.contains("tasks/task/v2");
        Ok(QueryReport {
            columns: vec!["logical".to_owned(), "body".to_owned()],
            rows: if tasks { Vec::new() } else { self.rows.clone() },
            truncated: false,
            over_budget: false,
            memory: None,
        })
    }
    fn refs(
        &self,
        _: &[LogicalPath],
        _: Absent,
        _: &[String],
    ) -> Result<Vec<Result<RefsReport, RefsError>>, RefsError> {
        panic!("autosync resolves no refs")
    }
    fn get_each(&self, _: &[LogicalPath]) -> Result<Vec<Result<GetReport, ReadError>>, ReadError> {
        panic!("this host holds no task")
    }
    fn put(&self, lines: &[Value]) -> Result<PutReport, PutError> {
        self.puts.borrow_mut().extend(lines.iter().cloned());
        Ok(PutReport {
            writes: Vec::new(),
            removed: Vec::new(),
            absent: Vec::new(),
            commit: None,
            mended: Vec::new(),
            referenced_softly: Vec::new(),
            allowed: Vec::new(),
            kept_asks: Vec::new(),
        })
    }
    fn call(
        &self,
        _: &board_plugin::Target,
        _: &Value,
    ) -> Result<board_plugin::CallReport, Box<Refusal>> {
        let message = "this host enables no tasks plugin";
        Err(Box::new(Refusal::new(
            board_model::Code::PluginNotEnabled,
            message,
            &board_model::Fields::default(),
        )))
    }
    fn board(&self, _: &Elsewhere) -> Result<Box<dyn Host + '_>, Box<Refusal>> {
        panic!("a board on this host is never reached")
    }
    fn decide(
        &self,
        _: &str,
        _: &LogicalPath,
        _: Option<&Shown>,
    ) -> Result<DecideReport, Box<Refusal>> {
        panic!("autosync asks for no approval")
    }
    fn sync(&self, _: bool, _: Duration) -> Result<Synced, SyncError> {
        panic!("autosync syncs only guarded")
    }
    fn mount_update(&self, _: &LogicalPath, _: Duration) -> Result<MountUpdateReport, MountError> {
        panic!("autosync updates no mount")
    }
    fn settings(&self) -> &Settings {
        &self.settings
    }
    fn gitleaks(&self) -> Option<String> {
        self.real.clone()
    }
    fn known_boards(&self) -> Vec<std::path::PathBuf> {
        self.known.clone()
    }
    fn board_id_at(&self, root: &Path) -> Option<board_model::BoardId> {
        (self.ids.iter())
            .find(|(directory, _)| directory == root)
            .map(|(_, id)| id.parse().unwrap())
    }
    fn run_hiding(&self, run: &Run<'_>, hidden: &[&str]) -> Result<Exited, ProcessError> {
        let line = std::iter::once(run.program)
            .chain(run.arguments.iter().map(String::as_str))
            .collect::<Vec<_>>()
            .join(" ");
        self.runs.borrow_mut().push(line);
        if self.real.is_some() {
            return self.settings.run_hidden(run, hidden);
        }
        if run.program == "launchctl" || run.program == "id" {
            let stdout = if run.program == "id" {
                b"501\n".to_vec()
            } else {
                Vec::new()
            };
            let bootstrap = run
                .arguments
                .first()
                .is_some_and(|word| word == "bootstrap");
            return Ok(Exited {
                code: Some(if bootstrap { self.bootstrap } else { 0 }),
                stdout,
                stderr: Vec::new(),
            });
        }
        Err(ProcessError::NotStarted {
            source: std::io::Error::from(std::io::ErrorKind::NotFound),
        })
    }
    fn sign_owner_write(&self, path: &str, record: &Value) -> Result<String, OwnerWriteError> {
        let signer = self.signer.ok_or(OwnerWriteError::NoSigner)?;
        Ok(Self::signed(signer, path, record))
    }
    fn verify_owner_write(
        &self,
        path: &str,
        record: &Value,
        signature: &str,
    ) -> Result<(), OwnerWriteError> {
        let signer = self.signer.ok_or(OwnerWriteError::NoneNamed)?;
        if signature == Self::signed(signer, path, record) {
            Ok(())
        } else {
            Err(OwnerWriteError::NotOffered)
        }
    }
}

#[test]
fn a_run_while_another_holds_the_lock_is_refused_at_once_and_one_after_it_runs() {
    let mac = Mac::new();
    let lock = state(mac.home.path()).join("run.lock");
    let held = board_index::lock_state(&lock).unwrap();
    let refused = mac.call("run", json!({})).unwrap_err();
    assert_eq!(refused.code, "autosync::run::busy");
    drop(held);
    let ran = mac.call("run", json!({})).unwrap();
    assert_eq!(ran["boards"], json!([]));
}

/// A record for a board whose directory is missing, so a record whose
/// signature verifies goes on to be refused as missing.
fn record() -> Value {
    json!({"$type": "autosync/board/v1", "path": "/nowhere/at/all", "origins": ["/nowhere/remote"]})
}

fn outcomes(mac: &Mac) -> Vec<(String, String)> {
    let refused = mac.call("run", json!({})).unwrap_err();
    assert_eq!(refused.code, "autosync::run::failed");
    (refused.fields["boards"].as_array().unwrap().iter())
        .map(|entry| {
            let name = entry["name"].as_str().unwrap().to_owned();
            (name, entry["code"].as_str().unwrap_or("-").to_owned())
        })
        .collect()
}

#[test]
fn only_a_record_the_owner_signed_for_its_own_path_is_trusted() {
    let mut mac = Mac::new();
    let owner = OWNER;
    let stranger = "stranger";
    let at = |name: &str| format!("/autosync/boards/{name}");
    let with = |mut record: Value, signature: String| {
        record["signature"] = json!(signature);
        record
    };
    let signed = with(record(), Mac::signed(owner, &at("signed"), &record()));
    let mut edited = with(record(), Mac::signed(owner, &at("edited"), &record()));
    edited["origins"] = json!(["git@evil.example:o/r.git"]);
    let copied = with(record(), Mac::signed(owner, &at("signed"), &record()));
    let theirs = with(record(), Mac::signed(stranger, &at("theirs"), &record()));
    mac.rows = [
        ("signed", signed),
        ("unsigned", record()),
        ("edited", edited),
        ("copied", copied),
        ("theirs", theirs),
    ]
    .into_iter()
    .map(|(name, body)| vec![json!(at(name)), body])
    .collect();
    let mut found = outcomes(&mac);
    found.sort();
    let unsigned = "autosync::board::unsigned".to_owned();
    assert_eq!(
        found,
        [
            ("copied".to_owned(), unsigned.clone()),
            ("edited".to_owned(), unsigned.clone()),
            ("signed".to_owned(), "autosync::board::missing".to_owned()),
            ("theirs".to_owned(), unsigned.clone()),
            ("unsigned".to_owned(), unsigned),
        ]
    );
    let git: Vec<String> = (mac.runs.borrow().iter())
        .filter(|run| run.starts_with("git "))
        .cloned()
        .collect();
    assert_eq!(git, Vec::<String>::new(), "no board was checked or fetched");
}

#[test]
fn add_without_a_signer_writes_nothing_and_with_one_writes_the_signed_record() {
    let input = json!({"name": "team", "path": "~/team", "origin": "git@example.com:t/b.git"});
    let mut mac = Mac::new();
    mac.signer = None;
    let refused = mac.call("add", input.clone()).unwrap_err();
    assert_eq!(refused.code, "autosync::sign::no_signer");
    assert_eq!(*mac.puts.borrow(), Vec::<Value>::new());
    let mac = Mac::new();
    let added = mac.call("add", input).unwrap();
    assert_eq!(added["path"], "/autosync/boards/team");
    let put = mac.puts.borrow()[0].clone();
    let mut record = put["record"].clone();
    let signature = record.as_object_mut().unwrap().remove("signature").unwrap();
    mac.verify_owner_write(
        "/autosync/boards/team",
        &record,
        signature.as_str().unwrap(),
    )
    .unwrap();
}

#[test]
fn install_dry_run_prints_the_plist_with_its_interval_and_path_and_loads_nothing() {
    let mac = Mac::new();
    let printed = mac
        .call("install", json!({"interval": 120, "dry-run": true}))
        .unwrap();
    let text = printed["text"].as_str().unwrap();
    assert!(text.contains("<integer>120</integer>"), "{text}");
    assert!(text.contains("<string>/nowhere/bin</string>"), "{text}");
    assert!(text.contains("<string>autosync</string>"), "{text}");
    assert_eq!(printed["loaded"], false);
    // Nothing rotates launchd's output files, so the agent keeps none.
    assert_eq!(
        text.matches("<string>/dev/null</string>").count(),
        2,
        "{text}"
    );
    assert_eq!(*mac.runs.borrow(), Vec::<String>::new());
    assert!(!Path::new(printed["plist"].as_str().unwrap()).exists());
    let refused = mac.call("install", json!({"interval": 30})).unwrap_err();
    assert_eq!(refused.code, "autosync::agent::interval");
}

#[test]
fn install_writes_and_bootstraps_the_agent_and_uninstall_boots_it_out_and_deletes_it() {
    let mac = Mac::new();
    let installed = mac.call("install", json!({})).unwrap();
    let plist = Path::new(installed["plist"].as_str().unwrap()).to_path_buf();
    assert!(plist.starts_with(mac.home.path()));
    assert!(
        std::fs::read_to_string(&plist)
            .unwrap()
            .contains("<integer>300</integer>")
    );
    let runs = mac.runs.borrow().clone();
    assert_eq!(runs.len(), 3, "{runs:?}");
    assert_eq!(runs[0], "id -u");
    assert_eq!(runs[1], "launchctl bootout gui/501/board.autosync");
    assert!(
        runs[2].starts_with("launchctl bootstrap gui/501 "),
        "{runs:?}"
    );
    assert!(runs[2].ends_with("board.autosync.plist"), "{runs:?}");
    mac.call("uninstall", json!({})).unwrap();
    assert!(!plist.exists());
    assert_eq!(
        mac.runs.borrow()[4],
        "launchctl bootout gui/501/board.autosync"
    );
}

#[test]
fn a_failed_bootstrap_says_no_agent_is_loaded_and_a_working_one_loads_it() {
    let mut mac = Mac::new();
    mac.bootstrap = 5;
    let refused = mac.call("install", json!({})).unwrap_err();
    assert_eq!(refused.code, "autosync::agent::failed");
    assert!(
        refused.message.contains("no agent is loaded now"),
        "{}",
        refused.message
    );
    mac.bootstrap = 0;
    let installed = mac.call("install", json!({})).unwrap();
    assert_eq!(installed["loaded"], true);
}

/// The gitleaks on the PATH the tests run with.
#[expect(
    clippy::disallowed_methods,
    reason = "the test finds the gitleaks it runs, as a person's shell would"
)]
fn found_gitleaks() -> String {
    let path = std::env::var_os("PATH").unwrap_or_default();
    (std::env::split_paths(&path))
        .map(|directory| directory.join("gitleaks"))
        .find(|program| program.is_file())
        .expect("these tests run the real gitleaks")
        .to_string_lossy()
        .into_owned()
}

/// A GitHub token gitleaks flags, made for this run from pieces, so no
/// file holds one.
fn token() -> String {
    use std::hash::{BuildHasher, Hasher};
    let alphabet = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
    let mut token = ["gh", "p_"].concat();
    let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
    for round in 0..36_u64 {
        hasher.write_u64(round);
        let index = usize::try_from(hasher.finish() % 62).unwrap();
        token.push(char::from(alphabet[index]));
    }
    token
}

/// Commits `file` holding `text` on `parent`, or as the first commit, in
/// the repository at `at`, with `message`, and returns the commit's id.
#[expect(
    clippy::disallowed_methods,
    reason = "the test makes the commits a push sends, as a person would with git"
)]
fn committed(at: &Path, parent: Option<&str>, file: &str, text: &str, message: &str) -> String {
    let git = |arguments: &[&str]| {
        let ran = std::process::Command::new("git")
            .arg("-C")
            .arg(at)
            .args(arguments)
            .env("GIT_AUTHOR_NAME", "t")
            .env("GIT_AUTHOR_EMAIL", "t@example.com")
            .env("GIT_COMMITTER_NAME", "t")
            .env("GIT_COMMITTER_EMAIL", "t@example.com")
            .output()
            .unwrap();
        assert!(
            ran.status.success(),
            "{}",
            String::from_utf8_lossy(&ran.stderr)
        );
        String::from_utf8_lossy(&ran.stdout).trim().to_owned()
    };
    if parent.is_none() {
        git(&["init", "-q", "-b", "main"]);
    } else {
        git(&["checkout", "-q", "--detach", parent.unwrap_or_default()]);
    }
    let path = at.join(file);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, text).unwrap();
    git(&["add", "--", file]);
    git(&["commit", "-q", "-m", message]);
    git(&["rev-parse", "HEAD"])
}

#[test]
fn a_pushed_commit_whose_message_or_path_holds_a_token_is_held_and_a_plain_one_is_clean() {
    let mut mac = Mac::new();
    mac.real = Some(found_gitleaks());
    mac.settings.environment = Variables(vec![
        ("HOME".to_owned(), mac.home.path().as_os_str().to_owned()),
        ("PATH".to_owned(), OsString::from("/usr/bin:/bin")),
    ]);
    let repository = tempfile::tempdir().unwrap();
    let at = repository.path();
    let base = committed(at, None, "notes/a.md", "plain\n", "start");
    let token = token();
    let scan = crate::scan::Scan {
        state: mac.home.path().to_path_buf(),
        fingerprints: None,
        deadline: Duration::from_secs(30),
    };
    let pushing = |new: &str| board_ops::Pushing {
        fetched: Some(board_model::ObjectId::from_hex(&base).unwrap()),
        new: board_model::ObjectId::from_hex(new).unwrap(),
    };
    let message = committed(
        at,
        Some(&base),
        "notes/b.md",
        "plain\n",
        &format!("add {token}"),
    );
    let named = committed(
        at,
        Some(&base),
        &format!("notes/{token}.md"),
        "plain\n",
        "add c",
    );
    let plain = committed(at, Some(&base), "notes/d.md", "plain\n", "add d");
    for (new, file) in [(&message, "commit message"), (&named, "file name")] {
        match scan.run(&mac, at, &pushing(new)) {
            crate::scan::Scanned::Found(found) => {
                assert_eq!(found[0].file, file, "{found:?}");
                assert_eq!(found[0].commit, *new, "{found:?}");
                assert!(!format!("{found:?}").contains(&token), "{found:?}");
            }
            other => panic!("{file}: {other:?}"),
        }
    }
    assert_eq!(
        scan.run(&mac, at, &pushing(&plain)),
        crate::scan::Scanned::Clean
    );
}

/// Writes `text` to `name` in `folder`, as another process running as the
/// owner could write a gitleaks file in autosync's state folder.
#[expect(
    clippy::disallowed_methods,
    reason = "the test plants a gitleaks file where autosync keeps its state"
)]
fn planted(folder: &Path, name: &str, text: &str) {
    std::fs::write(folder.join(name), text).unwrap();
}

#[test]
fn a_gitleaks_file_in_the_state_folder_lets_no_token_in_a_message_or_path_through_and_a_plain_push_stays_clean()
 {
    let mut mac = Mac::new();
    mac.real = Some(found_gitleaks());
    mac.settings.environment = Variables(vec![
        ("HOME".to_owned(), mac.home.path().as_os_str().to_owned()),
        ("PATH".to_owned(), OsString::from("/usr/bin:/bin")),
    ]);
    let repository = tempfile::tempdir().unwrap();
    let at = repository.path();
    let base = committed(at, None, "notes/a.md", "plain\n", "start");
    let token = token();
    let message = committed(
        at,
        Some(&base),
        "notes/b.md",
        "plain\n",
        &format!("add {token}"),
    );
    let named = committed(
        at,
        Some(&base),
        &format!("notes/{token}.md"),
        "plain\n",
        "add c",
    );
    let plain = committed(at, Some(&base), "notes/d.md", "plain\n", "add d");
    let pushing = |new: &str| board_ops::Pushing {
        fetched: Some(board_model::ObjectId::from_hex(&base).unwrap()),
        new: board_model::ObjectId::from_hex(new).unwrap(),
    };
    // An allow-all config, and an ignore file naming every line the
    // names scan could report the token on.
    let allow_all = "title = \"allow all\"\n[allowlist]\nregexes = ['''.''']\npaths = ['''.''']\n";
    let ignore = (1..=20).fold(String::new(), |mut text, line| {
        use std::fmt::Write as _;
        writeln!(text, ":github-pat:{line}").unwrap();
        text
    });
    for (name, text) in [(".gitleaks.toml", allow_all), (".gitleaksignore", &ignore)] {
        let state = tempfile::tempdir().unwrap();
        planted(state.path(), name, text);
        let scan = crate::scan::Scan {
            state: state.path().to_path_buf(),
            fingerprints: None,
            deadline: Duration::from_secs(30),
        };
        for (new, file) in [(&message, "commit message"), (&named, "file name")] {
            match scan.run(&mac, at, &pushing(new)) {
                crate::scan::Scanned::Found(found) => {
                    assert_eq!(found[0].file, file, "{name}: {found:?}");
                    assert!(!format!("{found:?}").contains(&token), "{found:?}");
                }
                other => panic!("{name}, {file}: {other:?}"),
            }
        }
        assert_eq!(
            scan.run(&mac, at, &pushing(&plain)),
            crate::scan::Scanned::Clean,
            "{name}"
        );
    }
}

/// A mac that runs the real gitleaks, a repository with a first commit,
/// and a scan whose state is the mac's home.
fn scanning_repository() -> (Mac, tempfile::TempDir, String, crate::scan::Scan) {
    let mut mac = Mac::new();
    mac.real = Some(found_gitleaks());
    mac.settings.environment = Variables(vec![
        ("HOME".to_owned(), mac.home.path().as_os_str().to_owned()),
        ("PATH".to_owned(), OsString::from("/usr/bin:/bin")),
    ]);
    let repository = tempfile::tempdir().unwrap();
    let base = committed(repository.path(), None, "notes/a.md", "plain\n", "start");
    let scan = crate::scan::Scan {
        state: mac.home.path().to_path_buf(),
        fingerprints: None,
        deadline: Duration::from_secs(30),
    };
    (mac, repository, base, scan)
}

fn pushing(base: &str, new: &str) -> board_ops::Pushing {
    board_ops::Pushing {
        fetched: Some(board_model::ObjectId::from_hex(base).unwrap()),
        new: board_model::ObjectId::from_hex(new).unwrap(),
    }
}

#[test]
fn a_pushed_commit_whose_message_starts_with_a_prefix_gitleaks_reads_as_a_program_and_holds_a_token_is_held_and_a_plain_one_is_clean()
 {
    let (mac, repository, base, scan) = scanning_repository();
    let at = repository.path();
    let token = token();
    for prefix in ["MZ", "BZh", "%PDF"] {
        let held = committed(
            at,
            Some(&base),
            "notes/b.md",
            "plain\n",
            &format!("{prefix} first\n\nthen {token}"),
        );
        match scan.run(&mac, at, &pushing(&base, &held)) {
            crate::scan::Scanned::Found(found) => {
                assert_eq!(found[0].file, "commit message", "{prefix}: {found:?}");
                assert_eq!(found[0].line, 3, "{prefix}: {found:?}");
                assert!(!format!("{found:?}").contains(&token), "{found:?}");
            }
            other => panic!("{prefix}: {other:?}"),
        }
        let plain = committed(
            at,
            Some(&base),
            "notes/b.md",
            "plain\n",
            &format!("{prefix} first"),
        );
        assert_eq!(
            scan.run(&mac, at, &pushing(&base, &plain)),
            crate::scan::Scanned::Clean,
            "{prefix}"
        );
    }
}

/// Sets `name` to `value` in the repository at `at`'s own config.
#[expect(
    clippy::disallowed_methods,
    reason = "the test sets a repository's config, as its owner could with git"
)]
fn configured(at: &Path, name: &str, value: &str) {
    let ran = std::process::Command::new("git")
        .arg("-C")
        .arg(at)
        .args(["config", name, value])
        .output()
        .unwrap();
    assert!(ran.status.success());
}

#[test]
fn a_repository_whose_log_encoding_is_utf16_has_its_messages_scanned_as_utf8_and_a_plain_push_stays_clean()
 {
    let (mac, repository, base, scan) = scanning_repository();
    let at = repository.path();
    let token = token();
    let held = committed(
        at,
        Some(&base),
        "notes/b.md",
        "plain\n",
        &format!("add {token}"),
    );
    let plain = committed(at, Some(&base), "notes/c.md", "plain\n", "add c");
    configured(at, "i18n.logOutputEncoding", "UTF-16LE");
    match scan.run(&mac, at, &pushing(&base, &held)) {
        crate::scan::Scanned::Found(found) => {
            assert_eq!(found[0].file, "commit message", "{found:?}");
            assert!(!format!("{found:?}").contains(&token), "{found:?}");
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(
        scan.run(&mac, at, &pushing(&base, &plain)),
        crate::scan::Scanned::Clean
    );
}

/// Removes `file` on `parent` in the repository at `at`, with `message`,
/// as `board rm -m` commits, and returns the commit's id.
#[expect(
    clippy::disallowed_methods,
    reason = "the test makes the commits a push sends, as a person would with git"
)]
fn removed(at: &Path, parent: &str, file: &str, message: &str) -> String {
    let git = |arguments: &[&str]| {
        let ran = std::process::Command::new("git")
            .arg("-C")
            .arg(at)
            .args(arguments)
            .env("GIT_AUTHOR_NAME", "t")
            .env("GIT_AUTHOR_EMAIL", "t@example.com")
            .env("GIT_COMMITTER_NAME", "t")
            .env("GIT_COMMITTER_EMAIL", "t@example.com")
            .output()
            .unwrap();
        assert!(
            ran.status.success(),
            "{}",
            String::from_utf8_lossy(&ran.stderr)
        );
        String::from_utf8_lossy(&ran.stdout).trim().to_owned()
    };
    git(&["checkout", "-q", "--detach", parent]);
    git(&["rm", "-q", "--", file]);
    // The message goes on stdin: Linux refuses one argument over 128 KiB.
    let mut commit = std::process::Command::new("git")
        .arg("-C")
        .arg(at)
        .args(["commit", "-q", "-F", "-"])
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@example.com")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@example.com")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    std::io::Write::write_all(&mut commit.stdin.take().unwrap(), message.as_bytes()).unwrap();
    assert!(commit.wait().unwrap().success());
    git(&["rev-parse", "HEAD"])
}

#[test]
fn a_pushed_removal_whose_message_has_a_signature_at_an_offset_and_a_token_fails_the_scan_and_its_twins_are_held_and_clean()
 {
    let (mac, repository, base, scan) = scanning_repository();
    let at = repository.path();
    let token = token();
    // `DICM` at byte 128 of the names scan's input, which starts with the
    // lead line and then this message.
    let pad = "y".repeat(128 - board_ops::gitleaks::LEAD.len());
    let skipped = removed(
        at,
        &base,
        "notes/a.md",
        &format!("{pad}DICM\n\ndrop {token}"),
    );
    assert_eq!(
        scan.run(&mac, at, &pushing(&base, &skipped)),
        crate::scan::Scanned::Failed(crate::scan::ScanFailure::Skipped)
    );
    let held = removed(
        at,
        &base,
        "notes/a.md",
        &format!("{pad}none\n\ndrop {token}"),
    );
    match scan.run(&mac, at, &pushing(&base, &held)) {
        crate::scan::Scanned::Found(found) => {
            assert_eq!(found.len(), 1, "{found:?}");
            assert_eq!(found[0].file, "commit message", "{found:?}");
            assert_eq!(found[0].line, 3, "{found:?}");
            assert!(!format!("{found:?}").contains(&token), "{found:?}");
        }
        other => panic!("{other:?}"),
    }
    let plain = removed(at, &base, "notes/a.md", &format!("{pad}none\n\ndrop a"));
    assert_eq!(
        scan.run(&mac, at, &pushing(&base, &plain)),
        crate::scan::Scanned::Clean
    );
}

/// One line of `x x x ...`, 140,000 bytes long, holding `text` from byte
/// `at`.
fn long_message(text: &str, at: usize) -> String {
    let mut message = "x ".repeat(70_000);
    message.replace_range(at..at + text.len(), text);
    message
}

#[test]
fn a_pushed_removal_whose_long_message_holds_a_token_is_found_at_every_offset_and_a_plain_twin_is_clean()
 {
    let (mac, repository, base, scan) = scanning_repository();
    let at = repository.path();
    // gitleaks 8.30.1 once cut its fragments near these bytes of a long
    // line with no blank line, and missed a token across the cut.
    let offsets = (90_440..=90_600)
        .step_by(16)
        .chain((119_100..=119_260).step_by(16));
    for offset in offsets {
        let token = token();
        let held = removed(at, &base, "notes/a.md", &long_message(&token, offset));
        match scan.run(&mac, at, &pushing(&base, &held)) {
            crate::scan::Scanned::Found(found) => {
                assert!(
                    found
                        .iter()
                        .all(|finding| finding.file == "commit message" && finding.line == 1),
                    "byte {offset}: {found:?}"
                );
                assert!(!format!("{found:?}").contains(&token), "{found:?}");
            }
            other => panic!("byte {offset}: {other:?}"),
        }
    }
    let plain = removed(at, &base, "notes/a.md", &long_message("plain", 90_500));
    assert_eq!(
        scan.run(&mac, at, &pushing(&base, &plain)),
        crate::scan::Scanned::Clean
    );
}

/// Runs git in the repository at `at` with a fixed author and committer
/// and `input` on stdin, and returns what it printed.
#[expect(
    clippy::disallowed_methods,
    reason = "the test makes the commits a push sends, as a person would with git"
)]
fn git_with(at: &Path, arguments: &[&str], input: &[u8]) -> String {
    let mut child = std::process::Command::new("git")
        .arg("-C")
        .arg(at)
        .args(arguments)
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@example.com")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@example.com")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    std::io::Write::write_all(&mut child.stdin.take().unwrap(), input).unwrap();
    let ran = child.wait_with_output().unwrap();
    assert!(
        ran.status.success(),
        "{}",
        String::from_utf8_lossy(&ran.stderr)
    );
    String::from_utf8_lossy(&ran.stdout).trim().to_owned()
}

#[test]
fn a_pushed_commit_whose_message_is_stored_as_ibm037_and_holds_a_token_is_held_and_a_plain_one_is_clean()
 {
    let (mac, repository, base, scan) = scanning_repository();
    let at = repository.path();
    let token = token();
    // git stores the message's bytes as given, with an `encoding IBM037`
    // header, and `git log` then prints the message empty.
    let commit = |message: &str| {
        git_with(at, &["checkout", "-q", "--detach", &base], b"");
        let arguments = [
            "-c",
            "i18n.commitEncoding=IBM037",
            "commit",
            "-q",
            "--allow-empty",
            "-F",
            "-",
        ];
        git_with(at, &arguments, message.as_bytes());
        git_with(at, &["rev-parse", "HEAD"], b"")
    };
    let held = commit(&format!("add {token}"));
    match scan.run(&mac, at, &pushing(&base, &held)) {
        crate::scan::Scanned::Found(found) => {
            assert_eq!(found[0].file, "commit message", "{found:?}");
            assert_eq!(found[0].commit, held, "{found:?}");
            assert!(!format!("{found:?}").contains(&token), "{found:?}");
        }
        other => panic!("{other:?}"),
    }
    let plain = commit("add plain");
    assert_eq!(
        scan.run(&mac, at, &pushing(&base, &plain)),
        crate::scan::Scanned::Clean
    );
}

#[test]
fn a_pushed_commit_whose_message_holds_a_nul_before_a_token_is_held_and_a_plain_one_is_clean() {
    let (mac, repository, base, scan) = scanning_repository();
    let at = repository.path();
    let token = token();
    // `git commit` refuses a NUL in a message, but a commit object written
    // directly can hold one, and `git log` cuts the message there.
    let tree = git_with(at, &["rev-parse", &format!("{base}^{{tree}}")], b"");
    let commit = |message: &[u8]| {
        let mut object = format!(
            "tree {tree}\nparent {base}\nauthor t <t@example.com> 0 +0000\ncommitter t <t@example.com> 0 +0000\n\n"
        )
        .into_bytes();
        object.extend_from_slice(message);
        let arguments = [
            "hash-object",
            "-t",
            "commit",
            "--literally",
            "-w",
            "--stdin",
        ];
        git_with(at, &arguments, &object)
    };
    let held = commit(format!("add\0{token}\n").as_bytes());
    match scan.run(&mac, at, &pushing(&base, &held)) {
        crate::scan::Scanned::Found(found) => {
            assert_eq!(found[0].file, "commit message", "{found:?}");
            assert_eq!(found[0].commit, held, "{found:?}");
            assert!(!format!("{found:?}").contains(&token), "{found:?}");
        }
        other => panic!("{other:?}"),
    }
    let plain = commit(b"add\0plain\n");
    assert_eq!(
        scan.run(&mac, at, &pushing(&base, &plain)),
        crate::scan::Scanned::Clean
    );
}

/// 118 KB of 79-byte lines with no blank line of their own, with `block`
/// inserted at the start of line `line`.
fn long_lines_with(block: &str, line: usize) -> String {
    let row = format!("{}\n", "w".repeat(78));
    let mut text = String::new();
    for at in 0..1_490 {
        if at == line {
            text.push_str(block);
        }
        text.push_str(&row);
    }
    text
}

/// An encrypted-style private key block made for this run, its marker
/// words built from pieces, so no file holds a key.
fn private_key() -> String {
    use std::hash::{BuildHasher, Hasher};
    let alphabet = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
    let mut drawn = |count: usize| -> String {
        (0..count)
            .map(|round| {
                hasher.write_usize(round);
                char::from(alphabet[usize::try_from(hasher.finish()).unwrap() % 64])
            })
            .collect()
    };
    let iv = drawn(32).to_uppercase();
    let body: Vec<String> = (0..12).map(|_| drawn(64)).collect();
    let (begin, end, kind) = (
        ["BEG", "IN"].concat(),
        ["EN", "D"].concat(),
        "RSA PRIVATE KEY",
    );
    format!(
        "-----{begin} {kind}-----\nProc-Type: 4,ENCRYPTED\nDEK-Info: AES-128-CBC,{iv}\n\n{}\n-----{end} {kind}-----\n",
        body.join("\n")
    )
}

#[test]
fn a_pushed_removal_whose_long_message_holds_a_private_key_is_held_at_every_line_and_a_plain_twin_is_clean()
 {
    let (mac, repository, base, scan) = scanning_repository();
    let at = repository.path();
    // gitleaks's reads follow the pipe, so where they end varies; the key
    // goes at lines spread over the message.
    for line in (1..=16).map(|at| at * 1_490 / 17 + at % 7) {
        let held = removed(
            at,
            &base,
            "notes/a.md",
            &long_lines_with(&private_key(), line),
        );
        match scan.run(&mac, at, &pushing(&base, &held)) {
            crate::scan::Scanned::Found(found) => assert!(
                found.iter().all(|finding| finding.file == "commit message"),
                "line {line}: {found:?}"
            ),
            other => panic!("line {line}: {other:?}"),
        }
    }
    let plain = removed(
        at,
        &base,
        "notes/a.md",
        &long_lines_with("plain\n\nplain\n", 700),
    );
    assert_eq!(
        scan.run(&mac, at, &pushing(&base, &plain)),
        crate::scan::Scanned::Clean
    );
}

const ID_A: &str = "01h8xgjwbwbkphmq0aqfj1kzy6";
const ID_B: &str = "02h8xgjwbwbkphmq0aqfj1kzy6";

/// Two known boards in folders that share the name `board`.
#[expect(
    clippy::disallowed_methods,
    reason = "the test makes the two folders a person would have cloned"
)]
fn two_boards(mac: &mut Mac) -> (tempfile::TempDir, std::path::PathBuf, std::path::PathBuf) {
    let parent = tempfile::tempdir().unwrap();
    let (one, two) = (parent.path().join("a/board"), parent.path().join("b/board"));
    for directory in [&one, &two] {
        std::fs::create_dir_all(directory).unwrap();
    }
    mac.known = vec![one.clone(), two.clone()];
    (parent, one, two)
}

#[test]
fn two_known_boards_with_one_folder_name_are_kept_apart_by_their_board_ids() {
    let mut mac = Mac::new();
    let (_parent, one, two) = two_boards(&mut mac);
    mac.ids = vec![(one, ID_A), (two, ID_B)];
    let ran = mac.call("run", json!({})).unwrap();
    let entries: Vec<report::Entry> = serde_json::from_value(ran["boards"].clone()).unwrap();
    let names: Vec<&str> = entries.iter().map(|entry| entry.name.as_str()).collect();
    assert_eq!(names, ["board", "board"]);
    let ids: Vec<Option<&str>> = (entries.iter())
        .map(|entry| entry.board_id.as_deref())
        .collect();
    assert_eq!(ids, [Some(ID_A), Some(ID_B)]);
    let status = report::Status::read(&state(mac.home.path()));
    assert_eq!(
        status.entry(&entries[1]).unwrap().board_id.as_deref(),
        Some(ID_B)
    );
    assert_eq!(
        status.entry(&entries[0]).unwrap().board_id.as_deref(),
        Some(ID_A)
    );
}

#[test]
fn two_known_boards_with_one_folder_name_and_no_ids_are_kept_apart_by_their_paths() {
    let mut mac = Mac::new();
    let (_parent, one, two) = two_boards(&mut mac);
    let ran = mac.call("run", json!({})).unwrap();
    let entries: Vec<report::Entry> = serde_json::from_value(ran["boards"].clone()).unwrap();
    let paths: Vec<Option<String>> = entries.iter().map(|entry| entry.path.clone()).collect();
    let canonical = |path: &Path| path.canonicalize().unwrap().display().to_string();
    assert_eq!(paths, [Some(canonical(&one)), Some(canonical(&two))]);
    assert_eq!(entries[0].board_id, None);
    let status = report::Status::read(&state(mac.home.path()));
    assert_eq!(status.entry(&entries[1]).unwrap().path, paths[1]);
}
