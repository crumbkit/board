//! Known boards: run from a repository that a known board mounts, Board runs
//! as that board, with the directory's logical path as the prefix, as git
//! runs from a subdirectory (docs/architecture.md, Boards and entries).

use board_model::Effect;
use board_scenario::signer::Signer;

use super::*;

/// A repository with a commit and a `docs` directory, to mount.
fn library() -> Scenario {
    let library = Scenario::new();
    library.commit(&[("x.json", "1")]);
    library.write("docs/a.md", Item::File("a"));
    library
}

/// A board that mounts `library` at `/repos/lib`.
fn mounting(library: &Scenario) -> Scenario {
    let scenario = board();
    let commit = library.commit(&[("x.json", "1")]);
    let mount = mount_of(&library.path(), commit);
    scenario.write("repos/lib.json", Item::File(&mount));
    scenario
}

/// An XDG config directory whose known boards file holds `text`, or no
/// file when `text` is `None`.
fn config(text: Option<&str>) -> Scenario {
    let xdg = Scenario::new();
    if let Some(text) = text {
        xdg.write("board/config.json", Item::File(text));
    }
    xdg
}

/// The known boards file listing `boards`.
fn listing(boards: &[&Scenario]) -> Scenario {
    let roots: Vec<String> = boards.iter().map(|board| board.path()).collect();
    config(Some(&json!({"boards": roots}).to_string()))
}

/// The known boards file naming `personal` as the personal board.
fn naming(personal: &Scenario) -> Scenario {
    config(Some(&json!({"personal": personal.path()}).to_string()))
}

/// Runs `board` in `directory` with `xdg`'s known boards file and `cache`,
/// and the logical path it started in, which the timing record holds.
fn known(
    directory: &Path,
    xdg: &Scenario,
    cache: Option<&Path>,
    arguments: &[&str],
) -> (Output, Value) {
    fed(directory, xdg, cache, arguments, b"")
}

/// `known`, with `stdin` as standard input.
fn fed(
    directory: &Path,
    xdg: &Scenario,
    cache: Option<&Path>,
    arguments: &[&str],
    stdin: &[u8],
) -> (Output, Value) {
    inside(None, directory, xdg, cache, arguments, stdin)
}

/// `fed`, inside the plugin `plugin` names when it is set.
fn inside(
    plugin: Option<OsString>,
    directory: &Path,
    xdg: &Scenario,
    cache: Option<&Path>,
    arguments: &[&str],
    stdin: &[u8],
) -> (Output, Value) {
    let context = Context {
        start: directory.to_path_buf(),
        home: None,
        cache: cache.map(Path::to_path_buf),
        plugins: None,
        boards: Some(xdg.workdir().join("board/config.json")),
        signer: None,
        allowed_signers: None,
        attention_allowed_signers: None,
        signed_rounds: None,
        environment: board_plugin::Environment {
            plugin,
            ..board_plugin::Environment::default()
        },
        complete: None,
        terminal: false,
        browser: None,
        binary: None,
        cursor: None,
        built_in: board_ops::BuiltIn::default(),
    };
    let arguments = std::iter::once(BINARY_NAME)
        .chain(arguments.iter().copied())
        .map(OsString::from);
    let mut ran = Ran::default();
    let output = run(arguments, &context, &mut &stdin[..], &mut ran);
    let started = std::time::Instant::now();
    let record = crate::timing::record(
        started,
        &ran,
        &output,
        0,
        crate::timing::Machine::default(),
        false,
    )
    .unwrap();
    (output, record["prefix"].clone())
}

/// A board whose puts do not commit, so a test needs no git identity.
fn uncommitted() -> Scenario {
    let board = board();
    let config = r#"{"$type": "board/config/v1", "commit_on_put": false}"#;
    board.write(".board/board.json", Item::File(config));
    board
}

fn code(output: &Output) -> String {
    let stderr = text(&output.stderr);
    let code = stderr
        .lines()
        .find_map(|line| line.strip_prefix("  code:  "));
    code.unwrap_or_default().to_owned()
}

#[test]
fn a_mounted_repository_runs_as_its_board_and_an_unmounted_one_finds_no_board() {
    let library = library();
    let board = mounting(&library);
    let xdg = listing(&[&board]);
    let (found, prefix) = known(library.workdir(), &xdg, None, &["get", "/projects/p"]);
    assert_eq!(text(&found.stderr), "");
    assert_eq!(text(&found.stdout), r#"{"$type": "lr/project/v1"}"#);
    assert_eq!(prefix, "/repos/lib");
    let unmounted = Scenario::new();
    let (lost, prefix) = known(unmounted.workdir(), &xdg, None, &["get", "/projects/p"]);
    assert_eq!(lost.code, 1);
    assert_eq!(code(&lost), "board::config::not_found");
    assert_eq!(prefix, Value::Null);
    let empty = config(None);
    let (lost, _) = known(unmounted.workdir(), &empty, None, &["get", "/projects/p"]);
    assert_eq!(code(&lost), "board::config::not_found");
    let file = empty.workdir().join("board/config.json");
    assert!(
        hint_of(&lost).ends_with(&format!(
            "; to run from a repository a board mounts, list that board in `{}` as \
             {{\"boards\": [\"<board directory>\"]}}",
            file.display()
        )),
        "{}",
        hint_of(&lost)
    );
}

#[test]
fn a_subdirectory_of_a_mounted_repository_is_the_prefix_beneath_the_mount() {
    let library = library();
    let board = mounting(&library);
    let xdg = listing(&[&board]);
    let (found, prefix) = known(&library.workdir().join("docs"), &xdg, None, &["check"]);
    assert_eq!(found.code, 0, "{}", text(&found.stderr));
    assert_eq!(prefix, "/repos/lib/docs");
}

#[test]
fn a_directory_given_with_c_inside_a_mounted_repository_sets_the_prefix_and_an_unmounted_one_finds_no_board()
 {
    let library = library();
    let board = mounting(&library);
    let xdg = listing(&[&board]);
    let elsewhere = Scenario::new();
    let docs = library.workdir().join("docs");
    let arguments = ["-C", docs.to_str().unwrap(), "check"];
    let (found, prefix) = known(elsewhere.workdir(), &xdg, None, &arguments);
    assert_eq!(found.code, 0, "{}", text(&found.stderr));
    assert_eq!(prefix, "/repos/lib/docs");
    let unmounted = Scenario::new();
    let path = unmounted.path();
    let arguments = ["-C", path.as_str(), "check"];
    let (lost, _) = known(elsewhere.workdir(), &xdg, None, &arguments);
    assert_eq!(code(&lost), "board::config::not_found");
}

#[test]
fn personal_puts_to_the_personal_board_from_inside_another_board_an_unmounted_repository_or_no_repository()
 {
    let personal = board();
    let uncommitted = r#"{"$type": "board/config/v1", "commit_on_put": false}"#;
    personal.write(".board/board.json", Item::File(uncommitted));
    let xdg = naming(&personal);
    let (other, unmounted) = (board(), Scenario::new());
    let outside = tempfile::tempdir().unwrap();
    let record = br#"{"$type": "lr/project/v1"}"#;
    let starts = [other.workdir(), unmounted.workdir(), outside.path()];
    for (name, start) in ["a", "b", "c"].into_iter().zip(starts) {
        let arguments = ["--personal", "put", &format!("projects/{name}")];
        let (put, prefix) = fed(start, &xdg, None, &arguments, record);
        assert_eq!(put.code, 0, "{}", text(&put.stderr));
        assert_eq!(prefix, "/");
        let written = personal.workdir().join(format!("projects/{name}.json"));
        assert!(written.is_file(), "{}", written.display());
    }
    assert!(!other.workdir().join("projects/a.json").exists());
    let arguments = ["--personal", "-C", "projects", "ls", "."];
    let (listed, prefix) = known(other.workdir(), &xdg, None, &arguments);
    assert_eq!(listed.code, 0, "{}", text(&listed.stderr));
    assert_eq!(prefix, "/projects");
}

#[test]
fn a_plugins_decide_is_refused_when_the_known_boards_file_cannot_be_read_and_the_owners_is_admitted()
 {
    let board = uncommitted();
    let broken = config(Some("{"));
    let decide = |plugin: Option<&str>| {
        let (output, _) = inside(
            plugin.map(OsString::from),
            board.workdir(),
            &broken,
            None,
            &[
                "decide",
                "--capability",
                "review.comment",
                "--path",
                "/notes/n",
            ],
            b"",
        );
        output
    };
    assert_eq!(code(&decide(Some("tasks"))), "board::config::invalid");
    let admitted = decide(None);
    assert_eq!(admitted.code, 0, "{}", text(&admitted.stderr));
}

/// `board decide --capability review.comment --path /notes/n` with `extra`, as the
/// owner, with `stdin`.
fn decide_showing(board: &Scenario, extra: &[&str], stdin: &[u8]) -> Output {
    let arguments = [
        "decide",
        "--capability",
        "review.comment",
        "--path",
        "/notes/n",
    ];
    let arguments: Vec<&str> = arguments.iter().chain(extra).copied().collect();
    inside(
        None,
        board.workdir(),
        &config(None),
        None,
        &arguments,
        stdin,
    )
    .0
}

#[test]
fn a_decide_given_both_text_and_a_record_is_refused_as_usage_and_one_given_text_is_admitted() {
    let board = uncommitted();
    let arguments = [
        "--json",
        "decide",
        "--capability",
        "a.b",
        "--path",
        "/n",
        "--text",
        "-",
        "--record",
        "-",
    ];
    let both = board_with(board.workdir(), None, &arguments, b"{}");
    assert_eq!(both.code, 2);
    assert_eq!(json(&both)["code"], "board::cli::usage");
    let admitted = decide_showing(&board, &["--text", "-"], b"{}");
    assert_eq!(admitted.code, 0, "{}", text(&admitted.stderr));
}

#[test]
fn a_decide_whose_text_file_cannot_be_read_is_refused_as_usage_and_text_on_stdin_is_admitted() {
    let board = uncommitted();
    let missing = decide_showing(&board, &["--text", "missing.md"], b"");
    assert_eq!(code(&missing), "board::cli::usage");
    let stderr = text(&missing.stderr);
    assert!(
        stderr.contains("the text in missing.md cannot be read"),
        "{stderr}"
    );
    let admitted = decide_showing(&board, &["--text", "-"], b"t\n");
    assert_eq!(admitted.code, 0, "{}", text(&admitted.stderr));
}

#[test]
fn a_plugins_decide_showing_text_writes_a_pending_effect_that_get_shows_with_its_digest() {
    let (board, personal) = (uncommitted(), uncommitted());
    let xdg = naming(&personal);
    let arguments = [
        "--json",
        "decide",
        "--capability",
        "review.comment",
        "--path",
        "/notes/n",
        "--text",
        "-",
    ];
    let plugin = Some(OsString::from("review"));
    let (asked, _) = inside(plugin, board.workdir(), &xdg, None, &arguments, b"hi\n");
    let asked = json(&asked);
    assert_eq!(asked["code"], "board::settings::asked");
    let id = asked["fields"]["effect"].as_str().unwrap();
    let pending = format!("/effects/pending/{id}");
    let (got, _) = known(
        board.workdir(),
        &xdg,
        None,
        &["--personal", "get", &pending, "--json"],
    );
    assert_eq!(got.code, 0, "{}", text(&got.stderr));
    let record = &json(&got)["data"][0]["record"];
    assert_eq!(record["text"], "hi\n");
    assert_eq!(
        record["digest"],
        board_model::Digest::of(b"hi\n").to_string()
    );
}

#[test]
fn a_plugin_name_that_is_empty_not_utf8_or_not_a_name_is_refused_and_a_name_is_admitted() {
    use std::os::unix::ffi::OsStringExt;
    let board = uncommitted();
    let empty = config(None);
    let put = |plugin: OsString| {
        let record = br#"{"$type": "lr/project/v1"}"#;
        let arguments = ["put", "/notes/n"];
        inside(
            Some(plugin),
            board.workdir(),
            &empty,
            None,
            &arguments,
            record,
        )
        .0
    };
    for refused in [
        OsString::from_vec(b"tas\xffks".to_vec()),
        OsString::new(),
        OsString::from("Tasks"),
        OsString::from("../tasks"),
    ] {
        let output = put(refused.clone());
        assert_eq!(code(&output), "board::config::invalid", "{refused:?}");
        assert!(text(&output.stderr).contains("not a plugin's name"));
    }
    assert!(!board.workdir().join("notes/n.json").exists());
    assert_eq!(text(&put(OsString::from("tasks")).stderr), "");
}

#[test]
fn a_write_command_the_put_check_does_not_cover_is_refused_under_a_plugin_and_admitted_for_the_owner()
 {
    let board = uncommitted();
    let empty = config(None);
    let schema = br#"{"type": "object"}"#;
    let run = |plugin: Option<&str>, arguments: &[&str], stdin: &[u8]| {
        inside(
            plugin.map(OsString::from),
            board.workdir(),
            &empty,
            None,
            arguments,
            stdin,
        )
        .0
    };
    let add = ["type", "add", "lr/kind/v1"];
    let refused = run(Some("tasks"), &add, schema);
    assert_eq!(code(&refused), "board::settings::from_plugin");
    assert!(text(&refused.stderr).contains("run board type add"));
    assert!(!board.workdir().join(".board/types/lr/kind").exists());
    assert_eq!(text(&run(None, &add, schema).stderr), "");
    assert!(
        board
            .workdir()
            .join(".board/types/lr/kind/v1.schema.json")
            .exists()
    );
    // A plugin's sync runs as the owner's does, and this board follows no
    // remote: sync moves commits the put check already saw.
    let sync = ["sync", "--no-push"];
    assert_eq!(
        code(&run(Some("tasks"), &sync, b"")),
        "board::sync::no_remote"
    );
    assert_eq!(code(&run(None, &sync, b"")), "board::sync::no_remote");
}

/// A personal board holding one pending effect, the known boards file that
/// names it, the effect and the file that holds it.
fn one_pending() -> (Scenario, Scenario, Effect, String) {
    let personal = uncommitted();
    let effect = Effect::new(
        "/b".into(),
        "tasks".parse().unwrap(),
        "put".into(),
        "/x".into(),
    );
    let pending = format!("effects/pending/{}.json", effect.id());
    let text = serde_json::to_string(&effect).unwrap();
    personal.write(&pending, Item::File(&text));
    let xdg = naming(&personal);
    (personal, xdg, effect, pending)
}

/// `board answer <arguments>` with `xdg`'s known boards file and `signer`'s
/// allowed signers file, and no signer to run.
fn answering(xdg: &Scenario, signer: &Signer, arguments: &[&str], stdin: &[u8]) -> Output {
    let context = Context {
        start: xdg.workdir().to_path_buf(),
        home: None,
        cache: None,
        plugins: None,
        boards: Some(xdg.workdir().join("board/config.json")),
        signer: None,
        allowed_signers: Some(signer.allowed()),
        attention_allowed_signers: Some(signer.allowed()),
        signed_rounds: None,
        environment: board_plugin::Environment::default(),
        complete: None,
        terminal: false,
        browser: None,
        binary: None,
        cursor: None,
        built_in: board_ops::BuiltIn::default(),
    };
    let arguments = [BINARY_NAME, "answer"]
        .iter()
        .chain(arguments)
        .map(OsString::from);
    run(arguments, &context, &mut &stdin[..], &mut Ran::default())
}

/// Approves a fresh pending effect with `--signature refused.sig`, holding
/// what `refused` makes of the owner's signature of it, or no such file for
/// `None`. That is refused with `code` and writes nothing. Then approves it
/// with `--signature -` and what `admitted` makes on stdin, which writes
/// the seen record with those bytes and removes the effect. The refusal's
/// stderr is returned.
#[expect(
    clippy::disallowed_methods,
    reason = "it signs the pending effect's approval with the test key, as a phone would"
)]
fn approve_twins(
    code_wanted: &str,
    refused: impl FnOnce(&str) -> Option<Vec<u8>>,
    admitted: impl FnOnce(&str) -> Vec<u8>,
) -> String {
    let (personal, xdg, effect, pending) = one_pending();
    let (id, signer) = (effect.id(), Signer::new());
    let signature = signer.sign(&effect.approval());
    if let Some(bytes) = refused(&signature) {
        signer.write("refused.sig", Item::Bytes(&bytes));
    }
    let file = signer.directory().join("refused.sig");
    let approve = [
        id.as_str(),
        "approve",
        "--signature",
        file.to_str().unwrap(),
    ];
    let refusal = answering(&xdg, &signer, &approve, b"");
    assert_eq!(code(&refusal), code_wanted);
    assert!(personal.workdir().join(&pending).exists());
    let bytes = admitted(&signature);
    let approve = [id.as_str(), "approve", "--signature", "-"];
    let approved = answering(&xdg, &signer, &approve, &bytes);
    assert_eq!(text(&approved.stderr), "");
    let seen = personal.workdir().join(format!("effects/seen/{id}.json"));
    let seen: Value = serde_json::from_slice(&std::fs::read(seen).unwrap()).unwrap();
    assert_eq!(seen["signature"].as_str().unwrap().as_bytes(), &bytes[..]);
    assert!(!personal.workdir().join(&pending).exists());
    text(&refusal.stderr)
}

#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "it signs the approval with another key"
)]
fn approving_with_a_signature_by_another_key_is_refused_as_unsigned_with_its_own_hint_and_the_owners_is_written_without_a_signer()
 {
    let stderr = approve_twins(
        "board::settings::unsigned",
        |_| Some(Signer::new().sign(&one_pending().2.approval()).into_bytes()),
        |signature| signature.as_bytes().to_vec(),
    );
    assert!(stderr.contains("the signature given with --signature did not verify"));
    assert!(!stderr.contains("list the owner's key as `owner`"));
}

#[test]
fn approving_with_an_empty_signature_file_is_refused_as_unsigned_and_a_full_one_is_admitted() {
    approve_twins(
        "board::settings::unsigned",
        |_| Some(Vec::new()),
        |signature| signature.as_bytes().to_vec(),
    );
}

#[test]
fn approving_with_a_signature_file_that_does_not_exist_is_refused_as_usage_and_one_that_does_is_admitted()
 {
    let stderr = approve_twins(
        "board::cli::usage",
        |_| None,
        |signature| signature.as_bytes().to_vec(),
    );
    assert!(stderr.contains("refused.sig cannot be read"), "{stderr}");
}

#[test]
fn approving_with_a_signature_that_is_not_utf8_is_refused_as_usage_and_the_same_in_utf8_is_admitted()
 {
    let stderr = approve_twins(
        "board::cli::usage",
        |signature| Some([signature.as_bytes(), b"\xff"].concat()),
        |signature| [signature.as_bytes(), b" "].concat(),
    );
    assert!(stderr.contains("is not UTF-8"), "{stderr}");
}

#[test]
fn approving_with_a_signature_over_the_limit_is_refused_as_usage_and_one_at_the_limit_is_admitted()
{
    let padded = |signature: &str, length: usize| {
        let mut bytes = signature.as_bytes().to_vec();
        bytes.resize(length, b'\n');
        bytes
    };
    let limit = crate::effects::MAX_SIGNATURE_BYTES;
    let stderr = approve_twins(
        "board::cli::usage",
        |signature| Some(padded(signature, limit + 1)),
        |signature| padded(signature, limit),
    );
    assert!(
        stderr.contains(&format!("refused.sig is over {limit} bytes")),
        "{stderr}"
    );
}

#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "it signs the approval with the test key, as a phone would"
)]
fn approving_with_no_input_and_no_signature_is_refused_as_usage_and_with_a_signature_is_admitted() {
    let (personal, xdg, effect, pending) = one_pending();
    let (id, signer) = (effect.id(), Signer::new());
    let signature = signer.sign(&effect.approval());
    let refused = answering(&xdg, &signer, &[&id, "approve", "--no-input"], b"");
    assert_eq!(refused.code, 2);
    assert_eq!(code(&refused), "board::cli::usage");
    assert!(
        text(&refused.stderr).contains("pass it with --signature <FILE>"),
        "{}",
        text(&refused.stderr)
    );
    assert!(personal.workdir().join(&pending).exists());
    let approve = [id.as_str(), "approve", "--no-input", "--signature", "-"];
    let admitted = answering(&xdg, &signer, &approve, signature.as_bytes());
    assert_eq!(admitted.code, 0, "{}", text(&admitted.stderr));
    assert!(!personal.workdir().join(&pending).exists());
}

#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "it signs the approval with the test key"
)]
fn refusing_with_a_signature_is_refused_as_usage_and_refusing_without_one_is_admitted() {
    let (personal, xdg, effect, pending) = one_pending();
    let (id, signer) = (effect.id(), Signer::new());
    let signature = signer.sign(&effect.approval());
    let refuse = [id.as_str(), "refuse", "--signature", "-"];
    let refused = answering(&xdg, &signer, &refuse, signature.as_bytes());
    assert_eq!(code(&refused), "board::cli::usage");
    assert!(text(&refused.stderr).contains("a refusal is unsigned"));
    assert!(personal.workdir().join(&pending).exists());
    let admitted = answering(&xdg, &signer, &[&id, "refuse"], b"");
    assert_eq!(text(&admitted.stderr), "");
    assert!(!personal.workdir().join(&pending).exists());
}

/// A board whose `origin` is `url`, holding /projects/p.
fn originated(url: &str) -> Scenario {
    let scenario = uncommitted();
    let remote = format!("[remote \"origin\"]\n\turl = {url}\n");
    scenario.write(".git/config", Item::Appended(&remote));
    scenario
}

const URI: &str = "board://acme/team-board/projects/p";

#[test]
fn uri_prints_a_records_uri_from_the_boards_origin_and_a_board_with_none_is_refused() {
    let team = originated("git@github.com:acme/team-board.git");
    let xdg = config(None);
    let (printed, _) = known(team.workdir(), &xdg, None, &["uri", "/projects/p"]);
    assert_eq!(text(&printed.stderr), "");
    assert_eq!(text(&printed.stdout), format!("{URI}\n"));
    let projects = team.workdir().join("projects");
    let (relative, _) = known(&projects, &xdg, None, &["uri", "p", "--json"]);
    assert_eq!(json(&relative)["data"]["uri"], URI);
    assert_eq!(json(&relative)["data"]["path"], "/projects/p");
    let alone = uncommitted();
    let (refused, _) = known(alone.workdir(), &xdg, None, &["uri", "/projects/p"]);
    assert_eq!(refused.code, 1);
    assert_eq!(code(&refused), "board::uri::no_remote");
}

#[test]
fn a_uri_reads_the_known_board_with_its_remote_from_anywhere_and_an_unknown_remote_is_not_found() {
    let team = originated("https://github.com/acme/team-board.git");
    let elsewhere = Scenario::new();
    let xdg = listing(&[&team]);
    for command in [
        vec!["get", URI],
        vec!["ls", "board://acme/team-board/projects"],
        vec!["check", "board://acme/team-board/projects"],
        vec!["refs", URI],
        vec!["uri", URI],
    ] {
        let (read, prefix) = known(elsewhere.workdir(), &xdg, None, &command);
        assert_eq!(read.code, 0, "{command:?}: {}", text(&read.stderr));
        assert_eq!(prefix, "/", "{command:?}");
    }
    let (read, _) = known(elsewhere.workdir(), &xdg, None, &["get", URI]);
    assert_eq!(text(&read.stdout), r#"{"$type": "lr/project/v1"}"#);
    let other = "board://acme/other-board/projects/p";
    let (lost, _) = known(elsewhere.workdir(), &xdg, None, &["get", other]);
    assert_eq!(lost.code, 1);
    assert_eq!(code(&lost), "board::uri::not_found");
    let (lost, _) = known(elsewhere.workdir(), &xdg, None, &["get", "board://acme"]);
    assert_eq!(code(&lost), "board::uri::invalid");
}

#[test]
fn uris_naming_two_boards_are_refused_and_two_naming_one_board_are_admitted() {
    let team = originated("git@github.com:acme/team-board.git");
    let other = originated("git@github.com:acme/other-board.git");
    let xdg = listing(&[&team, &other]);
    let elsewhere = Scenario::new();
    let both = ["get", URI, "board://acme/other-board/projects/p"];
    let (refused, _) = known(elsewhere.workdir(), &xdg, None, &both);
    assert_eq!(refused.code, 2);
    assert_eq!(code(&refused), "board::cli::usage");
    let one = ["get", URI, "board://acme/team-board/projects/p"];
    let (admitted, _) = known(elsewhere.workdir(), &xdg, None, &one);
    assert_eq!(text(&admitted.stderr), "");
    assert_eq!(admitted.code, 0);
}

#[test]
fn a_record_a_uri_names_that_the_clone_lacks_suggests_a_sync_and_one_given_by_path_does_not() {
    let team = originated("git@github.com:acme/team-board.git");
    let xdg = listing(&[&team]);
    let elsewhere = Scenario::new();
    let missing = "board://acme/team-board/projects/q";
    let (lost, _) = known(elsewhere.workdir(), &xdg, None, &["get", missing]);
    assert_eq!(lost.code, 1);
    assert_eq!(code(&lost), "board::path::not_found");
    let sync = format!("`board -C {} sync --no-push`", team.path());
    assert!(text(&lost.stderr).contains(&sync), "{}", text(&lost.stderr));
    let (json_lost, _) = known(elsewhere.workdir(), &xdg, None, &["get", missing, "--json"]);
    assert!(text(&json_lost.stdout).contains("sync --no-push"));
    let (plain, _) = known(team.workdir(), &xdg, None, &["get", "/projects/q"]);
    assert_eq!(code(&plain), "board::path::not_found");
    assert!(
        !text(&plain.stderr).contains("sync"),
        "{}",
        text(&plain.stderr)
    );
    let (ls, _) = known(elsewhere.workdir(), &xdg, None, &["ls", missing]);
    assert_eq!(code(&ls), "board::path::not_found");
    assert!(text(&ls.stderr).contains(&sync), "{}", text(&ls.stderr));
}

#[test]
fn a_write_through_a_uri_is_refused_and_one_through_the_clones_path_is_admitted() {
    let team = originated("git@github.com:acme/team-board.git");
    let xdg = listing(&[&team]);
    let record = br#"{"$type": "lr/project/v1"}"#;
    let (put, _) = fed(team.workdir(), &xdg, None, &["put", URI], record);
    assert_eq!(put.code, 1);
    assert_eq!(code(&put), "board::uri::read_only");
    let (rm, _) = known(team.workdir(), &xdg, None, &["rm", URI]);
    assert_eq!(code(&rm), "board::uri::read_only");
    let (put, _) = fed(team.workdir(), &xdg, None, &["put", "/projects/p"], record);
    assert_eq!(text(&put.stderr), "");
    let (rm, _) = known(team.workdir(), &xdg, None, &["rm", "/projects/p"]);
    assert_eq!(text(&rm.stderr), "");
}

#[test]
fn a_uri_beside_a_plain_path_c_or_personal_is_refused_and_the_uri_alone_is_admitted() {
    let team = originated("git@github.com:acme/team-board.git");
    let personal = uncommitted();
    let xdg = config(Some(
        &json!({"boards": [team.path()], "personal": personal.path()}).to_string(),
    ));
    let elsewhere = Scenario::new();
    let other = personal.path();
    for (command, named) in [
        (vec!["get", URI, "/projects/p"], "/projects/p"),
        (vec!["get", "p", URI], "p"),
        (vec!["-C", &other, "get", URI], other.as_str()),
        (vec!["--personal", "get", URI], "--personal"),
        (
            vec!["-C", &other, "ls", "board://acme/team-board/projects"],
            other.as_str(),
        ),
    ] {
        let (refused, _) = known(elsewhere.workdir(), &xdg, None, &command);
        assert_eq!(refused.code, 2, "{command:?}");
        assert_eq!(code(&refused), "board::cli::usage", "{command:?}");
        let stderr = text(&refused.stderr);
        assert!(stderr.contains(named), "{command:?}: {stderr}");
        assert!(stderr.contains("  help:  "), "{stderr}");
    }
    let (admitted, _) = known(elsewhere.workdir(), &xdg, None, &["get", URI]);
    assert_eq!(admitted.code, 0, "{}", text(&admitted.stderr));
    let (plain, _) = known(
        elsewhere.workdir(),
        &xdg,
        None,
        &["-C", &other, "get", "/projects/p"],
    );
    assert_eq!(plain.code, 0, "{}", text(&plain.stderr));
}

/// A board with no origin that mounts `clone` at `/repos/team`.
fn mounting_board(clone: &Scenario) -> Scenario {
    let scenario = uncommitted();
    let commit = clone.commit(&[("x.json", "1")]);
    let mount = mount_of(&clone.path(), commit);
    scenario.write("repos/team.json", Item::File(&mount));
    scenario
}

#[test]
fn a_uri_read_inside_a_board_that_mounts_its_clone_prints_the_record_and_from_outside_any_board_is_not_found()
 {
    let team = originated("git@github.com:acme/team-board.git");
    let mine = mounting_board(&team);
    let xdg = config(None);
    let (read, _) = known(mine.workdir(), &xdg, None, &["get", URI]);
    assert_eq!(text(&read.stderr), "");
    assert_eq!(text(&read.stdout), r#"{"$type": "lr/project/v1"}"#);
    let elsewhere = Scenario::new();
    let (lost, _) = known(elsewhere.workdir(), &xdg, None, &["get", URI]);
    assert_eq!(lost.code, 1);
    assert_eq!(code(&lost), "board::uri::not_found");
    let stderr = text(&lost.stderr);
    assert!(
        stderr.contains("`board -C <dir> get /projects/p`"),
        "{stderr}"
    );
}

#[test]
fn a_uri_read_inside_a_clone_of_its_remote_reads_that_clone_and_inside_a_clone_of_another_is_not_found()
 {
    let team = originated("git@github.com:acme/team-board.git");
    let xdg = config(None);
    let projects = team.workdir().join("projects");
    let (read, prefix) = known(&projects, &xdg, None, &["get", URI]);
    assert_eq!(text(&read.stderr), "");
    assert_eq!(text(&read.stdout), r#"{"$type": "lr/project/v1"}"#);
    assert_eq!(prefix, "/");
    let other = originated("git@github.com:acme/other-board.git");
    let (lost, _) = known(other.workdir(), &xdg, None, &["get", URI]);
    assert_eq!(code(&lost), "board::uri::not_found");
}

#[test]
fn an_undated_answer_through_the_run_warns_once_that_it_wrote_a_date_gated_personal_board() {
    let (personal, xdg, effect, _) = one_pending();
    let gated = r#"{"$type": "board/config/v1", "commit_on_put": false, "min_board": {"built": "2026-11-13T00:00:00Z"}}"#;
    personal.write(".board/board.json", Item::File(gated));
    // Each test runs in its own process, so the build declared here binds
    // only this test.
    board_ops::declare_build("0.0.0+abc", None);
    let refused = answering(&xdg, &Signer::new(), &[&effect.id(), "refuse"], b"");
    assert_eq!(refused.code, 0, "{}", text(&refused.stderr));
    let stderr = text(&refused.stderr);
    assert_eq!(stderr.matches("warning: ").count(), 1, "{stderr}");
    assert!(stderr.contains("no build date"), "{stderr}");
    let seen = personal
        .workdir()
        .join(format!("effects/seen/{}.json", effect.id()));
    assert!(seen.exists());
}
