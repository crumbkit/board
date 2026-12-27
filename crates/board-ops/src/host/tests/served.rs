//! Starlark code reads a foreign ref through `board.get` with how the ref
//! reads now, and any other record with no such reading. It reads a folder
//! and a symbolic link to nothing as degraded rows only when it asks to,
//! and a path that holds nothing as None.

use super::*;
use crate::{Offered, Shipped, run_shipped};

/// Code that reads the foreign ref at `/foreign/p` and the note at
/// `/notes/a`, and counts those read with a foreign reading.
static READER: Shipped = Shipped {
    plugin: "fixture",
    source: "\
def due(input):
    ref = board.get('/foreign/p')
    note = board.get('/notes/a')
    return {
        'count': len([r for r in [ref, note] if 'foreign' in r]),
        'ref': [ref['type'], sorted(ref['foreign'].keys())],
        'note': [note['type'], 'foreign' in note],
    }
",
    modules: &[],
    summary: "Reads a foreign ref and a note.",
    capabilities: &["due"],
    types: &[],
    programs: &[],
};

#[test]
fn starlark_reads_a_foreign_ref_with_its_reading_and_another_record_without_one() {
    let scenario = board(&[("fixture", true)], &["fixture"], Holds::Same);
    let reference = json!({
        "$type": "board/foreign/v1",
        "target": "board://~05h8xgjwbwbkphmq0aqfj1kzy8/projects/p",
        "blob": "0123456789abcdef0123456789abcdef01234567",
        "seen": "2026-12-05T10:00:00Z",
    });
    let note = json!({"$type": "lr/note/v1", "title": "A note"});
    scenario
        .write("foreign/p.json", Item::File(&reference.to_string()))
        .write("notes/a.json", Item::File(&note.to_string()));
    let mut board = open(&scenario);
    board.build_in(built(vec![answering(
        "fixture",
        Box::new(|host| run_shipped(host, &READER, ("due", &json!({})), Offered::default())),
    )]));
    let output = call_base(&board, &Plugins::default()).unwrap().output;
    assert_eq!(
        output,
        json!({
            "count": 1,
            "ref": ["board/foreign/v1", ["at", "now", "state"]],
            "note": ["lr/note/v1", false],
        })
    );
}

/// Code that reads a folder, a path that holds nothing and a symbolic link
/// to nothing, each as `board.get` reads it by default and as it reads it
/// when asked to answer for that kind of path; with `plain` in its input,
/// it reads the link by default alone.
static ODD_PATHS: Shipped = Shipped {
    plugin: "fixture",
    source: "\
def due(input):
    if input.get('plain'):
        return {'count': 0, 'link': board.get('/notes/d.md')}
    return {
        'count': 0,
        'folder': [board.get('/notes/f'), board.get('/notes/f', folder = True)['degraded']],
        'nothing': [board.get('/notes/none'), board.get('/notes/none', folder = True, dangling = True)],
        'link': board.get('/notes/d.md', dangling = True)['degraded'],
    }
",
    modules: &[],
    summary: "Reads a folder, nothing and a link to nothing.",
    capabilities: &["due"],
    types: &[],
    programs: &[],
};

/// The board enabling the fixture, with a folder at `/notes/f` and a
/// symbolic link to nothing at `/notes/d.md`, that runs `ODD_PATHS` with
/// `input`.
fn reading_odd_paths(scenario: &Scenario, input: Value) -> Result<CallReport, CallFailed> {
    scenario
        .write("notes/f/a.md", Item::File("A.\n"))
        .write("notes/d.md", Item::Symlink("gone.md"));
    let mut board = open(scenario);
    board.build_in(built(vec![answering(
        "fixture",
        Box::new(move |host| run_shipped(host, &ODD_PATHS, ("due", &input), Offered::default())),
    )]));
    call_base(&board, &Plugins::default())
}

#[test]
fn starlark_reads_a_folder_or_a_link_to_nothing_as_degraded_only_when_asked_and_nothing_as_none() {
    let scenario = board(&[("fixture", true)], &["fixture"], Holds::Same);
    let output = reading_odd_paths(&scenario, json!({})).unwrap().output;
    assert_eq!(
        output,
        json!({
            "count": 0,
            "folder": [null, "board::record::not_a_record"],
            "nothing": [null, null],
            "link": "board::symlink::dangling",
        })
    );
}

#[test]
fn starlark_reading_a_link_to_nothing_without_asking_ends_the_call() {
    let scenario = board(&[("fixture", true)], &["fixture"], Holds::Same);
    let failed = reading_odd_paths(&scenario, json!({"plain": true})).unwrap_err();
    let message = failed.refusal().message;
    assert!(
        message.starts_with("/notes/d.md is a symlink to \"gone.md\", which names nothing"),
        "{message}"
    );
}
