//! Board converts a run's value to JSON only in src/budget/json.rs, which
//! measures the value first, so no builtin can convert a value that is
//! nested too deep or too large as JSON without the run's limits.

/// Each Rust source file under `dir`, with its path.
fn sources(dir: &std::path::Path, found: &mut Vec<(std::path::PathBuf, String)>) {
    for entry in std::fs::read_dir(dir).expect("the source folder reads") {
        let path = entry.expect("the entry reads").path();
        if path.is_dir() {
            sources(&path, found);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            let text = std::fs::read_to_string(&path).expect("the source reads");
            found.push((path, text));
        }
    }
}

#[test]
fn only_the_budget_converts_a_value_to_json_so_every_conversion_is_measured_first() {
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut found = Vec::new();
    sources(&src, &mut found);
    let converting: Vec<_> = found
        .iter()
        .filter(|(_, text)| text.contains(".to_json()") || text.contains(".to_json_value()"))
        .map(|(path, _)| path.strip_prefix(&src).expect("under src").to_owned())
        .collect();
    assert_eq!(converting, vec![std::path::PathBuf::from("budget/json.rs")]);
}
