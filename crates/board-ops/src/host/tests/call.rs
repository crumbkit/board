//! A built-in plugin's call is the `board call` a process plugin runs:
//! one call deeper, as the same plugin, with only its capability's declared
//! variables.

use super::*;

/// `outer`, built in, calling `fixture.due` with `input` through its host,
/// answering with the output or with the call's refusal.
fn calling(input: &'static str) -> Fixture {
    answering(
        "outer",
        Box::new(move |host| {
            let refused = |command, refusal: &Refusal| board_refused("outer", command, refusal);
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
            calling(self.input),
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
