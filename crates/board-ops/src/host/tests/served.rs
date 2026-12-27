//! Starlark code reads a foreign ref through `board.get` with how the ref
//! reads now, and any other record with no such reading.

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
