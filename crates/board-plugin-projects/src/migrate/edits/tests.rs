use super::*;

#[test]
fn a_path_that_is_no_board_path_is_refused_and_its_board_path_twin_is_parsed() {
    let good = "/tasks/a.md".to_owned();
    let bad = "tasks a".to_owned();
    let paths = parsed(&[&good]).unwrap();
    assert_eq!(paths[0].to_string(), "/tasks/a.md");
    let refused = parsed(&[&good, &bad]).unwrap_err();
    assert_eq!(refused.code, "projects::migrate::path");
}

#[test]
fn markdown_with_no_frontmatter_block_is_refused_and_its_twin_is_rewritten() {
    let values = [("parent", None)];
    let edited = markdown(
        "/tasks/a.md",
        "---\ntitle: A\nparent: /x\n---\nBody\n",
        &values,
    )
    .unwrap();
    assert_eq!(edited, "---\ntitle: A\n---\nBody\n");
    let refused = markdown("/tasks/a.md", "Body\n", &values).unwrap_err();
    assert_eq!(refused.code, "projects::migrate::path");
}
