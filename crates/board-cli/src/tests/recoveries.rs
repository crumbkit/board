//! Every error leads somewhere (STANDARDS.md 25). crumbkit-test's recovery
//! check runs the built `board` from about 150 failing command lines and
//! follows each command a hint names, up to three hops; its twin check runs
//! each refusal beside a line one word apart that succeeds.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use crumbkit::FieldValue;
use crumbkit_test::{
    Allow, Check, Examples, Failing, FailureReader, ReadFailure, Recoveries, RecoveryStep, Rule,
    RuntimeFailing, RuntimePlace, Suite, Twin, Twins, Unprovoked,
};

use super::cli::words;
use super::help::{binary, build};
use super::plugins::{RESULT, TASKS, answering, lacking_a_schema, shipping};
use super::*;

/// Board's failures as crumbkit reads them: each error document, refused
/// answer and entry with a code, with its string fields, and as steps the
/// `board` commands its hint names in backticks. It records each `board
/// check` a hint says to run after a step Board cannot take ("then run").
#[derive(Default)]
struct BoardReader {
    then_run: RefCell<BTreeSet<String>>,
}

impl FailureReader for BoardReader {
    fn read(&self, out: &str, _err: &str) -> Vec<ReadFailure> {
        let Ok(document) = serde_json::from_str::<Value>(out) else {
            return Vec::new();
        };
        let failures = document["failures"].as_array().into_iter().flatten();
        let printed = (document["schema"] == "board/failure/v1").then_some(&document);
        printed
            .into_iter()
            .chain(failures.clone())
            .for_each(super::types::round_trips);
        let rows = document["data"].as_array().into_iter().flatten();
        std::iter::once(&document)
            .chain(failures)
            .chain(rows)
            .filter_map(|value| self.failure(value))
            .collect()
    }
}

impl BoardReader {
    fn failure(&self, value: &Value) -> Option<ReadFailure> {
        let code = value["code"].as_str()?;
        let fields = value["fields"].as_object().into_iter().flatten();
        let fields = fields
            .filter_map(|(name, value)| {
                Some((name.clone(), FieldValue::from_json(value)?.into_owned()))
            })
            .collect();
        let recovery = &value["recovery"];
        let call = recovery["call"].as_str().map(|call| format!("`{call}`"));
        let hint = (recovery["text"].as_str().or(value["hint"].as_str())).or(call.as_deref());
        let parts: Vec<&str> = hint.unwrap_or_default().split('`').collect();
        let then_run = (1..parts.len()).step_by(2).filter(|&at| {
            parts[at - 1].ends_with("then run ") && parts[at].starts_with("board check")
        });
        let then_run = then_run.map(|at| parts[at].to_owned());
        self.then_run.borrow_mut().extend(then_run);
        Some(ReadFailure::new(code.to_owned(), steps(hint)).with_fields(fields))
    }
}

/// The `board` commands `hint` names in backticks, or the hint as advice
/// when it names none. Board cannot know another board's directory or the
/// command a reader meant, so a command whose only placeholders are `<dir>`
/// and `<command>` is the reader's to finish, and no step.
fn steps(hint: Option<&str>) -> Vec<RecoveryStep> {
    let Some(hint) = hint else {
        return Vec::new();
    };
    let readers = |command: &&str| {
        let names: Vec<&str> = command.split('<').skip(1).collect();
        !names.is_empty()
            && names
                .iter()
                .all(|name| name.starts_with("dir>") || name.starts_with("command>"))
    };
    let runs: Vec<RecoveryStep> = hint
        .split('`')
        .skip(1)
        .step_by(2)
        .filter(|quoted| quoted.starts_with("board ") && !readers(quoted))
        .map(|quoted| RecoveryStep::Run(quoted.to_owned()))
        .collect();
    if runs.is_empty() {
        vec![RecoveryStep::Hint(hint.to_owned())]
    } else {
        runs
    }
}

/// Board's `code` as crumbkit's.
fn crumbkit_code(code: Code) -> crumbkit::Code<'static> {
    crumbkit::Code::runtime(code.as_str()).unwrap()
}

/// `scenario`, given an identity to commit as in its own git config, so
/// that what a put does never depends on the machine's git config.
fn identified(scenario: &Scenario) -> &Scenario {
    scenario.identified()
}

/// The starts of chains, or the twins, and the directories they run in,
/// which must outlive the checks. A board in `shared` serves several
/// starts, so no chain may change it.
#[derive(Default)]
struct Starts {
    /// Whether these are twins, so no board is built for a start alone.
    twins: bool,
    failing: Vec<Failing<'static>>,
    pairs: Vec<Twin<'static>>,
    untwinned: Vec<Allow>,
    kept: Vec<Box<dyn std::any::Any>>,
    shared: Vec<PathBuf>,
}

impl Starts {
    fn new(twins: bool) -> Self {
        Self {
            twins,
            ..Self::default()
        }
    }

    fn add(&mut self, place: &RuntimePlace, code: Code, line: &str) {
        if !self.twins {
            let failing = place.line(crumbkit_code(code), words(line));
            self.failing.push(failing.into_failing());
        }
    }

    /// A twin: `line`, refused with `code`, and `admitted`, one word apart.
    fn pair(&mut self, place: &RuntimePlace, code: Code, line: &str, admitted: &str) {
        if self.twins {
            let refused = place.line(crumbkit_code(code), words(line));
            self.pairs.push(refused.twin(words(admitted)));
        }
    }

    /// A twin: `line`, refused with `code`, and the same line without the
    /// place's variable `name`.
    fn variable(&mut self, place: &RuntimePlace, code: Code, line: &str, name: &'static str) {
        if self.twins {
            let refused = place.line(crumbkit_code(code), words(line));
            self.pairs.push(refused.variable_twin(name));
        }
    }

    /// `line`, refused with `code` for a reason no word of it names, which
    /// has no twin.
    fn untwinned(&mut self, place: &RuntimePlace, code: Code, line: &str, reason: &'static str) {
        if self.twins {
            let refused = place.line(crumbkit_code(code), words(line));
            self.untwinned.push(refused.untwinned(reason));
        }
    }

    fn keep(&mut self, scenario: Scenario) -> RuntimePlace {
        let place = RuntimeFailing::at(scenario.workdir());
        self.kept.push(Box::new(scenario));
        place
    }

    fn share(&mut self, scenario: Scenario) -> RuntimePlace {
        self.shared.push(scenario.workdir().to_path_buf());
        self.keep(scenario)
    }

    /// The seed board, as `seed_board` builds it, kept for the checks.
    fn seed(&mut self) -> RuntimePlace {
        let board = self.seed_board();
        self.keep(board)
    }

    /// The seed board, without its 16 MiB file, which `apart` reads
    /// instead, and with an identity, a symlink, a dangling link and a mount
    /// whose followed ref is gone.
    fn seed_board(&mut self) -> Scenario {
        let Seed { board, mounted, .. } = Seed::new();
        let unfollowed = mount_of(mounted.workdir().to_str().unwrap(), ObjectId::Sha1([1; 20]))
            .replace(r#""main""#, r#""gone""#);
        identified(&board)
            .write("json/large.json", Item::Deleted)
            .write("symlinked.json", Item::Symlink("projects"))
            .write(
                "links/gone.json",
                Item::File(r#"{"$type": "board/mount/v1", "path": "/projects/none"}"#),
            )
            .write("mount/unfollowed.json", Item::File(&unfollowed));
        self.kept.push(Box::new(mounted));
        board
    }
}

/// Every file and symlink below each shared board, with its bytes or target,
/// except `board.flock`, the empty file that the first put or sync of a clone
/// leaves in its git directory and that holds no state.
fn snapshot(boards: &[PathBuf]) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut files = BTreeMap::new();
    let mut pending = boards.to_vec();
    while let Some(directory) = pending.pop() {
        for entry in std::fs::read_dir(directory).unwrap() {
            let path = entry.unwrap().path();
            let kind = std::fs::symlink_metadata(&path).unwrap().file_type();
            if path.file_name().is_some_and(|name| name == "board.flock") {
                continue;
            }
            if kind.is_dir() {
                pending.push(path);
            } else if kind.is_symlink() {
                let target = std::fs::read_link(&path).unwrap();
                files.insert(path, target.into_os_string().into_encoded_bytes());
            } else {
                // The seed holds a file of mode 000, known by its length.
                let length = || std::fs::metadata(&path).unwrap().len().to_le_bytes().into();
                let bytes = std::fs::read(&path).unwrap_or_else(|_| length());
                files.insert(path, bytes);
            }
        }
    }
    files
}

/// Errors on the seed board: `check`, `get`, `ls` and `refs` of each of its
/// degraded entries, missing paths, bad queries and usage, and refused puts,
/// on one shared board, except those whose hints lead to a command that
/// changes the board, which each have their own. The shared board's runs
/// start with its index in their cache.
fn on_the_seed(starts: &mut Starts) {
    let board = starts.seed_board();
    let dir = board.workdir().to_path_buf();
    let xdg = Scenario::new();
    let cache = xdg.workdir().join("xdg/cache");
    let fixture = starts.share(board).xdg(xdg.workdir().join("xdg"));
    starts.kept.push(Box::new(xdg));
    degraded(starts, &fixture, &dir, &cache);
    refusals(starts, &fixture);
    refused_puts(starts, &fixture);
    writing(starts, &fixture);
}

/// Degraded entries whose hints lead to a command that writes: `mount
/// update` for the first two, and `rm` for the ids two paths hold.
const OWN_BOARD: [&str; 4] = ["/mount/commit", "/ref/unreadable", "/id/one", "/id/two"];

/// `check`, `get`, `ls` and `refs` of each degraded entry of the seed, read
/// in `dir`, read through the index in `cache`.
fn degraded(starts: &mut Starts, fixture: &RuntimePlace, dir: &Path, cache: &Path) {
    let run = |words: &[&str]| board_cached(dir, Some(cache), words);
    let report = json(&run(&["check", "--json", "--healthy", "--all"]));
    // A twin for each code: one entry's twin shows what any other's would.
    let mut twinned = BTreeSet::new();
    for entry in report["data"].as_array().unwrap() {
        let (Some(path), Some(code)) = (entry["logical"].as_str(), entry["code"].as_str()) else {
            continue;
        };
        // Following the hints for these runs `mount update`, so each start
        // has a board of its own. A reference into `/mount/commit` cannot be
        // read, and its hint leads there.
        let place = |starts: &mut Starts| {
            if OWN_BOARD.contains(&path) && !starts.twins {
                starts.seed()
            } else {
                fixture.clone()
            }
        };
        let own = place(starts);
        let line = format!("check {path}");
        starts.add(&own, code_named(code), &line);
        if twinned.insert(code) {
            starts.pair(&own, code_named(code), &line, "check /projects/p");
        }
        // `get`, `ls` and `refs` of a degraded entry may succeed.
        let commands = if starts.twins { 0 } else { 3 };
        for command in &["get", "ls", "refs"][..commands] {
            let output = run(&[command, path, "--json"]);
            let failures = BoardReader::default().read(&text(&output.stdout), "");
            if let (true, Some(failure)) = (output.code != 0, failures.first()) {
                let own = place(starts);
                starts.add(
                    &own,
                    code_named(failure.code()),
                    &format!("{command} {path}"),
                );
            }
        }
    }
}

/// Missing paths, bad queries and usage on the seed.
fn refusals(starts: &mut Starts, fixture: &RuntimePlace) {
    let unbounded = "query 'WITH RECURSIVE c(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM c) \
                     SELECT count(*) FROM c'";
    let zeroes = "query 'SELECT zeroblob(100000000)'";
    let lines: [(Code, &str); 22] = [
        (Code::PathNotFound, "get /nowhere"),
        (Code::PathNotFound, "get /nowhere.json"),
        (Code::PathNotFound, "get /taks/t1"),
        (Code::PathNotFound, "get /a/b/c/d"),
        (Code::PathNotFound, "ls /projects/p/x/y"),
        (Code::PathNotFound, "refs /taks/t1"),
        (Code::PathNotFound, "get /projects/p.json"),
        (Code::RecordNotARecord, "get /projects /projects/p"),
        (Code::RefDangling, "get /links/gone"),
        (Code::RepoUnreadable, "get /mount/m/gone"),
        (Code::ResolveCycle, "get /cycle/a"),
        (Code::ResolveTooManyHops, "get /hops/h0"),
        (Code::QueryInvalid, "query 'SELEC 1'"),
        (Code::QueryInvalid, "query 'SELECT * FROM entires'"),
        (Code::QueryInvalid, "query 'SELECT logcal'"),
        (Code::QueryTimeout, unbounded),
        (Code::OutputOverBudget, zeroes),
        (Code::CliUsage, "chek"),
        (Code::CliUsage, "get projects//p"),
        (Code::CliUsage, "ls --limit 0"),
        (Code::MountFollowMissing, "mount update /mount/unfollowed"),
        (Code::PathNotFound, "mount update /projects/zz"),
    ];
    for (code, line) in lines {
        starts.add(fixture, code, line);
    }
    let pairs: [(Code, &str, &str); 6] = [
        (Code::CliUsage, "ls --limit 0", "ls --limit 1"),
        (Code::PathNotFound, "get /nowhere", "get /projects/p"),
        (
            Code::RecordNotARecord,
            "get /projects /projects/p",
            "get /projects/p",
        ),
        (Code::QueryInvalid, "query 'SELEC 1'", "query 'SELECT 1'"),
        (Code::QueryTimeout, unbounded, "query 'SELECT 1'"),
        (Code::OutputOverBudget, zeroes, "query 'SELECT 1'"),
    ];
    for (code, line, admitted) in pairs {
        starts.pair(fixture, code, line, admitted);
    }
}

/// A type that declares the folder `put --new` writes in with no folder.
const QUESTION_SCHEMA: &str =
    r#"{"type": "object", "x-board-folder": "/projects/{project}/questions/"}"#;

/// Errors whose hints lead to a command that changes the seed, and twins
/// whose admitted lines change it, each on a seed of its own.
fn writing(starts: &mut Starts, fixture: &RuntimePlace) {
    let unknown = format!("--expect {}", "1".repeat(40));
    let project = r#"{"$type": "lr/project/v1"}"#;
    let untyped = fixture.clone().stdin(r#"{"name": "no type"}"#);
    starts.untwinned(&untyped, Code::PutInvalid, "put /projects/p", PUT_INVALID);
    let nul = fixture.clone().stdin("a\0b");
    starts.untwinned(&nul, Code::PutNul, "put /notes/n.md --file", PUT_NUL);
    let questions = {
        let board = starts.seed_board();
        board.write(
            ".board/types/lr/question/v1.schema.json",
            Item::File(QUESTION_SCHEMA),
        );
        starts.keep(board).stdin(r#"{"$type": "lr/question/v1"}"#)
    };
    let unused = "put --new --var project=board --var=team=a";
    starts.add(&questions, Code::PutFolderUnfilled, "put --new");
    starts.add(&questions, Code::PutVarUnused, unused);
    let filled = "put --new --var project=board";
    starts.pair(&questions, Code::PutVarUnused, unused, filled);
    let unfilled = "put --new --var team=board";
    starts.pair(&questions, Code::PutFolderUnfilled, unfilled, filled);
    let bulk = starts
        .seed()
        .stdin(r#"{"path": "/projects/b", "record": {"$type": "lr/project/v1"}}"#);
    let long = format!("put --batch --bulk {}", "x".repeat(81));
    starts.add(&bulk, Code::PutBulkReason, &long);
    starts.pair(
        &bulk,
        Code::PutBulkReason,
        &long,
        "put --batch --bulk migrate",
    );
    if !starts.twins {
        // Following these hints runs `mount update` or a put that succeeds.
        let writing: [(Code, &str); 8] = [
            (Code::MountCommitMissing, "get /mount/commit/x"),
            (Code::PutThroughMount, "put /mount/m/new"),
            (Code::PutStale, "put /projects/p --expect none"),
            (Code::PutStale, &format!("put /projects/q {unknown}")),
            (Code::RmDirectory, "rm /projects"),
            (Code::RmReferenced, "rm /projects/p"),
            (Code::PutNotAFolder, "put --new /projects"),
            (Code::PutNoFolder, "put --new"),
        ];
        for (code, line) in writing {
            let own = starts.seed().stdin(project);
            starts.add(&own, code, line);
        }
        return;
    }
    // The admitted lines write, so these twins have a board of their own.
    let own = starts.seed().stdin(project);
    let pairs: [(Code, &str, &str); 10] = [
        (Code::PathMalformed, "put /.git/x", "put /projects/x"),
        (Code::PutNoFolder, "put --new", "put --new /projects/"),
        (
            Code::PutNotAFolder,
            "put --new /projects",
            "put --new /projects/",
        ),
        (
            Code::PutNotAFile,
            "put /projects/p --file",
            "put /projects/p.md --file",
        ),
        (Code::PutSymlink, "put /symlinked", "put /projects/s"),
        (Code::RmDirectory, "rm /repos", "rm /repos/b"),
        (
            Code::RmReferenced,
            "rm /projects/p",
            "rm /projects/p --leave-dangling",
        ),
        (Code::PutThroughMount, "put /mount/m/new", "put /projects/t"),
        (
            Code::PutStale,
            &format!("put /q {unknown}"),
            "put /q --expect none",
        ),
        (
            Code::MountFollowMissing,
            "mount update /mount/unfollowed",
            "mount update /mount/m",
        ),
    ];
    for (code, line, admitted) in pairs {
        starts.pair(&own, code, line, admitted);
    }
    let schema = starts.seed().stdin(r#"{"type": "array"}"#);
    let (line, admitted) = ("type add lr/project/v1", "type add lr/project/v2");
    starts.pair(&schema, Code::SchemaDiffers, line, admitted);
}

/// Puts and type adds the seed board refuses, none of whose hints writes.
fn refused_puts(starts: &mut Starts, fixture: &RuntimePlace) {
    let task = |fields: &str| format!(r#"{{"$type": "lr/task/v1", "title": "t"{fields}}}"#);
    let project = r#"{"$type": "lr/project/v1"}"#;
    let new = "put /projects/new";
    let puts: [(Code, &str, &str); 16] = [
        (Code::PutNul, "put /notes/n.md --file", "a\0b"),
        (Code::PathCaseCollision, "put /projects/P", project),
        (Code::PutNotAFile, "put /projects/p --file", project),
        (Code::ResolveCycle, "put /cycle/a/new", project),
        (Code::RefDangling, "put /links/gone/new", project),
        (Code::PutInvalid, new, r#"{"name": "no type"}"#),
        (Code::JsonParse, new, ""),
        (Code::JsonParse, new, "{"),
        (Code::RecordUnknownType, new, r#"{"$type": "lr/note/v1"}"#),
        (Code::SchemaInvalid, new, r#"{"$type": "lr/broken/v1"}"#),
        (Code::PathMalformed, "put /.git/x", project),
        (Code::PutSymlink, "put /symlinked", project),
        (
            Code::RecordInvalid,
            "put /tasks/t",
            r#"{"$type": "lr/task/v1", "title": 5}"#,
        ),
        (
            Code::RefMalformed,
            "put /tasks/t",
            &task(r#", "project": "projects/p""#),
        ),
        (
            Code::PutInvalid,
            "put --batch",
            &format!("{}\n{{\n", task("")),
        ),
        (
            Code::UiUnknownKind,
            new,
            r#"{"$type": "ui/view/v1", "slots": [{"name": "s", "kind": "chart"}]}"#,
        ),
    ];
    for (code, line, stdin) in puts {
        let place = fixture.clone().stdin(stdin);
        starts.add(&place, code, line);
    }
    starts.add(fixture, Code::UiNotABinding, "ui open /projects/p");
    starts.untwinned(
        fixture,
        Code::UiNotABinding,
        "ui open /projects/p",
        NOT_A_BINDING,
    );
    let schema = fixture.clone().stdin(r#"{"type": "array"}"#);
    starts.add(&schema, Code::SchemaDiffers, "type add lr/project/v1");
    starts.add(&schema, Code::SchemaInvalid, "type add board/note/v1");
}

/// Directories Board cannot open a board in, a new one for each command,
/// since following `check`'s hint runs `init`.
fn unopened(starts: &mut Starts) {
    let misconfigured = (
        ".board/board.json",
        r#"{"$type": "board/config/v1", "x": 1}"#,
    );
    // `init` cannot write a file where a directory is.
    let blocked = (".board/board.json/x", "x");
    // Each line's directory file, if any.
    let lines = [
        (None, Code::ConfigNotFound, "check"),
        (Some(misconfigured), Code::ConfigInvalid, "check"),
        (Some(misconfigured), Code::ConfigInvalid, "init"),
        (Some(blocked), Code::ConfigNotFound, "check"),
        (Some(blocked), Code::PutFailed, "init"),
    ];
    for (file, code, line) in lines {
        if starts.twins && code != Code::PutFailed {
            continue;
        }
        let board = Scenario::new();
        if let Some((path, contents)) = file {
            identified(&board).write(path, Item::File(contents));
        }
        let place = starts.keep(board);
        starts.add(&place, code, line);
        if code == Code::PutFailed {
            starts.untwinned(&place, code, line, PUT_FAILED);
        }
    }
    let outside = tempfile::tempdir().unwrap();
    let place = RuntimeFailing::at(outside.path());
    for line in ["check", "init"] {
        starts.add(&place, Code::ConfigNotFound, line);
    }
    // `-C` names the directory, which is the reason.
    let board = enabling("");
    let line = |dir: &str| format!("-C {dir} check");
    let admitted = line(board.workdir().to_str().unwrap());
    let refused = line(outside.path().to_str().unwrap());
    starts.pair(&place, Code::ConfigNotFound, &refused, &admitted);
    starts.kept.push(Box::new(board));
    starts.kept.push(Box::new(outside));
}

/// An XDG fixture with plugins installed whose calls fail in each way:
/// each offers `due`, as chores does, and strict's needs a `before`.
fn calling() -> Scenario {
    let manifest = |name: &str| {
        let manifest = TASKS.replace(r#""tasks""#, &format!("{name:?}"));
        let object = r#""inputSchema": {"type": "object"}"#;
        let strict = r#""inputSchema": {"type": "object", "required": ["before"]}"#;
        manifest.replace(object, if name == "strict" { strict } else { object })
    };
    let huge = "#!/bin/sh\ncat > /dev/null\nhead -c 16777300 /dev/zero\n";
    let runs = [
        ("chores", answering(RESULT, 0)),
        ("journal", answering(RESULT, 0)),
        ("strict", answering(RESULT, 0)),
        ("bad", answering("not json", 0)),
        ("fails", answering("", 3)),
        ("huge", huge.to_owned()),
    ];
    let xdg = Scenario::new();
    let plugins = "xdg/data/board/plugins";
    for (name, run) in runs {
        xdg.write(
            &format!("{plugins}/{name}/plugin.json"),
            Item::File(&manifest(name)),
        )
        .write(&format!("{plugins}/{name}/run"), Item::Executable(&run));
    }
    xdg.write(&format!("{plugins}/broken/plugin.json"), Item::File("{}"))
        .write(
            &format!("{plugins}/missing/plugin.json"),
            Item::File(&manifest("missing")),
        );
    xdg
}

/// A board enabling `plugins`, which commits as whom it says.
fn enabling(plugins: &str) -> Scenario {
    let board = Scenario::new();
    let config = format!(r#"{{"$type": "board/config/v1", "plugins": [{plugins}]}}"#);
    identified(&board).write(".board/board.json", Item::File(&config));
    board
}

/// A board enabling chores, run with `xdg` as its XDG fixture.
fn chores(starts: &mut Starts, xdg: &Scenario) -> RuntimePlace {
    starts
        .share(enabling(r#""chores""#))
        .stdin("{}")
        .xdg(xdg.workdir().join("xdg"))
}

/// Plugin calls that fail.
fn calling_plugins(starts: &mut Starts) {
    let xdg = calling();
    let chores = chores(starts, &xdg);
    let lines: [(Code, &str); 4] = [
        (Code::PluginNotEnabled, "call journal.due"),
        (Code::PluginNotInstalled, "call nowhere.due"),
        (Code::PluginNoCapability, "call chores.dew"),
        (Code::PluginBadManifest, "call broken.due"),
    ];
    for (code, line) in lines {
        if code != Code::PluginNotEnabled {
            starts.add(&chores, code, line);
        }
        starts.pair(&chores, code, line, "call chores.due");
    }
    // The not_enabled hint runs `board plugin enable`, which changes the
    // board, so that start has a board of its own.
    let unenabled = starts
        .keep(enabling(r#""chores""#))
        .stdin("{}")
        .xdg(xdg.workdir().join("xdg"));
    starts.add(&unenabled, Code::PluginNotEnabled, "call journal.due");
    starts.add(
        &chores.clone().stdin("[]"),
        Code::PluginBadInput,
        "call chores.due",
    );
    let deep = chores.clone().env("BOARD_CALL_DEPTH", "8");
    starts.add(&deep, Code::PluginTooDeep, "call chores.due");
    starts.variable(
        &deep,
        Code::PluginTooDeep,
        "call chores.due",
        "BOARD_CALL_DEPTH",
    );
    let names = r#""chores", "journal", "strict", "bad", "fails", "huge", "missing""#;
    let all = starts
        .share(enabling(names))
        .stdin("{}")
        .xdg(xdg.workdir().join("xdg"));
    starts.kept.push(Box::new(xdg));
    // `--capability=due` is one word, so its twin can name a plugin.
    let lines: [(Code, &str, &str); 6] = [
        (
            Code::PluginAmbiguous,
            "call --capability due",
            "call --capability=due",
        ),
        (Code::PluginBadOutput, "call bad.due", "call bad.due"),
        (Code::PluginFailed, "call fails.due", "call fails.due"),
        (Code::PluginTooLarge, "call huge.due", "call huge.due"),
        (
            Code::PluginNotStarted,
            "call missing.due",
            "call missing.due",
        ),
        (Code::PluginBadInput, "", "call strict.due"),
    ];
    for (code, line, twin) in lines {
        if !line.is_empty() {
            starts.add(&all, code, line);
        }
        starts.pair(&all, code, twin, "call chores.due");
    }
}

/// A call to plans, which the binary has built in, on a board that enables
/// it and chores, with a copy of plans installed too.
fn installed_again(starts: &mut Starts) {
    let xdg = Scenario::new();
    let plugins = "xdg/data/board/plugins";
    let plans = TASKS.replace(r#""tasks""#, r#""plans""#);
    let chores = TASKS.replace(r#""tasks""#, r#""chores""#);
    xdg.write(&format!("{plugins}/plans/plugin.json"), Item::File(&plans))
        .write(
            &format!("{plugins}/chores/plugin.json"),
            Item::File(&chores),
        )
        .write(
            &format!("{plugins}/chores/run"),
            Item::Executable(&answering(RESULT, 0)),
        );
    let place = starts
        .share(enabling(r#""plans", "chores""#))
        .stdin("{}")
        .xdg(xdg.workdir().join("xdg"));
    starts.kept.push(Box::new(xdg));
    let line = "call plans.open";
    starts.add(&place, Code::PluginDuplicate, line);
    starts.pair(&place, Code::PluginDuplicate, line, "call chores.due");
}

/// An alias two enabled plugins share.
fn aliasing(starts: &mut Starts) {
    let xdg = Scenario::new();
    let plugins = "xdg/data/board/plugins";
    for name in ["chores", "todo"] {
        let manifest = TASKS
            .replace(r#""tasks""#, &format!("{name:?}"))
            .replace(r#""run":"#, r#""alias": "tk", "run":"#);
        xdg.write(
            &format!("{plugins}/{name}/plugin.json"),
            Item::File(&manifest),
        )
        .write(
            &format!("{plugins}/{name}/run"),
            Item::Executable(&answering(RESULT, 0)),
        );
    }
    let place = starts
        .share(enabling(r#""chores", "todo""#))
        .stdin("{}")
        .xdg(xdg.workdir().join("xdg"));
    starts.kept.push(Box::new(xdg));
    starts.add(&place, Code::PluginAliasConflict, "tk due");
    starts.untwinned(&place, Code::PluginAliasConflict, "tk due", ALIAS_CONFLICT);
}

/// A call to a plugin whose schema the board holds otherwise, and `plugin
/// list` on a board lacking an enabled plugin's schema.
fn enabling_plugins(starts: &mut Starts) {
    let (board, data) = shipping();
    let xdg = Scenario::new();
    let plugins = "xdg/data/board/plugins";
    let schema = "types/journal/note/v1.schema.json";
    let text = std::fs::read_to_string(data.workdir().join("plugins/journal").join(schema));
    xdg.write(
        &format!("{plugins}/journal/types/journal/note/v1.schema.json"),
        Item::File(&text.unwrap()),
    );
    let journal = TASKS
        .replace(r#""tasks""#, r#""journal""#)
        .replace(r#""run""#, r#""types": ["journal/note/v1"], "run""#);
    xdg.write(
        &format!("{plugins}/journal/plugin.json"),
        Item::File(&journal),
    );
    for name in ["journal", "chores"] {
        xdg.write(
            &format!("{plugins}/{name}/run"),
            Item::Executable(&answering(RESULT, 0)),
        );
    }
    let chores = TASKS.replace(r#""tasks""#, r#""chores""#);
    xdg.write(
        &format!("{plugins}/chores/plugin.json"),
        Item::File(&chores),
    );
    board
        .write(
            ".board/board.json",
            Item::File(r#"{"$type": "board/config/v1", "plugins": ["journal", "chores"]}"#),
        )
        .write(
            ".board/types/journal/note/v1.schema.json",
            Item::File(r#"{"type": "array"}"#),
        );
    let place = starts
        .keep(board)
        .stdin("{}")
        .xdg(xdg.workdir().join("xdg"));
    let line = "call journal.due";
    starts.add(&place, Code::PluginSchemaDiffers, line);
    starts.pair(&place, Code::PluginSchemaDiffers, line, "call chores.due");
    let place = starts
        .keep(lacking_a_schema().0)
        .xdg(xdg.workdir().join("xdg"));
    starts.kept.push(Box::new(xdg));
    starts.add(&place, Code::PluginSchemaMissing, "plugin list");
    let line = "plugin list";
    starts.untwinned(&place, Code::PluginSchemaMissing, line, SCHEMA_MISSING);
}

/// A board apart from the seed, so that no other command reads its 16 MiB
/// file; and a merge under way, since a held lock is waited on for 5
/// seconds.
fn apart(starts: &mut Starts) {
    let apart = board();
    identified(&apart)
        .write("large.json", Item::File(&" ".repeat(16 * 1024 * 1024 + 1)))
        .write(
            ".git/MERGE_HEAD",
            Item::File(&format!("{}\n", "1".repeat(40))),
        );
    let place = starts.share(apart).stdin(r#"{"$type": "lr/project/v1"}"#);
    starts.add(&place, Code::JsonTooLarge, "get /large --json");
    starts.add(&place, Code::PutLocked, "put /projects/l");
    starts.pair(&place, Code::JsonTooLarge, "get /large", "get /projects/p");
    starts.untwinned(&place, Code::PutLocked, "put /projects/p", PUT_LOCKED);
}

/// Puts through a mount of a board that the mounted repository refuses;
/// following their hints runs `mount update`.
fn through_mounts(starts: &mut Starts) {
    let files = [
        (".board/board.json", CONFIG),
        (
            ".board/types/lr/project/v1.schema.json",
            r#"{"type": "object"}"#,
        ),
        ("projects/p.json", r#"{"$type": "lr/project/v1"}"#),
    ];
    // A pin ahead of the mounted HEAD, or a record changed since the pin.
    for (code, reason) in [
        (Code::MountNotAncestor, NOT_ANCESTOR),
        (Code::MountStale, MOUNT_STALE),
    ] {
        let mounted = Scenario::new();
        let first = mounted.commit(&files[..2]);
        for (at, text) in files {
            mounted.write(at, Item::File(text));
        }
        let pinned = mounted.commit(&files);
        identified(mounted.track(pinned));
        let root = board();
        identified(&root).write(
            "vendor.json",
            Item::File(&mount_of(&mounted.path(), pinned)),
        );
        if code == Code::MountNotAncestor {
            mounted.write(".git/refs/heads/main", Item::File(&format!("{first}\n")));
        } else {
            let changed = r#"{"$type": "lr/project/v1", "x": 1}"#;
            mounted.write("projects/p.json", Item::File(changed));
        }
        starts.kept.push(Box::new(mounted));
        let place = starts.keep(root).stdin(r#"{"$type": "lr/project/v1"}"#);
        starts.add(&place, code, "put /vendor/projects/p");
        starts.untwinned(&place, code, "put /vendor/projects/p", reason);
    }
}

/// Reads at a commit of a board with one commit: a commit id the board's
/// repository does not hold, and a path no commit changed. Following
/// their hints runs `log`, which reads the board unchanged.
fn at_commits(starts: &mut Starts) {
    let files = [
        (".board/board.json", CONFIG),
        (
            ".board/types/lr/project/v1.schema.json",
            r#"{"type": "object"}"#,
        ),
        ("projects/p.json", r#"{"$type": "lr/project/v1"}"#),
    ];
    let board = Scenario::new();
    board.commit(&files);
    for (at, text) in files {
        board.write(at, Item::File(text));
    }
    let place = starts.share(board);
    let absent = format!("get --at {} /projects/p", "1".repeat(40));
    starts.add(&place, Code::CommitNotFound, &absent);
    starts.add(&place, Code::PathNotFound, "log /projects/nowhere");
    starts.pair(
        &place,
        Code::CommitNotFound,
        &absent,
        "get --at HEAD /projects/p",
    );
}

/// Clones of one remote that `sync` refuses: one following no remote
/// branch, one whose remote git cannot reach, one that committed a record
/// the remote also changed, one holding an edit of a file the remote
/// changed, and one whose remote was rewritten since its last fetch, one that is shallow, one in the middle of a git merge, one whose remote has no branch yet, and one whose remote refuses every push. `-C` names the clone,
/// which is the reason; the pushed clone's twin leaves the push for later.
fn syncing(starts: &mut Starts) {
    let files = [
        (".board/board.json", CONFIG),
        (
            ".board/types/lr/project/v1.schema.json",
            r#"{"type": "object"}"#,
        ),
        ("projects/p.json", r#"{"$type": "lr/project/v1"}"#),
    ];
    let changed = r#"{"$type": "lr/project/v1", "x": 1}"#;
    let remote = Scenario::new();
    remote.commit(&files);
    remote.accepting_pushes();
    let clone = || {
        let clone = Scenario::clone_of(&remote);
        identified(&clone);
        clone
    };
    let put = |clone: &Scenario, at: &str| {
        board_with(clone.workdir(), None, &["put", at], files[2].1.as_bytes())
    };
    let good = clone();
    let no_remote = enabling("");
    let unreachable = clone();
    unreachable.unreachable_origin();
    let edited = clone();
    remote.commit(&[files[0], files[1], ("projects/c.json", changed)]);
    edited.write("projects/p.json", Item::File(changed));
    let refusing = Scenario::new();
    refusing.commit(&files);
    refusing.write(
        ".git/hooks/pre-receive",
        Item::Executable("#!/bin/sh\nexit 1\n"),
    );
    let refused = Scenario::clone_of(&refusing);
    identified(&refused);
    assert_eq!(put(&refused, "/projects/r").code, 0);
    let line = |dir: &Path| format!("-C {} sync", dir.display());
    let admitted = line(good.workdir());
    let shallow = clone();
    shallow.write(
        ".git/shallow",
        Item::File(&format!("{}\n", shallow.head().unwrap().id)),
    );
    let merging = clone();
    merging.write(".git/MERGE_HEAD", Item::File("x\n"));
    let clones: [(Code, &Scenario); 5] = [
        (Code::SyncNoRemote, &no_remote),
        (Code::SyncFailed, &unreachable),
        (Code::SyncEdited, &edited),
        (Code::SyncShallow, &shallow),
        (Code::SyncMerging, &merging),
    ];
    for (code, clone) in clones {
        let place = RuntimeFailing::at(clone.workdir());
        starts.add(&place, code, "sync");
        starts.pair(&place, code, &line(clone.workdir()), &admitted);
    }
    let rewritten = Scenario::new();
    rewritten.commit(&files);
    rewritten.accepting_pushes();
    let rewound = Scenario::clone_of(&rewritten);
    identified(&rewound);
    rewritten.write(".git/refs/heads/main", Item::Deleted);
    rewritten.commit(&[files[0], files[1], ("projects/r.json", changed)]);
    let place = RuntimeFailing::at(rewound.workdir());
    starts.add(&place, Code::SyncRewound, "sync");
    starts.pair(&place, Code::SyncRewound, "sync", "sync --accept-rewrite");
    let (empty, first) = super::sync::empty_remote();
    let place = RuntimeFailing::at(first.workdir());
    starts.add(&place, Code::SyncNoBranch, "sync --no-push");
    starts.pair(&place, Code::SyncNoBranch, "sync --no-push", "sync");
    let place = RuntimeFailing::at(refused.workdir());
    starts.add(&place, Code::SyncGaveUp, "sync");
    starts.pair(&place, Code::SyncGaveUp, "sync", "sync --no-push");
    starts.shared.push(good.workdir().to_path_buf());
    let kept = [
        remote,
        good,
        no_remote,
        unreachable,
        edited,
        shallow,
        merging,
        rewritten,
        rewound,
        refusing,
        refused,
    ];
    starts
        .kept
        .extend(kept.map(|kept| Box::new(kept) as Box<dyn std::any::Any>));
    starts
        .kept
        .extend([empty, first].map(|kept| Box::new(kept) as Box<dyn std::any::Any>));
}

/// A repository two known boards mount, run from inside it.
fn known_boards(starts: &mut Starts) {
    let library = Scenario::new();
    let commit = library.commit(&[("a.md", "a")]);
    let (one, two) = (enabling(""), enabling(""));
    for board in [&one, &two] {
        board.write("lib.json", Item::File(&mount_of(&library.path(), commit)));
    }
    let xdg = Scenario::new();
    let boards = json!({"boards": [one.path(), two.path()]});
    xdg.write(
        "xdg/config/board/config.json",
        Item::File(&boards.to_string()),
    );
    let place = RuntimeFailing::at(library.workdir()).xdg(xdg.workdir().join("xdg"));
    starts.add(&place, Code::ConfigAmbiguous, "check");
    let line = |dir: &Path| format!("-C {} check", dir.display());
    let (refused, admitted) = (line(library.workdir()), line(one.workdir()));
    starts.pair(&place, Code::ConfigAmbiguous, &refused, &admitted);
    // Its hint runs `board init --personal`, which writes, so it runs in a
    // board of its own.
    let alone = enabling("");
    let place = RuntimeFailing::at(alone.workdir()).xdg(xdg.workdir().join("xdg"));
    starts.add(&place, Code::ConfigNotFound, "--personal check");
    starts.pair(&place, Code::ConfigNotFound, "--personal check", "check");
    // A repository where the known boards file names `one` as the personal board.
    let named = Scenario::new();
    let naming = json!({"boards": [one.path()], "personal": one.path()});
    named.write(
        "xdg/config/board/config.json",
        Item::File(&naming.to_string()),
    );
    let repository = Scenario::new();
    identified(&repository);
    let place = RuntimeFailing::at(repository.workdir()).xdg(named.workdir().join("xdg"));
    let line = "init --personal";
    starts.add(&place, Code::ConfigPersonalElsewhere, line);
    starts.pair(&place, Code::ConfigPersonalElsewhere, line, "init");
    starts
        .shared
        .extend([one.workdir().to_path_buf(), two.workdir().to_path_buf()]);
    starts.kept.extend(
        [library, one, two, xdg, alone, named, repository]
            .map(|kept| Box::new(kept) as Box<dyn std::any::Any>),
    );
}

/// Effects a plugin asks for: a decide the owner has not answered or
/// refused, answers to pending effects in the personal board, a decide
/// when no personal board is named or the known boards file cannot be read,
/// and a decide shown content it cannot show.
fn effects(starts: &mut Starts) {
    let board = board();
    identified(&board)
        .write("empty.sig", Item::File(""))
        .write("list.txt", Item::File("[]"))
        .write("open.txt", Item::File("{"))
        .write("latin1.txt", Item::Bytes(b"caf\xe9"));
    let effect = |board: &str, plugin: &str, op: &str, path: &str| {
        let effect = board_model::Effect::new(
            board.to_owned(),
            plugin.parse().unwrap(),
            op.to_owned(),
            path.to_owned(),
        );
        (effect.id(), serde_json::to_string(&effect).unwrap())
    };
    // An answer removes its pending effect, so each admitted answer has its
    // own.
    let personal = enabling("");
    let [exact, plugged, unsigned] = ["/x", "/v", "/u"].map(|path| {
        let (id, text) = effect("/b", "tasks", "put", path);
        personal.write(&format!("effects/pending/{id}.json"), Item::File(&text));
        id
    });
    // The owner refused the plugin's comment on /r in this board.
    let root = board.workdir().canonicalize().unwrap();
    let (refused, _) = effect(&root.display().to_string(), "tasks", "review.comment", "/r");
    let seen = json!({"$type": "board/seen/v1", "effect": format!("sha256:{refused}"), "answer": "refuse"});
    personal.write(
        &format!("effects/seen/{refused}.json"),
        Item::File(&seen.to_string()),
    );
    let xdg = Scenario::new();
    let known = json!({"boards": [personal.path()], "personal": personal.path()});
    xdg.write(
        "xdg/config/board/config.json",
        Item::File(&known.to_string()),
    );
    let answering = starts.keep(board).xdg(xdg.workdir().join("xdg"));
    let place = answering.clone().env("BOARD_PLUGIN", "tasks");
    let unnamed = place.clone().xdg_option(None);
    let broken = Scenario::new();
    broken.write("xdg/config/board/config.json", Item::File("{"));
    let unreadable = place.clone().xdg(broken.workdir().join("xdg"));
    // Each message names the pending effect's id, so neither starts a chain.
    for (code, line) in [
        (
            Code::SettingsAsked,
            "decide --capability review.comment --path /y",
        ),
        (
            Code::SettingsRefused,
            "decide --capability review.comment --path /r",
        ),
    ] {
        starts.variable(&place, code, line, "BOARD_PLUGIN");
    }
    // A debug build runs no signer, but these runs take the allowed signers
    // file from the passwd home, which is the developer's. So the only
    // approval here gives an empty signature file, and only a refusal is
    // admitted.
    let unknown = format!("answer {} refuse", "0".repeat(64));
    starts.add(&answering, Code::SettingsNotFound, &unknown);
    let admitted = format!("answer {exact} refuse");
    starts.pair(&answering, Code::SettingsNotFound, &unknown, &admitted);
    let approving = format!("answer {unsigned} approve --signature empty.sig");
    starts.add(&answering, Code::SettingsUnsigned, &approving);
    starts.untwinned(&answering, Code::SettingsUnsigned, &approving, UNSIGNED);
    let line = format!("answer {plugged} refuse");
    starts.add(&place, Code::SettingsFromPlugin, &line);
    starts.variable(&place, Code::SettingsFromPlugin, &line, "BOARD_PLUGIN");
    let line = "decide --capability review.comment --path /y";
    starts.add(&unnamed, Code::SettingsNoPersonal, line);
    starts.variable(&unnamed, Code::SettingsNoPersonal, line, "BOARD_PLUGIN");
    starts.add(&unreadable, Code::ConfigInvalid, line);
    starts.variable(&unreadable, Code::ConfigInvalid, line, "BOARD_PLUGIN");
    for (code, refused, admitted) in [
        (Code::CliUsage, "--text missing.txt", "--text list.txt"),
        (
            Code::RecordNotARecord,
            "--record list.txt",
            "--text list.txt",
        ),
        (Code::JsonParse, "--record open.txt", "--text open.txt"),
        (Code::JsonNotUtf8, "--text latin1.txt", "--text list.txt"),
    ] {
        let (refused, admitted) = (format!("{line} {refused}"), format!("{line} {admitted}"));
        starts.add(&answering, code, &refused);
        starts.pair(&answering, code, &refused, &admitted);
    }
    starts
        .kept
        .extend([personal, xdg, broken].map(|kept| Box::new(kept) as Box<dyn std::any::Any>));
}

/// `skills install` into a directory with a folder that is not Board's at a
/// skill's name, and into a file, each in a home of its own, since the
/// admitted twin writes there.
fn installing_skills(starts: &mut Starts) {
    let lines = [
        (
            Code::SkillsNotBoard,
            "skills/changes/notes.md",
            "skills",
            "--force",
        ),
        (Code::SkillsWriteFailed, "file", "file", ""),
    ];
    for (code, file, dir, admitted) in lines {
        let home = Scenario::new();
        home.write(file, Item::File("mine\n"));
        let place = starts.keep(home);
        let line = format!("skills install --dir {dir}");
        starts.add(&place, code, &line);
        let admitted = if admitted.is_empty() {
            "skills install --dir fresh".to_owned()
        } else {
            format!("{line} {admitted}")
        };
        starts.pair(&place, code, &line, &admitted);
    }
}

/// Every start, or every twin, whose code `ENV` provokes.
fn starts(twins: bool) -> Starts {
    let mut starts = Starts::new(twins);
    on_the_seed(&mut starts);
    unopened(&mut starts);
    calling_plugins(&mut starts);
    installed_again(&mut starts);
    aliasing(&mut starts);
    enabling_plugins(&mut starts);
    apart(&mut starts);
    through_mounts(&mut starts);
    at_commits(&mut starts);
    known_boards(&mut starts);
    uris(&mut starts);
    effects(&mut starts);
    syncing(&mut starts);
    installing_skills(&mut starts);
    adding_repositories(&mut starts);
    ids(&mut starts);
    board_ids(&mut starts);
    written_once(&mut starts);
    starts
}

/// A record under `/bypasses/`, which a put never overwrites or removes, on
/// a board of its own because the admitted twin removes a record.
fn written_once(starts: &mut Starts) {
    let board = starts.seed_board();
    let project = r#"{"$type": "lr/project/v1"}"#;
    board.write("bypasses/g.json", Item::File(project));
    board.write("projects/g.json", Item::File(project));
    let kept = starts.keep(board);
    starts.add(&kept, Code::PutWrittenOnce, "rm /bypasses/g");
    starts.pair(
        &kept,
        Code::PutWrittenOnce,
        "rm /bypasses/g",
        "rm /projects/g",
    );
}

/// An id a put refuses to change or give a second path, and a record with
/// none in a board whose ids are on, each on a board of its own because the
/// admitted twins and the hints write.
fn ids(starts: &mut Starts) {
    // The seed's own exhibits hold another id.
    const ONE: &str = "03h8xgjwbwbkphmq0aqfj1kzy6";
    const TWO: &str = "04h8xgjwbwbkphmq0aqfj1kzy6";
    let project = |id: &str| format!(r#"{{"$id": "{id}", "$type": "lr/project/v1"}}"#);
    let holding = |starts: &mut Starts, stdin: &str| {
        let board = starts.seed_board();
        board.write("projects/i.json", Item::File(&project(ONE)));
        starts.keep(board).stdin(stdin)
    };
    let changed = holding(starts, &project(TWO));
    starts.add(&changed, Code::IdChanged, "put /projects/i");
    starts.pair(
        &changed,
        Code::IdChanged,
        "put /projects/i",
        "put /projects/j",
    );
    let taken = holding(starts, &project(ONE));
    starts.add(&taken, Code::IdTaken, "put /projects/j");
    starts.pair(&taken, Code::IdTaken, "put /projects/j", "put /projects/i");
    let missing = {
        let board = starts.seed_board();
        let config = format!(
            r#"{{"$type": "board/config/v1", "min_board": {{"built": "{}", "ids": true}}}}"#,
            board_ops::IDS_SINCE
        );
        board.write(".board/board.json", Item::File(&config));
        board.write("projects/i.json", Item::File(&project(ONE)));
        starts.keep(board)
    };
    starts.add(&missing, Code::IdMissing, "check /projects/p");
    starts.pair(
        &missing,
        Code::IdMissing,
        "check /projects/p",
        "check /projects/i",
    );
}

/// `repo add` of a local path, of a name too long for a record's path, and
/// from a clone with no origin, each beside a twin one word apart that
/// writes the record.
fn adding_repositories(starts: &mut Starts) {
    let scenario = board();
    identified(&scenario);
    let place = starts.keep(scenario);
    let long = format!("repo add gitlab.com/group/{}", "a".repeat(251));
    for (code, refused, admitted) in [
        (
            Code::RepoLocalRemote,
            "repo add /srv/git/app.git",
            "repo add example-org/app",
        ),
        (
            Code::RepoTooLong,
            long.as_str(),
            "repo add gitlab.com/group/app",
        ),
    ] {
        starts.add(&place, code, refused);
        starts.pair(&place, code, refused, admitted);
    }
    // The board's own clone has no origin.
    starts.add(&place, Code::MountNoRemote, "repo add --from .");
    starts.untwinned(&place, Code::MountNoRemote, "repo add --from .", NO_ORIGIN);
}

/// Why `mount::no_remote` has no twin here.
const NO_ORIGIN: &str = "the clone's git config, which no word of the line names, lacks an origin; repo_add_from_a_clone_with_no_origin_is_refused_and_one_with_an_origin_writes_its_record in board-cli/src/tests/repo.rs pairs the code";

/// Why `uri::ambiguous` has no twin.
const URI_AMBIGUOUS: &str = "the known boards file, which no word of the line names, lists two clones of one remote; two_known_boards_with_one_remote_are_ambiguous_for_a_uri_and_one_is_admitted in board-ops/src/known/tests.rs pairs the code";

/// URIs read from an unrelated repository: one whose remote no known board
/// has, one two known boards have, a malformed one and one given to `rm`,
/// and `uri` in a board with no origin.
fn uris(starts: &mut Starts) {
    let originated = |url: &str| {
        let board = enabling("");
        board.write("projects/p.json", Item::File("{}"));
        let remote = format!("[remote \"origin\"]\n\turl = {url}\n");
        board.write(".git/config", Item::Appended(&remote));
        board
    };
    let team = originated("git@github.com:acme/team-board.git");
    let twin = originated("https://github.com/acme/team-board.git");
    let alone = enabling("");
    let elsewhere = Scenario::new();
    let config = |boards: &[&Scenario]| {
        let xdg = Scenario::new();
        let roots: Vec<String> = boards.iter().map(|board| board.path()).collect();
        let boards = json!({"boards": roots}).to_string();
        xdg.write("xdg/config/board/config.json", Item::File(&boards));
        xdg
    };
    let (one, two) = (config(&[&team]), config(&[&team, &twin]));
    let at = |dir: &Path, xdg: &Scenario| RuntimeFailing::at(dir).xdg(xdg.workdir().join("xdg"));
    let uri = "get board://acme/team-board/projects/p";
    let place = at(elsewhere.workdir(), &one);
    for (code, line) in [
        (Code::UriNotFound, "get board://acme/other-board/projects/p"),
        (Code::UriInvalid, "get board://acme"),
    ] {
        starts.add(&place, code, line);
        starts.pair(&place, code, line, uri);
    }
    let gone = "board://acme/team-board/projects/zz";
    let line = format!("rm {gone} --ignore-unmatch");
    starts.add(&place, Code::UriReadOnly, &line);
    let local = at(team.workdir(), &one);
    let refused = format!("rm {gone} --ignore-unmatch");
    let admitted = "rm /projects/zz --ignore-unmatch";
    starts.pair(&local, Code::UriReadOnly, &refused, admitted);
    let place = at(elsewhere.workdir(), &two);
    starts.add(&place, Code::UriAmbiguous, uri);
    starts.untwinned(&place, Code::UriAmbiguous, uri, URI_AMBIGUOUS);
    let place = at(alone.workdir(), &one);
    starts.add(&place, Code::UriNoRemote, "uri /projects/p");
    let line = |dir: &Path| format!("-C {} uri /projects/p", dir.display());
    let (refused, admitted) = (line(alone.workdir()), line(team.workdir()));
    starts.pair(&place, Code::UriNoRemote, &refused, &admitted);
    starts
        .shared
        .extend([team.workdir().to_path_buf(), twin.workdir().to_path_buf()]);
    starts.kept.extend(
        [team, twin, alone, elsewhere, one, two]
            .map(|kept| Box::new(kept) as Box<dyn std::any::Any>),
    );
}

/// A board's own id: a put of the configuration that drops it, and `uri
/// --by-id` in a board that holds none, each on a board of its own because
/// the hints write an id.
fn board_ids(starts: &mut Starts) {
    let config = |min_board: &str| {
        format!(r#"{{"$type": "board/config/v1", "plugins": [], "min_board": {min_board}}}"#)
    };
    let holding = || {
        let board = enabling("");
        let held = r#"{"version": "0.0.0", "board_id": "05h8xgjwbwbkphmq0aqfj1kzy6"}"#;
        board.write(".board/board.json", Item::File(&config(held)));
        board
    };
    let dropped = starts.keep(holding());
    let dropped = dropped.stdin(config(r#"{"version": "0.0.0"}"#));
    let line = "put /.board/board";
    starts.add(&dropped, Code::ConfigBoardIdChanged, line);
    starts.untwinned(&dropped, Code::ConfigBoardIdChanged, line, BOARD_ID_DROPPED);
    let (held, none) = (holding(), enabling(""));
    let line = |board: &Scenario| {
        let dir = board.workdir().display();
        format!("-C {dir} uri --by-id /projects/p")
    };
    let (refused, admitted) = (line(&none), line(&held));
    starts.kept.push(Box::new(held));
    let none = starts.keep(none);
    starts.add(&none, Code::UriNoBoardId, "uri --by-id /projects/p");
    starts.pair(&none, Code::UriNoBoardId, &refused, &admitted);
}

/// Why `config::board_id_changed` has no twin here.
const BOARD_ID_DROPPED: &str = "the configuration on stdin drops the held id, and no word of the line names the configuration; a_put_of_the_config_that_drops_a_held_board_id_is_refused_and_its_twin_that_keeps_it_is_written in board-ops/src/put/tests/board_id.rs pairs the code";

/// The golden reports of the chains.
const GOLDENS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/src/tests/recoveries");

/// The environment of every run.
const ENV: &[(&str, &str)] = &[("PATH", "/usr/bin:/bin")];

const ALLOW: &[Allow] = &[
    Allow::new(
        Rule::SameCode,
        "check",
        "check reports what is still degraded (STANDARDS.md 25): a hint sends a reader to check for the detail, and check repeats the code beside the hint that names the file to fix",
    ),
    Allow::new(
        Rule::NextStep,
        "plugin list",
        "plugin list reports each plugin's problem as its status, beside the message or the schema path that says what is wrong, and gives a listing's entries no hint",
    ),
];

/// Why each code without a twin has none.
const ALIAS_CONFLICT: &str = "an alias is no command of Board's own tree, so the refused line runs no command and a twin one word apart runs none either; an_alias_two_enabled_plugins_share_is_refused_and_one_alone_runs in board-cli/src/tests/aliases.rs pairs the code with the same line on a board enabling one of the two";
const NOT_A_BINDING: &str = "the admitted twin would start a server and a browser; a_page_for_a_record_that_is_not_a_binding_is_refused_and_one_for_a_binding_is_drawn in board-ops/src/ui/tests.rs pairs the code";
const PUT_FAILED: &str = "init fails because a directory stands where board.json goes, and no word of the line names that; init_refuses_a_directory_where_board_json_goes_and_admits_a_file in board-ops/src/init/tests.rs pairs the code";
const PUT_INVALID: &str = "the record on stdin has no $type, and no word of the line names the record; input_that_is_not_one_object_with_a_type_is_refused_and_its_twin_is_admitted in board-ops/src/put/tests.rs pairs the code";
const PUT_NUL: &str = "the text on stdin holds NUL, and no word of the line names the text; a_text_holding_nul_is_refused_naming_its_offset_and_the_same_text_without_it_is_admitted in board-ops/src/put/tests/file.rs pairs the code";
const PUT_LOCKED: &str = "a merge is under way in the repository, and no word of the line names that; a_commit_during_a_merge_or_rebase_is_refused_and_a_clean_one_is_admitted in board-tree/src/tests/commits.rs pairs the code";
const NOT_ANCESTOR: &str = "the mounted repository's HEAD does not descend from the pin, and no word of the line names that; a_mounted_head_that_does_not_descend_from_the_pin_is_refused_and_one_that_does_is_admitted in board-ops/src/put/tests/through.rs pairs the code";
const MOUNT_STALE: &str = "the record changed in the mounted repository since the pin, and no word of the line names that; a_record_changed_in_the_mounted_repository_since_the_pin_is_refused_and_an_unchanged_one_is_admitted in board-ops/src/put/tests/through.rs pairs the code";
const UNSIGNED: &str = "a good signature needs a key the developer's allowed signers file lists, and these runs must not reach their signer; the approving_with_ tests in board-cli/src/tests/known.rs pair the code with a test key";
const SCHEMA_MISSING: &str = "the board lacks an enabled plugin's schema, and no word of the line names the board's files; an_enabled_plugin_whose_schema_is_missing_is_degraded_and_one_holding_it_is_not in board-ops/src/plugins/tests.rs pairs the code";

/// Board's codes, as crumbkit's, and why each one that no command line in
/// a test provokes is not provoked.
fn declared() -> (Vec<crumbkit::Code<'static>>, Vec<Unprovoked<'static>>) {
    let unprovoked = NOT_REPRODUCED.iter();
    let unprovoked = unprovoked.map(|(code, reason)| Unprovoked::new(crumbkit_code(*code), reason));
    let codes = Code::ALL.into_iter().map(crumbkit_code).collect();
    (codes, unprovoked.collect())
}

/// Why the chains start from no line that gives `settings::asked` or
/// `settings::refused`, though a twin gives each.
const NAMES_AN_ID: &str = "its message names the pending effect's id, which hashes the board's temporary directory, so a golden chain cannot pin it; an_approved_effect_admits_the_same_decide_and_a_refused_one_is_refused_naming_it in board-ops/src/effects/tests.rs answers the effect the hint names and decides again";

/// Follows the hints from `starts`, which must provoke each declared code
/// that a test can, pins the chains in `GOLDENS`, and returns each `board
/// check` a hint says to run after a fix.
fn recover(starts: &[Failing<'_>]) -> BTreeSet<String> {
    let (binary, reader) = (binary(), BoardReader::default());
    let examples = Examples::new(&binary, "")
        .env(ENV)
        .allow(ALLOW)
        .failure_reader(&reader);
    let (codes, mut unprovoked) = declared();
    for code in [Code::SettingsAsked, Code::SettingsRefused] {
        unprovoked.push(Unprovoked::new(crumbkit_code(code), NAMES_AN_ID));
    }

    let recoveries = Recoveries::new(examples, &codes)
        .starts(starts)
        .unprovoked(&unprovoked);
    Suite::new(build)
        .goldens(GOLDENS)
        .recoveries(recoveries)
        .run(Check::Recoveries);
    reader.then_run.take()
}

#[test]
fn every_hint_leads_within_three_hops_to_success_or_advice_and_changes_no_shared_board() {
    let starts = starts(false);
    let before = snapshot(&starts.shared);
    let then_run = recover(&starts.failing);
    let after = snapshot(&starts.shared);
    let changed: Vec<_> = before
        .keys()
        .chain(after.keys())
        .filter(|path| before.get(*path) != after.get(*path))
        .collect();
    assert!(
        changed.is_empty(),
        "a chain changed a shared board: {changed:?}"
    );
    // The report indents a chain's step by two spaces for each hop, and
    // crumbkit lists, without running it, a fourth hop or a command line the
    // chain ran already. These assertions read only that layout, so they
    // still check the report if crumbkit rewords why it stopped.
    let report = std::fs::read_to_string(format!("{GOLDENS}/recoveries.txt")).unwrap();
    let mut repeated = 0;
    for chain in report.split("\n\n") {
        let mut lines = chain.lines();
        let mut ran: Vec<&str> = lines.next().into_iter().collect();
        for line in lines {
            let step = line.trim_start();
            let Some(command) = step.strip_prefix("run ") else {
                continue;
            };
            let hop = (line.len() - step.len()) / 2;
            assert!(hop <= 3, "a chain is longer than three hops: {line}");
            // A chain may come round only to a `check` that a hint says to
            // run after a step Board cannot take.
            if ran.contains(&command) {
                repeated += 1;
                assert!(
                    then_run.contains(command),
                    "a chain comes round to {command}, which no hint says to run after a fix"
                );
            }
            ran.push(command);
        }
    }
    assert!(
        repeated > 0,
        "no chain comes round to a check, so the rule above checks nothing"
    );
}

#[test]
fn every_refusal_has_a_twin_one_word_apart_that_succeeds() {
    let starts = starts(true);
    let (binary, reader) = (binary(), BoardReader::default());
    let examples = Examples::new(&binary, "")
        .env(ENV)
        .allow(&starts.untwinned)
        .failure_reader(&reader);
    let (codes, unprovoked) = declared();
    let twins = Twins::new(examples, &codes)
        .pairs(&starts.pairs)
        .unprovoked(&unprovoked);
    Suite::new(build).twins(twins).run(Check::Twins);
}
