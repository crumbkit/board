//! Lookups through a board's own plugin `look`: `board.records(paths = ...)`
//! gives the records at those paths alone, in one query, and
//! `board.get(path, folder = True)` tells a folder from nothing, each beside
//! its twin without the keyword.

use super::*;

/// The board with `sample` enabled and the board's own plugin `look`,
/// whose capability `go` takes and returns any object, running `source`,
/// with three notes and a folder.
fn look(source: &str) -> Code {
    let code = Code::new();
    let enabled = code.run(&["plugin", "enable", "sample"]);
    assert_eq!(enabled.code, 0, "{}", text(&enabled.stderr));
    let record = json!({
        "$type": "board/plugin/v1",
        "summary": "Lookups.",
        "capabilities": [{
            "name": "go",
            "description": "Go.",
            "input": {"type": "object"},
            "output": {"type": "object"},
            "read_only": true,
        }],
    });
    code.write("plugins/look/plugin.json", &record.to_string());
    code.write("plugins/look/main.star", source);
    for name in ["a", "b", "c"] {
        let note = json!({"$type": "sample/note/v1", "printed": name});
        code.write(&format!("notes/{name}.json"), &note.to_string());
    }
    code.write(
        "notes/deep/d.json",
        r#"{"$type": "sample/note/v1", "printed": "d"}"#,
    );
    code
}

fn go(code: &Code, input: &Value) -> Value {
    let input = input.to_string();
    let ran = code.json(&[
        "plugin",
        "run",
        "--name",
        "look",
        "--capability",
        "go",
        "--input",
        &input,
    ]);
    ran.unwrap()["output"].clone()
}

/// `paths` selects the records at exactly those paths, a path that holds
/// none or is no logical path selecting nothing, and narrows `type` as
/// `glob` does. Its twin without `paths` gives every note.
#[test]
fn records_with_paths_gives_the_records_at_those_paths_alone() {
    let source = "\
def go(input):
    rows = board.records(type = 'sample/note/v1', paths = input['paths']) if 'paths' in input else board.records(type = 'sample/note/v1')
    return {'paths': [row['path'] for row in rows]}
";
    let code = look(source);
    let picked = json!({"paths": ["/notes/c", "/notes/a", "/notes/gone", "notes/b", "/notes/a"]});
    assert_eq!(
        go(&code, &picked),
        json!({"paths": ["/notes/a", "/notes/c"]})
    );
    assert_eq!(go(&code, &json!({"paths": []})), json!({"paths": []}));
    assert_eq!(
        go(&code, &json!({})),
        json!({"paths": ["/notes/a", "/notes/b", "/notes/c", "/notes/deep/d"]})
    );
}

/// With `folder = True`, a folder is a row that says so, and a path that
/// holds nothing is still None. Its twin without `folder` gives None for
/// the folder, as `get` always did. A record is the same either way.
#[test]
fn get_with_folder_gives_a_folder_as_a_row_and_without_it_none() {
    let source = "\
def go(input):
    folder = input['folder']
    return {path: board.get(path, folder = folder) for path in ['/notes/deep', '/notes/gone', '/notes/a']}
";
    let code = look(source);
    let row = |path: &str| {
        json!({
            "path": path, "type": null, "repo": null,
            "degraded": "board::record::not_a_record", "body": null, "blob": null,
            "text": null, "prose": null, "board": null,
        })
    };
    let mut with = go(&code, &json!({"folder": true}));
    assert_eq!(with["/notes/deep"], row("/notes/deep"), "{with}");
    assert_eq!(with["/notes/gone"], Value::Null, "{with}");
    assert_eq!(with["/notes/a"]["body"]["printed"], "a", "{with}");
    let without = go(&code, &json!({"folder": false}));
    assert_eq!(without["/notes/deep"], Value::Null, "{without}");
    assert_eq!(without["/notes/gone"], Value::Null, "{without}");
    // Only a call with `folder` says which other board holds the path.
    let board = with["/notes/a"].as_object_mut().unwrap().remove("board");
    assert_eq!(board, Some(Value::Null), "{with}");
    assert_eq!(without["/notes/a"], with["/notes/a"], "{without}");
}
