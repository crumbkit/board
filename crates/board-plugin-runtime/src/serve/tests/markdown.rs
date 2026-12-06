//! `board.put`'s text forms and `json.decode`'s default: each form queues
//! the batch line Board writes, and each refusal sits beside its admitted
//! twin.

use serde_json::json;

use super::*;

fn writes(source: &str) -> Vec<Value> {
    serve(source, &Limits::default()).0.expect("runs").writes
}

/// `f`, which puts `arguments` and returns nothing.
fn putting(arguments: &str) -> String {
    format!("def f(input):\n    board.put({arguments})\n    return {{}}\n")
}

#[test]
fn text_alone_queues_the_whole_file_keeping_a_comment_and_the_key_order() {
    let text = "---\n# kept\ntitle: \"Plan\"\n$type: schedules/schedule/v1\n---\n# Body\n";
    let source = putting(&format!(
        "'/schedules/a.md', text = {text:?}, expect = 'none'"
    ));
    assert_eq!(
        writes(&source),
        [json!({"path": "/schedules/a.md", "text": text, "expect": "none"})]
    );
}

#[test]
fn a_record_with_text_queues_the_record_as_frontmatter_and_the_text_after_it() {
    let source = putting(
        "'/schedules/b.md', {'summary': 'B', '$type': 'schedules/schedule/v1'}, text = '# B\\n'",
    );
    assert_eq!(
        writes(&source),
        [json!({
            "path": "/schedules/b.md",
            "text": "---\n$type: \"schedules/schedule/v1\"\nsummary: \"B\"\n---\n# B\n",
        })]
    );
}

#[test]
fn text_on_a_path_not_ending_md_is_refused_and_the_same_text_at_an_md_path_queues() {
    let text = "---\\n$type: schedules/schedule/v1\\n---\\n";
    let refused = putting(&format!("'/schedules/a', text = '{text}'"));
    assert_eq!(code(&refused), "board::plugin::run_failed");
    let admitted = putting(&format!("'/schedules/a.md', text = '{text}'"));
    assert_eq!(writes(&admitted).len(), 1);
}

#[test]
fn a_put_with_neither_record_nor_text_is_refused_and_one_with_a_record_queues() {
    assert_eq!(
        code(&putting("'/schedules/a'")),
        "board::plugin::run_failed"
    );
    let admitted = putting("'/schedules/a', {'$type': 'schedules/schedule/v1'}");
    assert_eq!(writes(&admitted).len(), 1);
}

#[test]
fn text_whose_frontmatter_does_not_parse_ends_the_run_and_its_fixed_twin_queues() {
    let broken = putting("'/schedules/a.md', text = '---\\n$type: [\\n---\\n'");
    let (ended, _) = serve(&broken, &Limits::default());
    let ended = ended.expect_err("refused");
    assert_eq!(ended.code(), "board::frontmatter::parse");
    assert_eq!(ended.line(), Some(2));
    let fixed = putting("'/schedules/a.md', text = '---\\n$type: schedules/schedule/v1\\n---\\n'");
    assert_eq!(writes(&fixed).len(), 1);
}

#[test]
fn text_of_an_undeclared_type_is_refused_and_text_of_a_declared_one_queues() {
    let undeclared = putting("'/schedules/a.md', text = '---\\n$type: tasks/task/v3\\n---\\n'");
    assert_eq!(code(&undeclared), "board::plugin::undeclared_write");
    let both = putting("'/schedules/a.md', {'$type': 'tasks/task/v3'}, text = ''");
    assert_eq!(code(&both), "board::plugin::undeclared_write");
    let declared = putting("'/schedules/a.md', {'$type': 'schedules/schedule/v1'}, text = ''");
    assert_eq!(writes(&declared).len(), 1);
}

#[test]
fn untyped_text_outside_the_plugins_data_folder_is_refused_and_inside_it_queues() {
    let outside = putting("'/schedules/notes.md', text = '# Notes\\n'");
    assert_eq!(code(&outside), "board::plugin::undeclared_write");
    let inside = putting("'/plugins/schedules/data/notes.md', text = '# Notes\\n'");
    assert_eq!(
        writes(&inside),
        [json!({"path": "/plugins/schedules/data/notes.md", "text": "# Notes\n"})]
    );
}

#[test]
fn json_decode_returns_its_default_for_text_that_is_not_json_and_the_value_for_json() {
    let source = r#"
def f(input):
    return {
        'bad': json.decode('{', default = None),
        'deep': json.decode('[' * 200 + ']' * 200, default = 'deep'),
        'good': json.decode('{"a": [1, 2.5, null, true]}'),
        'good_with_default': json.decode('[1]', default = None),
        'positional': json.decode('x', 7),
        'encoded': json.encode({'a': [1, None]}),
    }
"#;
    assert_eq!(
        output(source),
        json!({
            "bad": null,
            "deep": "deep",
            "good": {"a": [1, 2.5, null, true]},
            "good_with_default": [1],
            "positional": 7,
            "encoded": "{\"a\":[1,null]}",
        })
    );
    let without = "def f(input):\n    return json.decode('{')\n";
    assert_eq!(code(without), "board::plugin::run_failed");
}
