use super::*;
use crate::tests::Fixture;

#[test]
fn an_indented_cfg_test_or_cfg_not_test_is_a_branch() {
    let text = "fn f() {\n    #[cfg(test)]\n    count();\n    #[cfg(not(test))]\n    skip();\n}\n";
    assert_eq!(test_branches(text), 2);
}

#[test]
fn a_cfg_whose_predicate_names_test_among_others_is_a_branch() {
    let text = "impl A {\n    #[cfg(all(test, unix))]\n    fn f() {}\n}\n";
    assert_eq!(test_branches(text), 1);
}

#[test]
fn a_column_zero_seam_and_a_cfg_attr_are_not_branches() {
    let text = "#[cfg(test)]\npub(crate) fn at() {}\n#[cfg(not(test))]\n#[inline(always)]\npub(crate) fn at() {}\nfn f() {\n    #[cfg_attr(test, derive(Debug))]\n    struct S;\n    #[cfg(unix)]\n    g();\n    #[cfg(feature = \"testing\")]\n    h();\n}\n";
    assert_eq!(test_branches(text), 0);
}

#[test]
fn reading_stops_at_the_inline_test_module() {
    let text = "fn f() {}\n\n#[cfg(test)]\nmod tests {\n    #[cfg(test)]\n    fn g() {}\n}\n";
    assert_eq!(test_branches(text), 0);
    let declared = "#[cfg(test)]\nmod tests;\nfn f() {\n    #[cfg(test)]\n    g();\n}\n";
    assert_eq!(test_branches(declared), 1);
}

fn run(fixture: &Fixture, count: usize) -> Check {
    check(&fixture.root(), count).unwrap()
}

#[test]
fn the_test_branch_count_must_match_exactly_and_names_each_file() {
    let fixture = Fixture::new();
    fixture.write("src/a.rs", "fn f() {\n    #[cfg(test)]\n    g();\n}\n");
    let branches = run(&fixture, 1);
    assert!(branches.passed());
    assert_eq!(branches.parts, [Part::new("src/a.rs".to_owned(), 1)]);
    assert!(!run(&fixture, 0).passed());
    assert!(!run(&fixture, 2).passed());
}

#[test]
fn test_files_are_exempt_from_the_test_branch_count() {
    let fixture = Fixture::new();
    let branch = "fn f() {\n    #[cfg(test)]\n    g();\n}\n";
    fixture
        .write("src/a/tests.rs", branch)
        .write("crates/b/tests/c.rs", branch)
        .write("vendor/d/src/lib.rs", branch);
    assert!(run(&fixture, 0).passed());
}
