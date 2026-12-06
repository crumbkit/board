//! Starlark code reads a file its board's `types` type through
//! `board.records` and `board.get` as any record, `$type` and all.

use super::*;
use crate::{Offered, Shipped, run_shipped};

/// Code that reads each record of the fixture's type and the one at
/// `/docs/a.md`.
static READER: Shipped = Shipped {
    plugin: "fixture",
    source: "\
def due(input):
    rows = board.records(type = 'fixture/item/v1')
    one = board.get('/docs/a.md')
    return {
        'count': len(rows),
        'paths': [r['path'] for r in rows],
        'types': [r['body']['$type'] for r in rows],
        'title': one['body']['title'],
        'type': one['type'],
    }
",
    modules: &[],
    summary: "Reads typed files.",
    capabilities: &["due"],
    types: &[],
    programs: &[],
};

#[test]
fn starlark_reads_a_typed_file_as_a_record_with_its_type_and_not_its_untyped_twin() {
    let scenario = board(&[("fixture", true)], &["fixture"], Holds::Same);
    let config = json!({
        "$type": "board/config/v1",
        "plugins": ["fixture"],
        "types": [{"paths": ["docs/*.md"], "type": "fixture/item/v1"}],
    });
    let text = "---\ntitle: Use SQLite\n---\n# Use SQLite\n";
    scenario
        .write(".board/board.json", Item::File(&config.to_string()))
        .write("docs/a.md", Item::File(text))
        .write("notes/a.md", Item::File(text));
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
            "paths": ["/docs/a.md"],
            "types": ["fixture/item/v1"],
            "title": "Use SQLite",
            "type": "fixture/item/v1",
        })
    );
}
