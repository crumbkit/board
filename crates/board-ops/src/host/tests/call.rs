//! A built-in plugin's call is the `board call` a process plugin runs:
//! one call deeper, as the same plugin, with only its capability's declared
//! variables. Its `board` is the one `--personal` or `-C` opens.

use std::path::Path;

use super::*;
use crate::KnownBoards;
use crate::host::Elsewhere;

/// `outer`, built in, calling `fixture.due` with `input` through its host,
/// or through the board `elsewhere` names, answering with the output or
/// with the call's refusal.
fn calling(input: &'static str, elsewhere: Option<Elsewhere>) -> Fixture {
    answering(
        "outer",
        Box::new(move |host| {
            let refused = |command, refusal: &Refusal| board_refused("outer", command, refusal);
            let other;
            let host = match &elsewhere {
                Some(elsewhere) => {
                    let flag = match elsewhere {
                        Elsewhere::Personal => "--personal",
                        Elsewhere::Directory(_) => "-C",
                    };
                    other = (host.board(elsewhere)).map_err(|refusal| refused(flag, &refusal))?;
                    &*other
                }
                None => host,
            };
            let input = serde_json::from_str(input).unwrap();
            match host.call(&target("fixture.due"), &input) {
                Ok(report) => Ok(report.output),
                Err(refusal) => Err(refused("call", &refusal)),
            }
        }),
    )
}

/// The case `outer.due` makes in `board`, the board and how `fixture`
/// answers, when the call starts at `depth` and `fixture` comes from
/// `source`.
#[derive(Clone, Copy, Debug)]
struct Nested {
    enabled: &'static [&'static str],
    input: &'static str,
    depth: &'static str,
    reply: Reply,
}

const NESTED: Nested = Nested {
    enabled: &["outer", "fixture"],
    input: r#"{"n": 1}"#,
    depth: "0",
    reply: Reply::Output(r#"{"count": 2}"#),
};

const BOTH: &[(&str, bool)] = &[("outer", true), ("fixture", true)];

impl Nested {
    fn call(self) -> Result<Value, Box<Refusal>> {
        let scenario = board(BOTH, self.enabled, Holds::Same);
        let plugins = vec![
            calling(self.input, None),
            answering("fixture", self.reply.answer()),
        ];
        let mut board = open(&scenario);
        board.build_in(built(plugins));
        let plugins = Plugins {
            environment: environment(self.depth),
            ..Plugins::default()
        };
        (board.call(&target("outer.due"), br#"{"n": 1}"#, &plugins))
            .map(|report| report.output)
            .map_err(|error| Box::new(error.refusal()))
    }
}

/// Each refusal of a nested call: Board's code, the refused case and its
/// admitted twin.
const REFUSALS: [(&str, Nested, Nested); 5] = [
    (
        "board::plugin::too_deep",
        Nested {
            depth: "7",
            ..NESTED
        },
        Nested {
            depth: "6",
            ..NESTED
        },
    ),
    (
        "board::plugin::not_enabled",
        Nested {
            enabled: &["outer"],
            ..NESTED
        },
        NESTED,
    ),
    (
        "board::plugin::bad_input",
        Nested {
            input: r#"{"n": "one"}"#,
            ..NESTED
        },
        NESTED,
    ),
    (
        "board::plugin::bad_output",
        Nested {
            reply: Reply::Output(r#"{"count": "two"}"#),
            ..NESTED
        },
        NESTED,
    ),
    (
        "fixture::task::late",
        Nested {
            reply: Reply::Error("fixture::task::late"),
            ..NESTED
        },
        NESTED,
    ),
];

#[test]
fn a_built_ins_call_is_refused_with_boards_code_as_board_call_refuses_it_and_its_twin_answers() {
    for (code, refused, admitted) in REFUSALS {
        let refusal = refused.call().unwrap_err();
        assert_eq!(
            refusal.code.as_str(),
            "outer::board::refused",
            "{refused:?}"
        );
        assert_eq!(refusal.fields["code"], json!(code), "{refused:?}");
        let start = format!("`board call` refused with {code}: ");
        assert!(refusal.message.starts_with(&start), "{}", refusal.message);
        let output = admitted
            .call()
            .unwrap_or_else(|refusal| panic!("{admitted:?}: {}", refusal.message));
        assert_eq!(output, json!({"count": 2}), "{admitted:?}");
    }
}

/// A known boards file naming `personal` as the personal board.
fn known(personal: &Path) -> KnownBoards {
    let file = json!({"personal": personal}).to_string().into_bytes();
    KnownBoards::parse(Path::new("/known/config.json"), Ok(file)).unwrap()
}

/// `outer.due` at `depth` in a board that enables only `outer`, calling
/// `fixture.due` in its own board or in the one `elsewhere` names, with
/// `known` the known boards.
fn elsewhere(
    elsewhere: Option<Elsewhere>,
    known: Option<&KnownBoards>,
    depth: &str,
) -> Result<Value, Box<Refusal>> {
    let scenario = board(BOTH, &["outer"], Holds::Same);
    let mut board = open(&scenario);
    board.build_in(built(vec![
        calling(NESTED.input, elsewhere),
        fixture("fixture"),
    ]));
    let plugins = Plugins {
        environment: environment(depth),
        known,
        ..Plugins::default()
    };
    (board.call(&target("outer.due"), br#"{"n": 1}"#, &plugins))
        .map(|report| report.output)
        .map_err(|error| Box::new(error.refusal()))
}

/// The code of `refusal`, a refusal `outer` passed on, and Board's code in it.
fn codes(refusal: &Refusal) -> (&str, &Value) {
    (refusal.code.as_str(), &refusal.fields["code"])
}

#[test]
fn a_built_ins_personal_board_is_refused_when_the_known_boards_name_none_and_its_twin_calls_there()
{
    let personal = board(BOTH, NESTED.enabled, Holds::Same);
    let refusal = elsewhere(Some(Elsewhere::Personal), None, "0").unwrap_err();
    assert_eq!(
        codes(&refusal),
        ("outer::board::refused", &json!("board::config::not_found"))
    );
    let named = known(personal.workdir());
    let output = elsewhere(Some(Elsewhere::Personal), Some(&named), "0").unwrap();
    assert_eq!(output, json!({"count": 2}));
}

#[test]
fn a_built_ins_call_in_its_own_board_is_refused_where_that_board_does_not_enable_it_and_its_twin_in_the_personal_board_answers()
 {
    let personal = board(BOTH, NESTED.enabled, Holds::Same);
    let named = known(personal.workdir());
    let refusal = elsewhere(None, Some(&named), "0").unwrap_err();
    assert_eq!(
        codes(&refusal),
        (
            "outer::board::refused",
            &json!("board::plugin::not_enabled")
        )
    );
    let output = elsewhere(Some(Elsewhere::Personal), Some(&named), "0").unwrap();
    assert_eq!(output, json!({"count": 2}));
}

#[test]
fn a_call_through_another_board_is_as_deep_as_one_in_its_own_so_it_is_refused_too_deep_and_its_shallower_twin_answers()
 {
    let personal = board(BOTH, NESTED.enabled, Holds::Same);
    let named = known(personal.workdir());
    let refusal = elsewhere(Some(Elsewhere::Personal), Some(&named), "7").unwrap_err();
    assert_eq!(
        codes(&refusal),
        ("outer::board::refused", &json!("board::plugin::too_deep"))
    );
    let output = elsewhere(Some(Elsewhere::Personal), Some(&named), "6").unwrap();
    assert_eq!(output, json!({"count": 2}));
}

#[test]
fn a_built_ins_board_in_a_directory_that_does_not_exist_is_refused_as_minus_c_refuses_it_and_one_that_exists_is_opened()
 {
    let other = board(BOTH, NESTED.enabled, Holds::Same);
    let root = other.workdir().to_path_buf();
    let missing = Elsewhere::Directory(root.join("missing"));
    let refusal = elsewhere(Some(missing), None, "0").unwrap_err();
    assert_eq!(
        codes(&refusal),
        ("outer::board::refused", &json!("board::cli::usage"))
    );
    assert!(
        refusal.message.contains("does not exist"),
        "{}",
        refusal.message
    );
    let output = elsewhere(Some(Elsewhere::Directory(root)), None, "0").unwrap();
    assert_eq!(output, json!({"count": 2}));
}

/// `outer` putting a record at `path` in the personal board, answering
/// with the count of files written, or with the put's refusal.
fn putting_elsewhere(path: &'static str) -> Fixture {
    answering(
        "outer",
        Box::new(move |host| {
            let refused = |command, refusal: &Refusal| board_refused("outer", command, refusal);
            let other = (host.board(&Elsewhere::Personal))
                .map_err(|refusal| refused("--personal", &refusal))?;
            let line = json!({"path": path, "record": {"$type": "outer/item/v1"}});
            match other.put(&[line]) {
                Ok(report) => Ok(json!({"count": report.writes.len()})),
                Err(error) => Err(refused("put --batch", &error.refusal())),
            }
        }),
    )
}

#[test]
fn a_put_in_the_personal_board_is_checked_as_the_plugin_so_an_owner_only_path_is_refused_and_its_twin_is_written()
 {
    let put = |path| {
        let personal = board(BOTH, NESTED.enabled, Holds::Same);
        personal.identified();
        let scenario = board(BOTH, &["outer"], Holds::Same);
        let mut board = open(&scenario);
        board.build_in(built(vec![putting_elsewhere(path)]));
        let named = known(personal.workdir());
        let plugins = Plugins {
            known: Some(&named),
            ..Plugins::default()
        };
        let called = board.call(&target("outer.due"), br#"{"n": 1}"#, &plugins);
        (called.map(|report| report.output)).map_err(|error| Box::new(error.refusal()))
    };
    let refusal = put("/notes/a–b").unwrap_err();
    assert_eq!(refusal.code.as_str(), "outer::board::refused");
    let line = &refusal.fields["refusals"][0];
    assert_eq!(
        (&line["code"], &line["fields"]["plugin"]),
        (&json!("board::settings::from_plugin"), &json!("outer"))
    );
    assert_eq!(put("/notes/a").unwrap(), json!({"count": 1}));
}
