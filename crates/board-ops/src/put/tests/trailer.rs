//! A board marked with a plugin's starlark code gives each commit a
//! `Board-Plugin:` trailer, after any `Board-Bulk:` trailer, and an
//! unmarked board gives none.

use super::*;
use crate::PluginTrailer;

fn code() -> PluginTrailer {
    PluginTrailer {
        name: "schedules".parse().unwrap(),
        blob: ObjectId::from_hex("0123456789abcdef0123456789abcdef01234567").unwrap(),
    }
}

const LINE: &str = "Board-Plugin: schedules@0123456789abcdef0123456789abcdef01234567";

#[test]
fn a_put_by_a_plugins_starlark_code_commits_with_its_trailer_and_a_plain_put_commits_without_one() {
    let scenario = committing();
    let mut traced = open(&scenario);
    traced.mark_traced(code());
    (traced.put(&path("/tasks/a"), Expect::Absent, task("").as_bytes())).unwrap();
    assert_eq!(
        scenario.head().unwrap().message,
        format!("board put /tasks/a\n\n{LINE}")
    );
    put(&scenario, "/tasks/b", Expect::Absent, &task("")).unwrap();
    assert_eq!(scenario.head().unwrap().message, "board put /tasks/b");
}

#[test]
fn the_trailer_joins_a_bulk_trailer_in_one_block_and_is_never_given_twice() {
    let bulk = crate::Bulk::new("migrate flows").unwrap();
    let marked = code().mark(&bulk.mark("board put --batch (1 records)"));
    assert_eq!(
        marked,
        format!("board put --batch (1 records)\n\nBoard-Bulk: migrate flows\n{LINE}")
    );
    assert_eq!(code().mark(&marked), marked);
    assert_eq!(code().mark("m"), format!("m\n\n{LINE}"));
    let scenario = committing();
    let mut both = open(&scenario);
    both.mark_bulk(bulk);
    both.mark_traced(code());
    (both.put(&path("/tasks/a"), Expect::Absent, task("").as_bytes())).unwrap();
    assert_eq!(
        scenario.head().unwrap().message,
        format!("board put /tasks/a\n\nBoard-Bulk: migrate flows\n{LINE}")
    );
}
