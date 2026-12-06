//! board-model's GLOB gives `SQLite`'s answer for each pattern and path,
//! which `SQLite` itself reports. The tests live here because only
//! board-index may depend on rusqlite.

use std::collections::BTreeSet;

use board_model::glob;
use rusqlite::Connection;

/// `text` as an SQL string literal.
fn literal(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

/// The rows `sql` gives, each column read as text or as an integer.
fn rows(sql: &str) -> Vec<Vec<rusqlite::types::Value>> {
    let connection = Connection::open_in_memory().unwrap();
    let mut statement = connection.prepare(sql).unwrap();
    let columns = statement.column_count();
    statement
        .query_map([], |row| (0..columns).map(|at| row.get(at)).collect())
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

const PATTERNS: [&str; 34] = [
    "",
    "*",
    "**",
    "?",
    "a",
    "a*",
    "*a",
    "*a*",
    "a?c",
    "a*c",
    "a**c",
    "*?",
    "?*",
    "*?*c",
    "[ab]x",
    "[^ab]x",
    "[a-c]x",
    "[c-a]x",
    "[-a]x",
    "[a-]x",
    "[]]x",
    "[^]]x",
    "[]a]x",
    "[x",
    "*[x",
    "a*[bc]",
    "*[b]*",
    "a[*]c",
    "a[?]c",
    "src/*.rs",
    "src/*/f?.rs",
    "*/d0[0-1]/f09[^0-8].txt",
    "é*",
    "*ü?",
];

const TEXTS: [&str; 24] = [
    "",
    "a",
    "ab",
    "abc",
    "ac",
    "abbc",
    "ax",
    "bx",
    "cx",
    "dx",
    "-x",
    "]x",
    "[x",
    "a*c",
    "a?c",
    "src/a.rs",
    "src/b/f1.rs",
    "src/b/c/f1.rs",
    "x/d01/f099.txt",
    "x/d02/f099.txt",
    "x/d00/f098.txt",
    "éa",
    "aüb",
    "aü",
];

#[test]
fn the_rust_glob_answers_as_sqlite_does_for_every_pattern_and_path() {
    let pairs: Vec<(&str, &str)> = (PATTERNS.iter())
        .flat_map(|pattern| TEXTS.iter().map(move |text| (*pattern, *text)))
        .collect();
    let values: Vec<String> = (pairs.iter())
        .map(|(pattern, text)| format!("({}, {})", literal(pattern), literal(text)))
        .collect();
    let sql = format!(
        "SELECT column2 GLOB column1 FROM (VALUES {})",
        values.join(", ")
    );
    let rows = rows(&sql);
    assert_eq!(rows.len(), pairs.len());
    for ((pattern, text), row) in pairs.iter().zip(rows) {
        let sqlite = row[0] == rusqlite::types::Value::Integer(1);
        assert_eq!(glob(pattern, text), sqlite, "{text:?} GLOB {pattern:?}");
    }
}

/// Every string of at most `length` characters drawn from `alphabet`.
fn strings(alphabet: &[char], length: usize) -> Vec<String> {
    let mut all = vec![String::new()];
    let mut last = vec![String::new()];
    for _ in 0..length {
        last = (last.iter())
            .flat_map(|stem| alphabet.iter().map(move |c| format!("{stem}{c}")))
            .collect();
        all.extend(last.iter().cloned());
    }
    all
}

#[test]
fn the_rust_glob_answers_as_sqlite_does_for_every_short_pattern_and_path() {
    let patterns = strings(&['a', 'b', '*', '?', '[', ']', '^', '-'], 4);
    let texts = strings(&['a', 'b', ']', '-', '^'], 3);
    let table = |each: &[String]| {
        let rows: Vec<String> = each
            .iter()
            .map(|text| format!("({})", literal(text)))
            .collect();
        rows.join(", ")
    };
    // Only the matching pairs come back.
    let sql = format!(
        "SELECT p.column1, t.column1 FROM (VALUES {}) p, (VALUES {}) t \
         WHERE t.column1 GLOB p.column1",
        table(&patterns),
        table(&texts)
    );
    let sqlite: BTreeSet<(String, String)> = (rows(&sql).into_iter())
        .map(|row| match <[rusqlite::types::Value; 2]>::try_from(row) {
            Ok(
                [
                    rusqlite::types::Value::Text(pattern),
                    rusqlite::types::Value::Text(text),
                ],
            ) => (pattern, text),
            row => panic!("{row:?}"),
        })
        .collect();
    let rust: BTreeSet<(String, String)> = (patterns.iter())
        .flat_map(|pattern| texts.iter().map(move |text| (pattern, text)))
        .filter(|(pattern, text)| glob(pattern, text))
        .map(|(pattern, text)| (pattern.clone(), text.clone()))
        .collect();
    assert!(!sqlite.is_empty());
    let only_sqlite: Vec<_> = sqlite.difference(&rust).take(10).collect();
    let only_rust: Vec<_> = rust.difference(&sqlite).take(10).collect();
    assert!(
        only_sqlite.is_empty() && only_rust.is_empty(),
        "(pattern, path) pairs SQLite matches and Rust does not: {only_sqlite:?}; \
         that Rust matches and SQLite does not: {only_rust:?}"
    );
}
