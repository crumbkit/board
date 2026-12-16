//! Markdown text through a board's own plugin `md`, which writes
//! `sample/note/v1`: `board.get` gives a Markdown record's text and prose
//! and none for a JSON record, and with `dangling = True` a symbolic link
//! to nothing as a degraded row, each form of `board.put` writes the bytes it
//! names, a rendered record its schema refuses and a stale `expect` each
//! write nothing beside their admitted twins, and `board.context()` names
//! the board's root.

use super::*;

/// The board with `sample` enabled and the board's own plugin `md`, whose
/// capability `go` takes and returns any object, running `source`.
fn md(source: &str) -> Code {
    let code = Code::new();
    let enabled = code.run(&["plugin", "enable", "sample"]);
    assert_eq!(enabled.code, 0, "{}", text(&enabled.stderr));
    let record = json!({
        "$type": "board/plugin/v1",
        "summary": "Markdown text.",
        "capabilities": [{
            "name": "go",
            "description": "Go.",
            "input": {"type": "object"},
            "output": {"type": "object"},
            "read_only": false,
        }],
        "writes": ["sample/note/v1"],
    });
    code.write("plugins/md/plugin.json", &record.to_string());
    code.write("plugins/md/main.star", source);
    code
}

fn go(code: &Code, input: &Value) -> Result<Value, Value> {
    let input = input.to_string();
    code.json(&[
        "plugin",
        "run",
        "--name",
        "md",
        "--capability",
        "go",
        "--input",
        &input,
    ])
}

fn read(code: &Code, path: &str) -> String {
    std::fs::read_to_string(code.board.workdir().join(path)).unwrap()
}

const NOTE: &str = "---\n# A comment Board keeps.\nprinted: \"hi\"\n$type: sample/note/v1\n---\n# Note\n\nSome prose.\n";

#[test]
fn get_gives_a_markdown_records_text_and_prose_and_none_for_a_json_record() {
    let source = "\
def go(input):
    md = board.get('/notes/a.md')
    js = board.get('/notes/b')
    return {'text': md['text'], 'prose': md['prose'], 'printed': md['body']['printed'], 'json': [js['text'], js['prose']]}
";
    let code = md(source);
    code.write("notes/a.md", NOTE);
    code.write(
        "notes/b.json",
        r#"{"$type": "sample/note/v1", "printed": "b"}"#,
    );
    let ran = go(&code, &json!({})).unwrap();
    assert_eq!(
        ran["output"],
        json!({
            "text": NOTE,
            "prose": "# Note\n\nSome prose.\n",
            "printed": "hi",
            "json": [null, null],
        })
    );
}

/// Asked with `dangling = True`, `get` gives a symbolic link to nothing as
/// a row that says so, and a symbolic link to a record as that record. Its
/// twin, asked without `dangling`, ends the call at the same link with
/// Board's code, as `get` always did.
#[test]
fn get_with_dangling_gives_a_symlink_to_nothing_as_a_degraded_row_and_without_it_ends_the_call() {
    let source = "\
def go(input):
    dead = board.get('/notes/dead', dangling = True) if input['dangling'] else board.get('/notes/dead')
    return {'dead': dead, 'kept': board.get('/notes/kept', dangling = True)['body']}
";
    let code = md(source);
    code.write(
        "notes/b.json",
        r#"{"$type": "sample/note/v1", "printed": "b"}"#,
    );
    let notes = code.board.workdir().join("notes");
    std::os::unix::fs::symlink("gone.json", notes.join("dead.json")).unwrap();
    std::os::unix::fs::symlink("b.json", notes.join("kept.json")).unwrap();
    let refused = go(&code, &json!({"dangling": false})).expect_err("refused");
    assert_eq!(refused["code"], "board::symlink::dangling", "{refused}");
    let ran = go(&code, &json!({"dangling": true})).unwrap();
    assert_eq!(
        ran["output"],
        json!({
            "dead": {
                "path": "/notes/dead", "type": null, "repo": null,
                "degraded": "board::symlink::dangling", "body": null, "blob": null,
                "text": null, "prose": null,
            },
            "kept": {"$type": "sample/note/v1", "printed": "b"},
        })
    );
}

#[test]
fn each_form_of_put_writes_the_bytes_it_names() {
    let source = format!(
        "\
def go(input):
    board.put('/notes/text.md', text = {NOTE:?})
    board.put('/notes/both.md', {{'$type': 'sample/note/v1', 'printed': 'say \"hi\"'}}, text = '# Both\\n')
    board.put('/notes/record', {{'$type': 'sample/note/v1', 'printed': 'json'}})
    return {{}}
"
    );
    let code = md(&source);
    go(&code, &json!({})).unwrap();
    assert_eq!(read(&code, "notes/text.md"), NOTE);
    assert_eq!(
        read(&code, "notes/both.md"),
        "---\n$type: \"sample/note/v1\"\nprinted: \"say \\\"hi\\\"\"\n---\n# Both\n"
    );
    let record: Value = serde_json::from_str(&read(&code, "notes/record.json")).unwrap();
    assert_eq!(
        record,
        json!({"$type": "sample/note/v1", "printed": "json"})
    );
    let got = code.json(&["get", "/notes/both.md"]).unwrap();
    assert_eq!(got[0]["record"]["printed"], "say \"hi\"", "{got}");
}

#[test]
fn a_rendered_record_its_schema_refuses_writes_nothing_under_a_strict_put_and_its_valid_twin_writes()
 {
    let source = "\
def go(input):
    board.put('/notes/a.md', {'$type': 'sample/note/v1', 'printed': input['printed']}, text = '# A\\n', strict = True)
    return {}
";
    let code = md(source);
    let refused = go(&code, &json!({"printed": 7})).expect_err("refused");
    assert_eq!(refused["code"], "board::put::invalid", "{refused}");
    let line = &refused["fields"]["refusals"][0];
    assert_eq!(line["code"], "board::record::invalid", "{refused}");
    assert!(!code.exists("notes/a.md"));
    go(&code, &json!({"printed": "seven"})).unwrap();
    assert!(code.exists("notes/a.md"));
}

#[test]
fn text_put_against_a_stale_blob_writes_nothing_and_against_the_current_blob_writes() {
    let source = "\
def go(input):
    board.put('/notes/a.md', text = input['text'], expect = input['expect'])
    return {}
";
    let code = md(source);
    code.write("notes/a.md", NOTE);
    let stale = code.board.blob("an older text").to_string();
    let changed = NOTE.replace("Some prose.", "Changed prose.");
    let refused = go(&code, &json!({"text": changed, "expect": stale})).expect_err("refused");
    assert_eq!(refused["code"], "board::put::stale", "{refused}");
    assert_eq!(read(&code, "notes/a.md"), NOTE);
    let current = code.board.blob(NOTE).to_string();
    go(&code, &json!({"text": changed, "expect": current})).unwrap();
    assert_eq!(read(&code, "notes/a.md"), changed);
}

#[test]
fn context_names_the_root_board_c_opens() {
    let code = md("def go(input):\n    return {'root': board.context()['root']}\n");
    let ran = go(&code, &json!({})).unwrap();
    let root = std::path::PathBuf::from(ran["output"]["root"].as_str().unwrap());
    assert_eq!(
        root.canonicalize().unwrap(),
        code.board.workdir().canonicalize().unwrap()
    );
    let opened = code.json(&["-C", root.to_str().unwrap(), "get", "/plugins/md/plugin"]);
    assert!(opened.is_ok(), "{opened:?}");
}
