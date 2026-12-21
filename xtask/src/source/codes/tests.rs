use super::*;
use crate::tests::Fixture;

fn run(fixture: &Fixture) -> Check {
    check(&fixture.root()).unwrap()
}

#[test]
fn counts_a_string_literal_that_is_a_whole_board_code() {
    let text = "fn f() -> &'static str {\n    \"board::plugin::run_failed\"\n}\nconst A: &str = r\"board::ref::dangling\";\n";
    assert_eq!(literals(text), 2);
}

#[test]
fn ignores_codes_in_comments_in_longer_prose_and_other_apps() {
    let text = concat!(
        "// \"board::plugin::run_failed\"\n",
        "/// returns \"board::plugin::run_failed\"\n",
        "const HINT: &str = \"rm reports it as `board::ref::dangling`\";\n",
        "const QUOTED: &str = \"see \\\"board::ref::dangling\\\" there\";\n",
        "const OTHER: &str = \"xtask::code::literal\";\n",
        "const AREA: &str = \"board::plugin\";\n",
    );
    assert_eq!(literals(text), 0);
}

#[test]
fn stops_at_an_inline_test_module() {
    let text = "const A: &str = \"board::a::b\";\n\n#[cfg(test)]\nmod tests {\n    const B: &str = \"board::c::d\";\n}\n";
    assert_eq!(literals(text), 1);
}

#[test]
fn a_test_branch_inside_a_body_is_still_production() {
    let text = "fn f() {\n    #[cfg(test)]\n    let a = \"board::a::b\";\n}\n";
    assert_eq!(literals(text), 1);
}

#[test]
fn a_code_literal_outside_code_rs_fails_and_one_inside_passes() {
    let refused = Fixture::new();
    refused.write(
        "crates/board-ops/src/a.rs",
        "const A: &str = \"board::a::b\";\n",
    );
    let check = run(&refused);
    assert!(!check.passed());
    assert_eq!(
        check.parts,
        vec![Part::new("crates/board-ops/src/a.rs".to_owned(), 1)]
    );
    let admitted = Fixture::new();
    admitted.write("crates/board-model/src/code.rs", "A => \"board::a::b\",\n");
    assert!(run(&admitted).passed());
}

#[test]
fn test_files_are_exempt() {
    let fixture = Fixture::new();
    let literal = "const A: &str = \"board::a::b\";\n";
    fixture
        .write("crates/a/src/tests.rs", literal)
        .write("crates/a/tests/b.rs", literal)
        .write("crates/a/src/c.rs", "fn f() {}\n");
    assert!(run(&fixture).passed());
}
