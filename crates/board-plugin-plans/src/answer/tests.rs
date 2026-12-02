//! `answer` records what the pane mod records: the answer, with the question
//! put back unchanged in the same put, or a refusal that says why not.

use std::rc::Rc;
use std::time::{Duration, SystemTime};

use board_ops::{Limit, Plugin, Plugins};
use board_plugin::Target;
use board_scenario::Item;
use serde_json::json;

use super::*;
use crate::Plans;
use crate::open::tests::{Answering, body, host, plans_board};

const QUESTION: &str = "/projects/a/questions/q";
const BLOB: &str = "4b825dc642cb6eb9a060e54bf8d69288fbe4904d";
const ANSWER_BLOB: &str = "e69de29bb2d1d6434b8b29ae775ad8c2e48c5391";

/// 2026-11-04T22:50:00Z.
fn now() -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_mins(29_897_210)
}

/// A question with options `a` and `b`, recommending `a`, and `fields`
/// added or replacing its own.
fn question(fields: &Value) -> Value {
    let mut fields = fields.clone();
    let defaults = json!({
        "options": [{"id": "a", "text": "Go."}, {"id": "b", "text": "Stay."}],
        "recommendation": "a",
        "why": "It is simpler.",
    });
    for (name, value) in defaults.as_object().unwrap() {
        if fields.get(name).is_none() {
            fields[name] = value.clone();
        }
    }
    body("2026-10-01T09:00:00Z", &fields)
}

/// The rows `QUESTION_SQL` returns for the question at `QUESTION` with
/// `fields`, of `kind`, and an answer at each of `answers`.
fn rows(kind: &str, fields: &Value, answers: &[&str]) -> Vec<Vec<Value>> {
    let asked = vec![
        json!("question"),
        json!(QUESTION),
        json!(kind),
        json!(BLOB),
        question(fields),
    ];
    let answered = answers.iter().map(|path| {
        vec![
            json!("answer"),
            json!(path),
            json!("plans/answer/v1"),
            json!(BLOB),
            Value::Null,
        ]
    });
    std::iter::once(asked).chain(answered).collect()
}

/// The rows for the question at `QUESTION` with the answer stored at
/// `/projects/a/answers/q` as `stored`, whose blob is `ANSWER_BLOB`.
fn rows_answered(stored: &Value) -> Vec<Vec<Value>> {
    let mut rows = rows("plans/question/v1", &json!({}), &[]);
    rows.push(vec![
        json!("answer"),
        json!("/projects/a/answers/q"),
        json!("plans/answer/v2"),
        json!(ANSWER_BLOB),
        json!(stored.to_string()),
    ]);
    rows
}

/// An answer to `QUESTION` that chose `a`, given at 2026-11-04T20:00:00Z.
fn first_answer() -> Value {
    json!({
        "$type": "plans/answer/v2",
        "question": QUESTION,
        "choice": "a",
        "words": "Go.",
        "answered": "2026-11-04T20:00:00Z",
        "by": {"session": "local_0c"},
        "written_by": "board-app/phone",
    })
}

/// A host answering with `rows` at `now`.
fn at_now(rows: Vec<Vec<Value>>) -> Answering {
    let mut host = host(rows);
    host.settings.now = now();
    host
}

#[test]
fn an_answer_is_one_put_of_the_new_answer_and_the_question_unchanged() {
    let host = at_now(rows("plans/question/v1", &json!({}), &[]));
    let input = json!({"path": QUESTION, "option": "b", "session": "local_0c", "written_by": "board-app/phone"});
    let output = answer(&host, &input).unwrap();
    assert_eq!(
        output,
        json!({
            "answer": "/projects/a/answers/q",
            "question": QUESTION,
            "choice": "b",
            "words": "Stay.",
            "answered": "2026-11-04T22:50:00Z",
        })
    );
    assert_eq!(host.asked.take(), [(question_sql(QUESTION), Limit::ALL)]);
    let unchanged: Value = serde_json::from_str(question(&json!({})).as_str().unwrap()).unwrap();
    assert_eq!(
        host.puts.take(),
        [vec![
            json!({"path": "/projects/a/answers/q", "expect": "none", "record": {
                "$type": "plans/answer/v2",
                "question": QUESTION,
                "choice": "b",
                "words": "Stay.",
                "answered": "2026-11-04T22:50:00Z",
                "by": {"session": "local_0c"},
                "written_by": "board-app/phone",
            }}),
            json!({"path": QUESTION, "expect": BLOB, "record": unchanged}),
        ]]
    );
}

#[test]
fn the_owners_words_are_kept_verbatim_and_by_and_written_by_are_left_out_when_not_given() {
    let host = at_now(rows("plans/question/v1", &json!({}), &[]));
    let words = "  A, but only after the release.  ";
    let output = answer(
        &host,
        &json!({"path": QUESTION, "option": "a", "words": words}),
    )
    .unwrap();
    assert_eq!(
        (&output["choice"], &output["words"]),
        (&json!("a"), &json!(words))
    );
    let puts = host.puts.take();
    let record = puts[0][0]["record"].as_object().unwrap();
    let fields: Vec<&str> = record.keys().map(String::as_str).collect();
    assert_eq!(fields, ["$type", "answered", "choice", "question", "words"]);
}

#[test]
fn a_question_quoted_in_sql_is_read_by_its_own_path() {
    let path = "/projects/o'brien/questions/q";
    assert_eq!(
        question_sql(path),
        format!(
            "SELECT 'question' AS kind, q.logical, q.type, q.blob, q.body, {own}, w.logical, w.type \
             FROM records q LEFT JOIN records w \
             ON w.logical = substr(q.logical, 1, length(q.logical) - length({own})) \
             || json_extract(q.body, '$.blocks') \
             WHERE q.logical = '/projects/o''brien/questions/q' \
             UNION ALL SELECT 'answer', a.logical, a.type, a.blob, a.body, NULL, NULL, NULL \
             FROM records a, records q \
             WHERE q.logical = '/projects/o''brien/questions/q' \
             AND a.type IN ('plans/answer/v1', 'plans/answer/v2') \
             AND {}",
            crate::question::NAMES,
            own = "'/' || CASE WHEN q.path LIKE '%.json' THEN substr(q.path, 1, length(q.path) - 5) ELSE q.path END",
        )
    );
}

#[test]
fn a_new_answer_replaces_the_current_one_and_keeps_the_earlier_one_as_history() {
    let host = at_now(rows_answered(&first_answer()));
    let output = answer(
        &host,
        &json!({"path": QUESTION, "option": "b", "words": "Stay, for now."}),
    )
    .unwrap();
    assert_eq!(output.get("outcome"), None, "the answer was written");
    assert_eq!(output["answer"], "/projects/a/answers/q");
    assert_eq!(output["choice"], "b");
    let puts = host.puts.take();
    assert_eq!(
        puts[0][0],
        json!({"path": "/projects/a/answers/q", "expect": ANSWER_BLOB, "record": {
            "$type": "plans/answer/v2",
            "question": QUESTION,
            "choice": "b",
            "words": "Stay, for now.",
            "answered": "2026-11-04T22:50:00Z",
            "earlier": [{
                "choice": "a",
                "words": "Go.",
                "answered": "2026-11-04T20:00:00Z",
                "by": {"session": "local_0c"},
                "written_by": "board-app/phone",
            }],
        }})
    );
    assert_eq!(puts[0][1]["path"], QUESTION, "the question is put back too");
}

#[test]
fn a_third_answer_appends_to_the_history_oldest_first() {
    let mut second = first_answer();
    second["choice"] = json!("b");
    second["words"] = json!("Stay.");
    second["answered"] = json!("2026-11-04T21:00:00Z");
    second["earlier"] = json!([{"words": "Go.", "answered": "2026-11-04T20:00:00Z"}]);
    let host = at_now(rows_answered(&second));
    answer(&host, &json!({"path": QUESTION, "option": "a"})).unwrap();
    let puts = host.puts.take();
    let earlier = &puts[0][0]["record"]["earlier"];
    assert_eq!(earlier[0]["answered"], "2026-11-04T20:00:00Z");
    assert_eq!(earlier[1]["words"], "Stay.");
    assert_eq!(earlier.as_array().unwrap().len(), 2);
}

#[test]
fn the_same_option_and_words_as_the_current_answer_write_nothing() {
    let host = at_now(rows_answered(&first_answer()));
    let output = answer(&host, &json!({"path": QUESTION, "option": "a"})).unwrap();
    assert_eq!(output["outcome"], "already_answered");
    assert_eq!(output["choice"], "a");
    assert_eq!(host.puts.take().len(), 0);
}

#[test]
fn an_answer_that_repeats_an_earlier_one_but_not_the_current_one_is_written() {
    let mut current = first_answer();
    current["choice"] = json!("b");
    current["words"] = json!("Stay.");
    current["earlier"] =
        json!([{"choice": "a", "words": "Go.", "answered": "2026-11-04T19:00:00Z"}]);
    let host = at_now(rows_answered(&current));
    let output = answer(&host, &json!({"path": QUESTION, "option": "a"})).unwrap();
    assert_eq!(output.get("outcome"), None);
    assert_eq!(host.puts.take().len(), 1);
}

#[test]
fn a_new_answer_to_a_question_that_is_no_longer_open_is_still_refused() {
    let mut rows = rows_answered(&first_answer());
    rows[0][4] = question(&json!({"status": "withdrawn"}));
    let host = at_now(rows);
    let error = answer(&host, &json!({"path": QUESTION, "option": "b"})).unwrap_err();
    assert_eq!(error.code, "plans::answer::not_open");
    assert_eq!(host.puts.take().len(), 0);
}

/// The rows for the question at `QUESTION` with `answers`, each an answer's
/// path, blob and body as the query returns them.
fn rows_with(answers: &[(&str, Value, Value)]) -> Vec<Vec<Value>> {
    let mut rows = rows("plans/question/v1", &json!({}), &[]);
    for (path, blob, body) in answers {
        rows.push(vec![
            json!("answer"),
            json!(path),
            json!("plans/answer/v2"),
            blob.clone(),
            body.clone(),
        ]);
    }
    rows
}

/// A question with a second answer beside the one at its own id is still
/// refused with `already_answered`, naming both, and writes nothing. Its twin
/// has only the answer at its own id, which the new answer replaces.
#[test]
fn a_second_answer_beside_the_one_at_the_questions_own_id_is_refused_and_its_twin_is_replaced() {
    let own = (
        "/projects/a/answers/q",
        json!(ANSWER_BLOB),
        json!(first_answer().to_string()),
    );
    let other = (
        "/projects/a/answers/other",
        json!(BLOB),
        json!(first_answer().to_string()),
    );
    let input = json!({"path": QUESTION, "option": "b"});
    let host = at_now(rows_with(&[own.clone(), other]));
    let error = answer(&host, &input).unwrap_err();
    assert_eq!(error.code, "plans::answer::already_answered");
    assert!(
        error.message.contains("/projects/a/answers/q")
            && error.message.contains("/projects/a/answers/other"),
        "{}",
        error.message
    );
    assert_eq!(host.puts.take().len(), 0);
    let host = at_now(rows_with(&[own]));
    answer(&host, &input).unwrap();
    assert_eq!(host.puts.take()[0][0]["expect"], ANSWER_BLOB);
}

/// An answer at the question's own id whose body does not read as an object
/// cannot be replaced, so the call is refused with `already_answered` and
/// writes nothing. Its twin's body is an object, which the new answer
/// replaces.
#[test]
fn an_answer_at_the_own_id_whose_body_is_not_an_object_is_refused_and_its_twin_is_replaced() {
    let input = json!({"path": QUESTION, "option": "b"});
    for body in [json!("[\"Go.\"]"), Value::Null] {
        let host = at_now(rows_with(&[(
            "/projects/a/answers/q",
            json!(ANSWER_BLOB),
            body.clone(),
        )]));
        let error = answer(&host, &input).unwrap_err();
        assert_eq!(error.code, "plans::answer::already_answered", "{body}");
        assert_eq!(host.puts.take().len(), 0, "{body}");
    }
    let host = at_now(rows_with(&[(
        "/projects/a/answers/q",
        json!(ANSWER_BLOB),
        json!(first_answer().to_string()),
    )]));
    answer(&host, &input).unwrap();
    assert_eq!(host.puts.take().len(), 1);
}

/// An answer at the question's own id that the query returns with no blob
/// cannot be replaced, since the put could not expect it, so the call is
/// refused with `already_answered` and writes nothing. Its twin has a blob,
/// which the put expects.
#[test]
fn an_answer_at_the_own_id_with_no_blob_is_refused_and_its_twin_with_a_blob_is_replaced() {
    let input = json!({"path": QUESTION, "option": "b"});
    let host = at_now(rows_with(&[(
        "/projects/a/answers/q",
        Value::Null,
        json!(first_answer().to_string()),
    )]));
    let error = answer(&host, &input).unwrap_err();
    assert_eq!(error.code, "plans::answer::already_answered");
    assert_eq!(host.puts.take().len(), 0);
    let host = at_now(rows_with(&[(
        "/projects/a/answers/q",
        json!(ANSWER_BLOB),
        json!(first_answer().to_string()),
    )]));
    answer(&host, &input).unwrap();
    assert_eq!(host.puts.take()[0][0]["expect"], ANSWER_BLOB);
}

/// The replaced answer's time moves into `earlier` in UTC with the offset
/// `Z`, which the schema's Timestamp shape requires: an offset such as
/// `+00:00` or `+01:00` is rewritten as the same moment, and a time that
/// already ends in `Z` is kept as it was written.
#[test]
fn a_replaced_answers_time_moves_into_earlier_in_utc_with_z_and_a_z_time_is_kept() {
    for (written, kept) in [
        ("2026-11-04T20:00:00+00:00", "2026-11-04T20:00:00Z"),
        ("2026-11-04T20:00:00+01:00", "2026-11-04T19:00:00Z"),
        (
            "2026-11-04T20:00:00.25-00:30",
            "2026-11-04T20:30:00.250000Z",
        ),
        ("2026-11-04T20:00:00Z", "2026-11-04T20:00:00Z"),
        ("2026-11-04T20:00:00.5Z", "2026-11-04T20:00:00.5Z"),
    ] {
        let mut stored = first_answer();
        stored["answered"] = json!(written);
        stored["earlier"] = json!([{"words": "Wait.", "answered": "2026-11-04T19:00:00Z"}]);
        let host = at_now(rows_answered(&stored));
        answer(&host, &json!({"path": QUESTION, "option": "b"})).unwrap();
        let puts = host.puts.take();
        let earlier = &puts[0][0]["record"]["earlier"];
        assert_eq!(earlier[1]["answered"], kept, "{written}");
        assert_eq!(earlier[0]["answered"], "2026-11-04T19:00:00Z", "{written}");
    }
}

/// The answer schema's `earlier` entries use the shared shapes: `words` is
/// Prose, and `answered` is a Timestamp, so a time with an offset other than
/// `Z` is refused and its twin ending in `Z` is admitted.
#[test]
fn an_earlier_answers_words_are_prose_and_its_time_must_end_in_z() {
    let schemas: std::collections::BTreeMap<String, Value> = (Plans.schemas().into_iter())
        .map(|(name, schema)| (name.as_str().to_owned(), schema))
        .collect();
    let earlier = &schemas["plans/answer/v2"]["$defs"]["EarlierAnswer"]["properties"];
    assert_eq!(earlier["words"]["x-board-prose"], true);
    assert_eq!(earlier["answered"]["pattern"], "Z$");
    let schema = board_validate::Schema::compile(schemas["plans/answer/v2"].clone()).unwrap();
    let with = |answered: &str| {
        let mut record = first_answer();
        record["earlier"] = json!([{"words": "Go.", "answered": answered}]);
        record
    };
    assert!(schema.validate(&with("2026-11-04T20:00:00+00:00")).is_err());
    assert!(schema.validate(&with("2026-11-04T20:00:00Z")).is_ok());
}

/// plans.answer can replace the owner's current answer, so its manifest
/// entry is destructive, and idempotent because a repeat writes nothing; its
/// description says a different answer replaces the current one and keeps
/// it in `earlier`.
#[test]
fn plans_answer_is_declared_destructive_and_idempotent_and_says_it_replaces_the_answer() {
    let manifest = crate::manifest();
    let capability = (manifest["capabilities"].as_array().unwrap().iter())
        .find(|capability| capability["name"] == "answer")
        .unwrap();
    let hints = &capability["annotations"];
    assert_eq!(
        (
            &hints["readOnlyHint"],
            &hints["destructiveHint"],
            &hints["idempotentHint"]
        ),
        (&json!(false), &json!(true), &json!(true))
    );
    let description = capability["description"].as_str().unwrap();
    assert!(
        description.contains("replaces the current answer") && description.contains("earlier"),
        "{description}"
    );
}

/// Each refusal beside its twin, which differs in one thing and is admitted:
/// the input, the question's type, its fields and the answers that name it.
struct Case {
    code: &'static str,
    refused: (Value, &'static str, Value, &'static [&'static str]),
    admitted: (Value, &'static str, Value, &'static [&'static str]),
    names: &'static str,
}

fn cases() -> Vec<Case> {
    let input = |path: &str, option: &str| json!({"path": path, "option": option});
    let question = "plans/question/v1";
    vec![
        Case {
            code: "plans::answer::not_a_question_path",
            refused: (input("/projects/a/notes/q", "a"), question, json!({}), &[]),
            admitted: (input(QUESTION, "a"), question, json!({}), &[]),
            names: "/projects/a/notes/q",
        },
        Case {
            code: "plans::answer::not_a_question_path",
            refused: (
                input("/projects/a/questions/", "a"),
                question,
                json!({}),
                &[],
            ),
            admitted: (input(QUESTION, "a"), question, json!({}), &[]),
            names: "/projects/a/questions/",
        },
        Case {
            code: "plans::answer::not_a_question_path",
            refused: (input("/questions/q", "a"), question, json!({}), &[]),
            admitted: (input(QUESTION, "a"), question, json!({}), &[]),
            names: "/questions/q",
        },
        Case {
            code: "plans::answer::not_a_question_path",
            refused: (
                input("/projects//questions/q", "a"),
                question,
                json!({}),
                &[],
            ),
            admitted: (input(QUESTION, "a"), question, json!({}), &[]),
            names: "/projects//questions/q",
        },
        Case {
            code: "plans::answer::no_question",
            refused: (input(QUESTION, "a"), "plans/decision/v1", json!({}), &[]),
            admitted: (input(QUESTION, "a"), question, json!({}), &[]),
            names: "plans/decision/v1",
        },
        Case {
            code: "plans::answer::already_answered",
            refused: (
                input(QUESTION, "a"),
                question,
                json!({}),
                &["/projects/a/answers/elsewhere"],
            ),
            admitted: (input(QUESTION, "a"), question, json!({}), &[]),
            names: "/projects/a/answers/elsewhere",
        },
        Case {
            code: "plans::answer::not_open",
            refused: (
                input(QUESTION, "a"),
                question,
                json!({"status": "withdrawn"}),
                &[],
            ),
            admitted: (
                input(QUESTION, "a"),
                question,
                json!({"status": "open"}),
                &[],
            ),
            names: "withdrawn",
        },
        Case {
            code: "plans::answer::unknown_option",
            refused: (input(QUESTION, "c"), question, json!({}), &[]),
            admitted: (input(QUESTION, "b"), question, json!({}), &[]),
            names: "a, b",
        },
        Case {
            code: "plans::answer::words_needed",
            refused: (input(QUESTION, "none"), question, json!({}), &[]),
            admitted: (
                json!({"path": QUESTION, "option": "none", "words": "Neither."}),
                question,
                json!({}),
                &[],
            ),
            names: "none",
        },
        Case {
            code: "plans::answer::words_needed",
            refused: (input(QUESTION, "none"), question, json!({}), &[]),
            admitted: (
                input(QUESTION, "none"),
                question,
                json!({"options": [{"id": "none", "text": "Neither; drop it."}]}),
                &[],
            ),
            names: "none",
        },
    ]
}

#[test]
fn each_refusal_has_its_own_code_and_says_what_was_wrong_and_its_twin_is_recorded() {
    for Case {
        code,
        refused,
        admitted,
        names,
    } in cases()
    {
        let run = |(input, kind, fields, answers): &(Value, &str, Value, &[&str])| {
            let host = at_now(rows(kind, fields, answers));
            (answer(&host, input), host.puts.take().len())
        };
        let (result, puts) = run(&refused);
        let error = result.unwrap_err();
        assert_eq!(error.code, code, "{}", error.message);
        assert!(error.message.contains(names), "{code}: {}", error.message);
        assert!(error.hint.is_some(), "{code} suggests what to try");
        assert_eq!(puts, 0, "{code} writes nothing");
        let (result, puts) = run(&admitted);
        assert!(
            result.is_ok(),
            "{code}'s twin: {:?}",
            result.err().map(|e| e.message)
        );
        assert_eq!(puts, 1, "{code}'s twin writes");
    }
}

/// `none` that chooses no option stores no `choice`, and its twin, an
/// option whose id is `none`, stores it. Both report `none` as the choice.
#[test]
fn none_that_chooses_no_option_stores_no_choice_and_an_option_named_none_stores_it() {
    for (options, stored) in [
        (json!({}), None),
        (
            json!({"options": [{"id": "none", "text": "Neither; drop it."}]}),
            Some(json!("none")),
        ),
    ] {
        let host = at_now(rows("plans/question/v1", &options, &[]));
        let input = json!({"path": QUESTION, "option": "none", "words": "Neither."});
        let output = answer(&host, &input).unwrap();
        assert_eq!(output["choice"], "none", "{options}");
        let puts = host.puts.take();
        let record = puts[0][0]["record"].as_object().unwrap();
        assert_eq!(record.get("choice").cloned(), stored, "{options}");
    }
}

#[test]
fn an_option_whose_id_is_none_is_chosen_with_its_text() {
    let fields = json!({"options": [{"id": "none", "text": "Neither; drop it."}]});
    let host = at_now(rows("plans/question/v1", &fields, &[]));
    let output = answer(&host, &json!({"path": QUESTION, "option": "none"})).unwrap();
    assert_eq!(
        (&output["choice"], &output["words"]),
        (&json!("none"), &json!("Neither; drop it."))
    );
}

#[test]
fn a_question_body_that_is_not_an_object_is_no_question_and_an_object_is_answered() {
    for (body, admitted) in [
        (json!("[\"Which way?\"]"), false),
        (Value::Null, false),
        (question(&json!({})), true),
    ] {
        let rows = vec![vec![
            json!("question"),
            json!(QUESTION),
            json!("plans/question/v1"),
            json!(BLOB),
            body.clone(),
        ]];
        let result = answer(&at_now(rows), &json!({"path": QUESTION, "option": "a"}));
        match result {
            Ok(_) => assert!(admitted, "{body}"),
            Err(error) => {
                assert!(!admitted, "{body}: {}", error.message);
                assert_eq!(error.code, "plans::answer::no_question");
                assert!(
                    error
                        .message
                        .contains("does not read as a plans/question/v1")
                );
            }
        }
    }
}

#[test]
fn no_row_at_the_path_is_no_question_and_a_row_there_is_answered() {
    let refused = answer(
        &at_now(Vec::new()),
        &json!({"path": QUESTION, "option": "a"}),
    );
    assert_eq!(refused.unwrap_err().code, "plans::answer::no_question");
    let admitted = answer(
        &at_now(rows("plans/question/v1", &json!({}), &[])),
        &json!({"path": QUESTION, "option": "a"}),
    );
    assert!(admitted.is_ok());
}

/// A board holding the question at `QUESTION`, and a host over it at `now`.
fn on_board(fields: &Value) -> (board_scenario::Scenario, Answering) {
    let (scenario, board) = plans_board(&[("projects/a/questions/q", question(fields))]);
    let mut host = at_now(Vec::new());
    host.board = Some(board);
    (scenario, host)
}

#[test]
fn the_board_holds_the_answer_and_the_question_unchanged_after_the_call() {
    let (scenario, host) = on_board(&json!({"note": "Nobody wrote down the deadline."}));
    answer(&host, &json!({"path": QUESTION, "option": "a"})).unwrap();
    let read = |path: &str| -> Value {
        let text = std::fs::read_to_string(scenario.workdir().join(path)).unwrap();
        serde_json::from_str(&text).unwrap()
    };
    assert_eq!(
        read("projects/a/answers/q.json"),
        json!({
            "$type": "plans/answer/v2",
            "question": QUESTION,
            "choice": "a",
            "words": "Go.",
            "answered": "2026-11-04T22:50:00Z",
        })
    );
    let expected: Value = serde_json::from_str(
        question(&json!({"note": "Nobody wrote down the deadline."}))
            .as_str()
            .unwrap(),
    )
    .unwrap();
    assert_eq!(read("projects/a/questions/q.json"), expected);
    assert_eq!(
        expected["status"], "open",
        "an answer leaves the status open"
    );
}

#[test]
fn a_question_changed_after_the_read_is_refused_by_board_and_nothing_is_written() {
    for changed in [true, false] {
        let (scenario, host) = on_board(&json!({}));
        let scenario = Rc::new(scenario);
        if changed {
            let edited = question(&json!({"blocked_work": "the release"}));
            let there = Rc::clone(&scenario);
            *host.between.borrow_mut() = Some(Box::new(move || {
                there.write(
                    "projects/a/questions/q.json",
                    Item::File(edited.as_str().unwrap()),
                );
            }));
        }
        let result = answer(&host, &json!({"path": QUESTION, "option": "a"}));
        let answer_file = scenario.workdir().join("projects/a/answers/q.json");
        if changed {
            let refused = result.unwrap_err();
            assert_eq!(refused.code, "plans::board::refused");
            assert_eq!(refused.fields["code"], json!("board::put::stale"));
            assert!(!answer_file.exists(), "Board writes both lines or neither");
        } else {
            assert!(result.is_ok());
            assert!(answer_file.exists());
        }
    }
}

/// A replacement expects the current answer's blob, so an answer rewritten
/// after the read is refused by Board with `board::put::stale` and the
/// rewritten answer is left as it is. Its twin, with no rewrite, replaces the
/// answer.
#[test]
fn an_answer_changed_after_the_read_is_refused_by_board_and_its_twin_is_replaced() {
    for changed in [true, false] {
        let (scenario, board) = plans_board(&[
            ("projects/a/questions/q", question(&json!({}))),
            ("projects/a/answers/q", json!(first_answer().to_string())),
        ]);
        let mut host = at_now(Vec::new());
        host.board = Some(board);
        let scenario = Rc::new(scenario);
        let mut rewritten = first_answer();
        rewritten["words"] = json!("Go, today.");
        let rewritten = rewritten.to_string();
        if changed {
            let there = Rc::clone(&scenario);
            let text = rewritten.clone();
            *host.between.borrow_mut() = Some(Box::new(move || {
                there.write("projects/a/answers/q.json", Item::File(&text));
            }));
        }
        let result = answer(&host, &json!({"path": QUESTION, "option": "b"}));
        let file = scenario.workdir().join("projects/a/answers/q.json");
        let stored: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        if changed {
            let refused = result.unwrap_err();
            assert_eq!(refused.code, "plans::board::refused");
            assert_eq!(refused.fields["code"], json!("board::put::stale"));
            assert_eq!(stored["words"], "Go, today.", "the rewrite is kept");
            assert_eq!(stored.get("earlier"), None);
        } else {
            result.unwrap();
            assert_eq!(stored["choice"], "b");
            assert_eq!(stored["earlier"][0]["words"], "Go.");
        }
    }
}

/// An answer written by hand with an offset other than `Z` is replaced on a
/// real board: its time moves into `earlier` in UTC, which the schema's
/// Timestamp admits.
#[test]
fn an_answer_written_with_an_offset_is_replaced_on_a_board_and_kept_in_utc() {
    let mut stored = first_answer();
    stored["answered"] = json!("2026-11-04T20:00:00+00:00");
    let (scenario, board) = plans_board(&[
        ("projects/a/questions/q", question(&json!({}))),
        ("projects/a/answers/q", json!(stored.to_string())),
    ]);
    let mut host = at_now(Vec::new());
    host.board = Some(board);
    answer(&host, &json!({"path": QUESTION, "option": "b"})).unwrap();
    let file = scenario.workdir().join("projects/a/answers/q.json");
    let stored: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!(stored["choice"], "b");
    assert_eq!(stored["earlier"][0]["answered"], "2026-11-04T20:00:00Z");
}

#[test]
fn board_calls_plans_answer_in_its_own_process_and_a_second_answer_with_other_words_replaces_it() {
    let (scenario, board) = plans_board(&[("projects/a/questions/q", question(&json!({})))]);
    let target: Target = "plans.answer".parse().unwrap();
    let input = format!(r#"{{"path": "{QUESTION}", "option": "none", "words": "Neither."}}"#);
    let report = board
        .call(&target, input.as_bytes(), &Plugins::default())
        .unwrap();
    assert_eq!(report.output["answer"], "/projects/a/answers/q");
    assert_eq!(report.output["choice"], "none");
    assert_eq!(board.take_trace().work.get("started"), Some(&0));
    let file = scenario.workdir().join("projects/a/answers/q.json");
    assert!(file.exists());
    let board = board_ops::Board::open(scenario.workdir(), None).map(|mut board| {
        board.build_in(&[&Plans]);
        board
    });
    let board = board.unwrap();
    let again = board
        .call(&target, input.as_bytes(), &Plugins::default())
        .unwrap();
    assert_eq!(again.output["outcome"], "already_answered");
    let other = format!(r#"{{"path": "{QUESTION}", "option": "none", "words": "Both."}}"#);
    let replaced = board
        .call(&target, other.as_bytes(), &Plugins::default())
        .unwrap();
    assert_eq!(replaced.output.get("outcome"), None);
    let stored: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!(stored["words"], "Both.");
    assert_eq!(stored["earlier"][0]["words"], "Neither.");
    // Readers see the newest answer: repeating it is a repeat, and repeating
    // the first one is a new answer.
    let repeat = board
        .call(&target, other.as_bytes(), &Plugins::default())
        .unwrap();
    assert_eq!(repeat.output["outcome"], "already_answered");
    assert_eq!(repeat.output["words"], "Both.");
}

/// Each actor input reaches the answer's `by`, and a blank agent name
/// names nobody.
#[test]
fn every_actor_input_reaches_the_answers_by_and_a_blank_agent_is_left_out() {
    let cases = [
        (
            json!({"program": "codex", "person": "ana", "agent": "Inbox builder"}),
            json!({"program": "codex", "person": "ana", "agent": "Inbox builder"}),
        ),
        (
            json!({"person": "ana", "agent": " "}),
            json!({"person": "ana"}),
        ),
    ];
    for (given, expected) in cases {
        let host = at_now(rows("plans/question/v1", &json!({}), &[]));
        let mut input = json!({"path": QUESTION, "option": "b"});
        input
            .as_object_mut()
            .unwrap()
            .extend(given.as_object().unwrap().clone());
        answer(&host, &input).unwrap();
        let puts = host.puts.take();
        assert_eq!(puts[0][0]["record"]["by"], expected, "{given}");
    }
}

/// The rows `question_sql` returns for a question at `QUESTION` whose
/// `blocks` names a record of `kind` at `work`.
fn blocking(work: &str, kind: &str) -> Vec<Vec<Value>> {
    let mut rows = rows("plans/question/v1", &json!({"blocks": work}), &[]);
    rows[0].extend([json!(QUESTION), json!(work), json!(kind)]);
    rows
}

/// An answer to a question that blocks a change asks `changes.attach` to
/// keep the answer on that change. The twins block a task, which has no
/// list of references, and nothing, and neither calls any plugin.
#[test]
fn an_answer_to_a_question_blocking_a_change_is_attached_to_it_and_one_blocking_a_task_is_not() {
    let input = json!({"path": QUESTION, "option": "a"});
    let host = at_now(blocking("/changes/x", "changes/change/v2"));
    let output = answer(&host, &input).unwrap();
    assert_eq!(output["attached"], json!({"change": "/changes/x"}));
    assert_eq!(
        *host.calls.borrow(),
        [(
            "changes.attach".to_owned(),
            json!({"path": "/changes/x", "ref": "/projects/a/answers/q"})
        )]
    );
    for host in [
        at_now(blocking("/repos/notes/tasks/x.md", "tasks/task/v2")),
        at_now(rows("plans/question/v1", &json!({}), &[])),
    ] {
        let output = answer(&host, &input).unwrap();
        assert_eq!(output.get("attached"), None);
        assert!(host.calls.borrow().is_empty());
        assert_eq!(host.puts.borrow().len(), 1);
    }
}

/// A refused attach still records the answer, and names the code it was
/// refused with. Its twin is the admitted attach above.
#[test]
fn a_refused_attach_leaves_the_answer_recorded_and_names_the_code() {
    let mut host = at_now(blocking("/changes/x", "changes/change/v2"));
    let fields = board_model::Fields::default();
    host.call_refusal = Some(board_model::Refusal::new(
        board_model::Code::PluginNoCapability,
        "no changes plugin",
        &fields,
    ));
    let output = answer(&host, &json!({"path": QUESTION, "option": "a"})).unwrap();
    assert_eq!(
        output["attached"],
        json!({"change": "/changes/x", "refused": "board::plugin::no_capability"})
    );
    assert_eq!(output["answer"], "/projects/a/answers/q");
    assert_eq!(host.puts.borrow().len(), 1);
}

/// On a real board the question's read finds the change its `blocks`
/// names. A mounted question's `blocks` is read from its own board's root,
/// so the same change in the root board is not its work.
#[test]
fn a_question_read_finds_the_change_it_blocks_from_its_own_boards_root() {
    use crate::open::tests::{MOUNTED_QUESTION, change, mounting_board};
    let blocks = question(&json!({"blocks": "/changes/x"}));
    let (_s, board) = plans_board(&[
        ("projects/a/questions/q", blocks.clone()),
        ("changes/x", change("build")),
    ]);
    let mut host = at_now(Vec::new());
    host.board = Some(board);
    let asked = crate::question::read(&host, "answer", QUESTION).unwrap();
    let work = ("/changes/x".to_owned(), "changes/change/v2".to_owned());
    assert_eq!(asked.work, Some(work));
    let mounted = "/vendor/projects/a/questions/q";
    for (root, library, found) in [
        (vec![], vec![("changes/x", change("build"))], true),
        (vec![("changes/x", change("build"))], vec![], false),
    ] {
        let mut library = library;
        library.push((MOUNTED_QUESTION, blocks.clone()));
        let (_s, _l, board) = mounting_board(&root, &library);
        let mut host = at_now(Vec::new());
        host.board = Some(board);
        let asked = crate::question::read(&host, "answer", mounted).unwrap();
        let work = (
            "/vendor/changes/x".to_owned(),
            "changes/change/v2".to_owned(),
        );
        assert_eq!(asked.work, found.then_some(work));
    }
}

/// A question in a mounted board that blocks a change in its own board makes
/// no attach call and gets no `attached`, because `changes.attach` reads a
/// change's plan from the root board. Its twin is the same question in the
/// root board, which attaches.
#[test]
fn a_mounted_question_blocking_a_change_is_not_attached_and_its_root_twin_is() {
    for (path, work, attached) in [
        (QUESTION, "/changes/x", true),
        ("/vendor/projects/a/questions/q", "/vendor/changes/x", false),
    ] {
        let mut rows = rows("plans/question/v1", &json!({"blocks": "/changes/x"}), &[]);
        rows[0].extend([json!(QUESTION), json!(work), json!("changes/change/v2")]);
        let host = at_now(rows);
        let output = answer(&host, &json!({"path": path, "option": "a"})).unwrap();
        assert_eq!(output.get("attached").is_some(), attached, "{path}");
        assert_eq!(host.calls.borrow().len(), usize::from(attached), "{path}");
        assert_eq!(host.puts.borrow().len(), 1, "{path}");
    }
}

/// Test 13: an answer to a `plans/question/v2` is a `plans/answer/v2`, as an
/// answer to a v1 question now is, and the question is left unchanged.
#[test]
fn an_answer_to_a_v2_question_is_a_v2_answer() {
    let typed = json!({
        "$type": "plans/question/v2",
        "options": [{"id": "a", "text": "Go.", "approves": "/changes/t/plans/1"}, {"id": "b", "text": "Stay."}],
    });
    let host = at_now(rows("plans/question/v2", &typed, &[]));
    answer(&host, &json!({"path": QUESTION, "option": "a"})).unwrap();
    let puts = host.puts.take();
    assert_eq!(puts[0][0]["record"]["$type"], json!("plans/answer/v2"));
    assert_eq!(puts[0][1]["record"]["$type"], json!("plans/question/v2"));
}
