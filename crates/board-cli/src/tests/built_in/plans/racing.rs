//! What `plans.answer`, `plans.ask`, `plans.withdraw` and `plans.sweep` do
//! when another writer lands between their reads and their put: the put is
//! refused, nothing of it is written, and the same command run again reads
//! what landed.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use board_model::{CapabilityName, PluginName, RecordType};
use board_ops::{
    Absent, BuiltIn, Elsewhere, GetReport, Host, Limit, MountError, MountUpdateReport, Plugin,
    PluginError, PutError, PutReport, QueryError, QueryReport, ReadError, RefsError, RefsReport,
    Settings, Shipped, SyncError, Synced,
};
use board_plugin::{CallReport, Manifest, Target};

use super::*;

mod changed;

thread_local! {
    /// What another writer does during a [`Racing`] plugin's call, once.
    static BETWEEN: RefCell<Option<Box<dyn FnOnce()>>> = const { RefCell::new(None) };
    /// Whether it lands before the call looks at the answer's own path,
    /// after it listed every answer, rather than before its put.
    static EARLY: Cell<bool> = const { Cell::new(false) };
    /// How many queries and `refs` calls a [`Between`] host has answered.
    static ASKED: Cell<(usize, usize)> = const { Cell::new((0, 0)) };
    /// A Markdown decision that a [`Between`] host gives for the first
    /// other `.md` path in /decisions/ a call reads, and that path once read.
    static TAKEN: RefCell<(Option<LogicalPath>, Option<String>)> = const { RefCell::new((None, None)) };
}

/// The built-in plugin it holds, called with a [`Between`] host.
struct Racing(&'static dyn Plugin);

impl Plugin for Racing {
    fn manifest(&self) -> Manifest {
        self.0.manifest()
    }

    fn schemas(&self) -> Vec<(RecordType, Value)> {
        self.0.schemas()
    }

    fn call(
        &self,
        host: &dyn Host,
        capability: &CapabilityName,
        input: Value,
    ) -> Result<Value, PluginError> {
        self.0.call(&Between(host), capability, input)
    }

    fn starlark(&self) -> Option<&'static Shipped> {
        self.0.starlark()
    }
}

/// The host it holds, which runs [`BETWEEN`] before a put, or before a read
/// of an answer's path when [`EARLY`] says so, and reads what [`TAKEN`]
/// holds in place of a new decision's Markdown path.
struct Between<'a>(&'a dyn Host);

impl Between<'_> {
    fn land() {
        if let Some(write) = BETWEEN.take() {
            write();
        }
    }

    /// `path`, or the Markdown decision [`TAKEN`] holds when `path` is the
    /// first other `.md` path in /decisions/ the call reads.
    fn taken(path: &LogicalPath) -> LogicalPath {
        TAKEN.with_borrow_mut(|(held, read)| {
            let candidate = path.as_str().starts_with("/decisions/") && is_markdown(path.as_str());
            match held {
                Some(held) if candidate && read.is_none() && held != path => {
                    *read = Some(path.as_str().to_owned());
                    held.clone()
                }
                _ => path.clone(),
            }
        })
    }
}

impl Host for Between<'_> {
    fn query(&self, sql: &str, limit: Limit) -> Result<QueryReport, QueryError> {
        let (queries, refs) = ASKED.get();
        ASKED.set((queries + 1, refs));
        self.0.query(sql, limit)
    }

    fn refs(
        &self,
        paths: &[LogicalPath],
        absent: Absent,
        fields: &[String],
    ) -> Result<Vec<Result<RefsReport, RefsError>>, RefsError> {
        let (queries, refs) = ASKED.get();
        ASKED.set((queries, refs + 1));
        self.0.refs(paths, absent, fields)
    }

    fn get_each(
        &self,
        paths: &[LogicalPath],
    ) -> Result<Vec<Result<GetReport, ReadError>>, ReadError> {
        if EARLY.get() && paths.iter().any(|path| path.as_str().contains("/answers/")) {
            Self::land();
        }
        let paths: Vec<LogicalPath> = (paths.iter()).map(Self::taken).collect();
        self.0.get_each(&paths)
    }

    fn put(&self, lines: &[Value]) -> Result<PutReport, PutError> {
        Self::land();
        self.0.put(lines)
    }

    fn put_traced(
        &self,
        lines: &[Value],
        name: &PluginName,
        code: &ObjectId,
    ) -> Result<PutReport, PutError> {
        Self::land();
        self.0.put_traced(lines, name, code)
    }

    fn blob_id(&self, bytes: &[u8]) -> ObjectId {
        self.0.blob_id(bytes)
    }

    fn call(
        &self,
        target: &Target,
        input: &Value,
    ) -> Result<CallReport, Box<board_model::Refusal>> {
        self.0.call(target, input)
    }

    fn board(
        &self,
        elsewhere: &Elsewhere,
    ) -> Result<Box<dyn Host + '_>, Box<board_model::Refusal>> {
        self.0.board(elsewhere)
    }

    fn sync(&self, push: bool, deadline: Duration) -> Result<Synced, SyncError> {
        self.0.sync(push, deadline)
    }

    fn mount_update(
        &self,
        path: &LogicalPath,
        deadline: Duration,
    ) -> Result<MountUpdateReport, MountError> {
        self.0.mount_update(path, deadline)
    }

    fn settings(&self) -> &Settings {
        self.0.settings()
    }
}

/// The document `board call <target>` prints with `flags` when `between`
/// runs after the call's reads and before its put.
fn raced(
    board: &Fixture,
    target: &str,
    flags: &[&str],
    between: Option<Box<dyn FnOnce()>>,
) -> Value {
    let plugins: Vec<&'static dyn Plugin> = (board_plugins::BUILT_IN.0.iter())
        .map(|built| {
            if built.manifest().name.as_str() == "plans" {
                let racing: &'static Racing = Box::leak(Box::new(Racing(*built)));
                racing as &dyn Plugin
            } else {
                *built
            }
        })
        .collect();
    let context = Context {
        start: board.board.workdir().to_path_buf(),
        home: None,
        cache: Some(board.cache.path().to_path_buf()),
        plugins: None,
        boards: None,
        environment: board.environment(&[]),
        terminal: false,
        shows_person: false,
        built_in: BuiltIn(Vec::leak(plugins)),
    };
    let arguments = ([BINARY_NAME, "--json", "call", target].into_iter())
        .chain(flags.iter().copied())
        .map(OsString::from);
    BETWEEN.set(between);
    let output = crate::tests::run(arguments, &context, &mut &b""[..], &mut Ran::default());
    assert!(BETWEEN.take().is_none(), "{target} put nothing");
    json(&output)
}

/// The output of `board call <target>` with `flags`, and how many queries
/// and `refs` calls the plans plugin made through its host.
pub(super) fn counted(board: &Fixture, target: &str, flags: &[&str]) -> (Value, usize, usize) {
    ASKED.set((0, 0));
    let printed = raced(board, target, flags, None);
    let (queries, refs) = ASKED.get();
    (printed["data"]["output"].clone(), queries, refs)
}

/// Asserts that `refusal` refuses a put as stale and says to run the
/// command again.
fn assert_run_again(refusal: &Value) {
    assert_eq!(refusal["code"], "plans::board::refused", "{refusal}");
    let code = &refusal["fields"]["code"];
    let stale = json!("board::put::stale");
    let lines = refusal["fields"]["refusals"].as_array();
    assert!(
        *code == stale || lines.is_some_and(|lines| lines.iter().all(|line| line["code"] == stale)),
        "{refusal}"
    );
    let hint = refusal["recovery"]["text"].as_str().unwrap();
    assert!(hint.contains("run the same command again"), "{refusal}");
}

/// The record stored at the logical path `path`, or none.
pub(super) fn stored(board: &Fixture, path: &str) -> Option<Value> {
    let file = board.board.workdir().join(format!("{}.json", &path[1..]));
    let text = std::fs::read_to_string(file).ok()?;
    Some(serde_json::from_str(&text).unwrap())
}

/// Both folders that hold questions: the board's own and a project's.
const FOLDERS: [&str; 2] = ["", "/projects/a"];

/// A question with two options, whose blocked work is done, and `fields`.
pub(super) fn ended(fields: &Value) -> Value {
    let mut base = json!({
        "options": [{"id": "a", "text": "Go."}, {"id": "b", "text": "Stay."}],
        "blocks": "/changes/done",
    });
    for (field, value) in fields.as_object().unwrap() {
        base[field] = value.clone();
    }
    let text = question("open", "2026-10-01T09:00:00Z", &base);
    let mut body: Value = serde_json::from_str(&text).unwrap();
    body["$type"] = json!("plans/question/v2");
    body
}

/// `body` as Board writes it, so that a put of the same record leaves its
/// blob as it was.
fn written(body: &Value) -> String {
    board_model::canonical_json(body).as_str().to_owned()
}

/// A board that commits, with each of `records` at its logical path and a
/// change that is done.
pub(super) fn holding(records: &[(&str, Value)]) -> Rc<Fixture> {
    let board = Fixture::enabling(&["plans", "changes"]);
    board
        .write("projects/a.md", "# A\n")
        .write("projects/b.md", "# B\n")
        .write(
            "changes/done.json",
            &json!({"$type": "changes/change/v1", "title": "c", "mount": "/", "phase": "done"})
                .to_string(),
        );
    for (path, body) in records {
        board.write(&format!("{}.json", &path[1..]), &written(body));
    }
    board.committing();
    Rc::new(board)
}

/// Another writer's `plans.answer`, choosing `option` for `path`.
fn answering(board: &Rc<Fixture>, path: &str, option: &str) -> Box<dyn FnOnce()> {
    let (board, path, option) = (Rc::clone(board), path.to_owned(), option.to_owned());
    Box::new(move || {
        board.call("plans.answer", &["--path", &path, "--option", &option]);
    })
}

/// Another writer's put of `body` at `path`.
fn putting(board: &Rc<Fixture>, path: &str, body: Value) -> Box<dyn FnOnce()> {
    let (board, path) = (Rc::clone(board), path.to_owned());
    Box::new(move || {
        let put = board.run_with(&["put", &path], &body.to_string());
        assert_eq!(put.code, 0, "{}", text(&put.stderr));
    })
}

#[test]
fn a_question_changed_after_the_read_refuses_its_answer_and_its_unchanged_twin_is_answered() {
    for folder in FOLDERS {
        for changed in [true, false] {
            let (q, a) = (
                format!("{folder}/questions/q"),
                format!("{folder}/answers/q"),
            );
            let board = holding(&[(&q, ended(&json!({})))]);
            let edited = ended(&json!({"note": "Changed."}));
            let between = changed.then(|| putting(&board, &q, edited.clone()));
            let output = raced(
                &board,
                "plans.answer",
                &["--path", &q, "--option", "a"],
                between,
            );
            if changed {
                assert_run_again(&output);
                assert_eq!(
                    stored(&board, &a),
                    None,
                    "both lines are written or neither"
                );
                assert_eq!(stored(&board, &q), Some(edited));
                let again = board.call("plans.answer", &["--path", &q, "--option", "a"]);
                assert_eq!(again["answer"], a);
            } else {
                assert_eq!(output["data"]["output"]["answer"], a, "{output}");
            }
            assert_eq!(stored(&board, &a).unwrap()["choice"], "a");
        }
    }
}

/// A first answer expects that none is there, a replacement the blob it
/// replaces, and an added author the blob it adds to.
#[test]
fn an_answer_changed_after_the_read_is_kept_and_its_unchanged_twin_is_written_over() {
    let (q, a) = ("/projects/a/questions/q", "/projects/a/answers/q");
    let held = |words: &str, choice: &str| {
        json!({"$type": "plans/answer/v2", "question": q, "choice": choice, "words": words,
            "answered": "2026-10-02T09:00:00Z"})
    };
    let cases = [
        (None, held("Stay.", "b"), &["--option", "a"][..]),
        (
            Some(held("Go.", "a")),
            held("Go, today.", "a"),
            &["--option", "b"],
        ),
        (
            Some(held("Go.", "a")),
            held("Go, today.", "a"),
            &["--option", "a", "--person", "ana"],
        ),
    ];
    for (before, landed, flags) in cases {
        for changed in [true, false] {
            let mut records = vec![(q, ended(&json!({})))];
            records.extend(before.clone().map(|before| (a, before)));
            let board = holding(&records);
            let between = changed.then(|| putting(&board, a, landed.clone()));
            let flags = [&["--path", q][..], flags].concat();
            let output = raced(&board, "plans.answer", &flags, between);
            if changed {
                assert_run_again(&output);
                assert_eq!(stored(&board, a), Some(landed.clone()), "{flags:?}");
            } else {
                assert_eq!(output["data"]["output"]["answer"], a, "{output}");
                assert_ne!(stored(&board, a), before, "{flags:?}");
            }
        }
    }
}

/// The flags that ask again what [`ended`] asks, as another session and
/// about one more record.
const REPEAT: [&str; 8] = [
    "--question",
    "Which way?",
    "--refs",
    "/projects/a",
    "--refs",
    "/projects/b",
    "--session",
    "local_bb",
];

/// The calls that write a question without answering it, with their flags.
fn writers(q: &str) -> [(&'static str, Vec<String>); 3] {
    let owned = |flags: &[&str]| flags.iter().map(|flag| (*flag).to_owned()).collect();
    [
        (
            "plans.withdraw",
            owned(&["--path", q, "--reason", "Not needed."]),
        ),
        ("plans.sweep", owned(&["--apply", "true"])),
        ("plans.ask", owned(&REPEAT)),
    ]
}

/// The owner's answer to a question in `folder` lands after the call read the
/// question as open, at the moment `early` gives [`EARLY`]. The call writes
/// nothing, and run again it finds the answer. `ask` returns it to an asker
/// about project `a`, which it is about. One about `a` and `b` files a
/// question about both. Each folder and moment has a test of its own, so
/// that each stays well inside the minute the mutants profile gives a test.
fn assert_refused_then_found(folder: &str, early: bool) {
    EARLY.set(early);
    let (q, a) = (
        format!("{folder}/questions/q"),
        format!("{folder}/answers/q"),
    );
    let about_a = [&REPEAT[..4], &REPEAT[6..]].concat();
    let about_a = about_a.into_iter().map(str::to_owned).collect();
    for (target, flags) in (writers(&q).into_iter()).chain([("plans.ask", about_a)]) {
        let flags: Vec<&str> = flags.iter().map(String::as_str).collect();
        let asked = ended(&json!({"refs": ["/projects/a.md"]}));
        let board = holding(&[(&q, asked.clone())]);
        let before = board.head();
        let output = raced(&board, target, &flags, Some(answering(&board, &q, "b")));
        assert_run_again(&output);
        assert_eq!(stored(&board, &q), Some(asked.clone()), "{target}");
        assert_eq!(stored(&board, &a).unwrap()["choice"], "b");
        let parents = board.board.head().unwrap().parents;
        assert_eq!(parents, [before], "{target}: only the answer was committed");

        match target {
            "plans.withdraw" => {
                let refused = board.refusal(target, &flags);
                assert_eq!(refused["code"], "plans::withdraw::already_answered");
            }
            "plans.sweep" => assert_eq!(board.call(target, &flags)["total"], 0),
            _ if flags.contains(&"/projects/b") => {
                let filed = board.call(target, &flags);
                assert_eq!(filed["outcome"], "filed", "{filed}");
                let record = stored(&board, filed["path"].as_str().unwrap()).unwrap();
                assert_eq!(record["refs"], json!(["/projects/a.md", "/projects/b.md"]));
            }
            _ => {
                let found = board.call(target, &flags);
                assert_eq!(found["outcome"], "answered", "{found}");
                assert_eq!(found["answer"]["path"], a);
                assert_eq!(found["answer"]["choice"], "b");
            }
        }
        assert_eq!(stored(&board, &q), Some(asked), "{target} run again");
    }
}

#[test]
fn an_answer_to_a_board_question_before_the_put_refuses_the_call_and_is_found_again() {
    let [folder, _] = FOLDERS;
    assert_refused_then_found(folder, false);
}

#[test]
fn an_answer_to_a_board_question_before_its_path_is_read_refuses_the_call_and_is_found_again() {
    let [folder, _] = FOLDERS;
    assert_refused_then_found(folder, true);
}

#[test]
fn an_answer_to_a_project_question_before_the_put_refuses_the_call_and_is_found_again() {
    let [_, folder] = FOLDERS;
    assert_refused_then_found(folder, false);
}

#[test]
fn an_answer_to_a_project_question_before_its_path_is_read_refuses_the_call_and_is_found_again() {
    let [_, folder] = FOLDERS;
    assert_refused_then_found(folder, true);
}

/// One put holds every question of a sweep, so one answer that lands
/// refuses them all, and the next sweep withdraws the others.
#[test]
fn a_sweep_refused_for_one_answered_question_withdraws_the_others_when_it_runs_again() {
    let questions = ["/questions/a", "/projects/a/questions/b", "/questions/c"];
    let held = questions.map(|path| (path, ended(&json!({"question": format!("{path}?")}))));
    let board = holding(&held);
    let between = answering(&board, questions[1], "a");
    let sweep = ["--apply", "true"];
    assert_run_again(&raced(&board, "plans.sweep", &sweep, Some(between)));
    for path in questions {
        assert_eq!(stored(&board, path).unwrap()["status"], "open", "{path}");
    }
    let again = board.call("plans.sweep", &sweep);
    assert_eq!(
        (&again["total"], &again["remaining"]),
        (&json!(2), &json!(0))
    );
    let status = questions.map(|path| stored(&board, path).unwrap()["status"].clone());
    assert_eq!(status, ["withdrawn", "open", "withdrawn"]);
    assert_eq!(board.call("plans.sweep", &sweep)["total"], 0);
}

/// A record that answers another question, or a file that is no record, at
/// the path of a question's answer is no answer to it.
#[test]
fn a_question_whose_answers_path_holds_something_else_is_still_withdrawn_swept_and_merged() {
    let other = answer("/questions/other", &json!({}));
    for held in [other.as_str(), "{", r#"{"$type": "lr/none/v1"}"#] {
        for (target, flags) in writers("/questions/q") {
            let flags: Vec<&str> = flags.iter().map(String::as_str).collect();
            let asked = ended(&json!({"refs": ["/projects/a.md"]}));
            let mut unlike = asked.clone();
            unlike["question"] = json!("Another?");
            unlike["blocks"] = Value::Null;
            unlike.as_object_mut().unwrap().remove("blocks");
            let board = holding(&[
                ("/questions/q", asked.clone()),
                ("/questions/other", unlike),
            ]);
            board.write("answers/q.json", held);
            board.committing();
            board.call(target, &flags);
            assert_ne!(
                stored(&board, "/questions/q"),
                Some(asked),
                "{target} {held}"
            );
            assert_eq!(board.read("answers/q.json"), held, "{target}");
        }
    }
}

/// A question of a mounted board is withdrawn there, unless an answer is
/// beside it, in the commit the mount names or after it.
#[test]
fn a_mounted_question_is_withdrawn_and_one_answered_after_the_read_is_not() {
    for answered in [
        None,
        Some("through the mount"),
        Some("in the mounted board"),
    ] {
        let asked = serde_json::from_str(&open(&json!({}))).unwrap();
        let files = [("questions/q.json", written(&asked))];
        let (library, commit) = repository(&["plans"], &files);
        for (path, bytes) in library.head().unwrap().files {
            library.write(&path, Item::File(std::str::from_utf8(&bytes).unwrap()));
        }
        library.track(commit).identified();
        let board = Rc::new(board());
        mount(&board, "lib.json", &library, commit);
        let library = Rc::new(library);
        let there = (Rc::clone(&board), Rc::clone(&library));
        let between = answered.map(|how| -> Box<dyn FnOnce()> {
            Box::new(move || {
                let (board, library) = there;
                let flags = ["--option", "none", "--words", "Neither."];
                if how == "through the mount" {
                    board.call(
                        "plans.answer",
                        &[&["--path", "/lib/questions/q"], &flags[..]].concat(),
                    );
                } else {
                    let call = ["call", "plans.answer", "--path", "/questions/q"];
                    let call = [&call[..], &flags].concat();
                    let (output, _) = built_in(library.workdir(), None, &call);
                    assert_eq!(output.code, 0, "{}", text(&output.stderr));
                }
            })
        });
        let flags = ["--path", "/lib/questions/q", "--reason", "Not needed."];
        let output = raced(&board, "plans.withdraw", &flags, between);
        let question = library.head().unwrap().files["questions/q.json"].clone();
        let question: Value = serde_json::from_slice(&question).unwrap();
        if answered.is_some() {
            assert_run_again(&output);
            let line = &output["fields"]["refusals"][0]["fields"];
            assert_eq!(line["path"], "/lib/answers/q", "{output}");
            assert_eq!(question["status"], "open");
        } else {
            assert_eq!(
                output["data"]["output"]["question"], "/lib/questions/q",
                "{output}"
            );
            assert_eq!(question["status"], "withdrawn");
        }
    }
}

/// The id of a new decision is free only when neither its JSON nor its
/// Markdown spelling holds a file. The plugin's clock cannot be pinned, so
/// the host answers the first Markdown path the call reads with a decision
/// that is there, as if an earlier call with the same seed had written it.
#[test]
fn a_decision_whose_first_id_holds_a_markdown_decision_takes_the_next_id() {
    let board = Fixture::enabling(&["plans"]);
    board.write("projects/a.md", "# A\n");
    let flags = [
        "--decision",
        "Ship it.",
        "--why",
        "It is ready.",
        "--person",
        "pat",
        "--refs",
        "/projects/a",
    ];
    let earlier = board.call("plans.decide", &flags)["path"].clone();
    let earlier = earlier.as_str().unwrap();
    TAKEN.set((Some(earlier.parse().unwrap()), None));
    let printed = raced(&board, "plans.decide", &flags, Some(Box::new(|| {})));
    let (_, read) = TAKEN.take();
    let first = read.expect("the call read whether the Markdown path of its first id is taken");
    let path = printed["data"]["output"]["path"].as_str().unwrap();
    assert!(is_markdown(path), "{printed}");
    assert_ne!(path, first, "{printed}");
    assert_eq!(board.checked("/decisions/").len(), 2);
}
