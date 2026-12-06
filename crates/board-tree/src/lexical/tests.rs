use std::path::{Path, PathBuf};

use super::lexical;

fn clean(path: &str) -> PathBuf {
    lexical(Path::new(path))
}

#[test]
fn each_dot_is_left_out_and_each_dot_dot_takes_out_the_name_before_it() {
    assert_eq!(clean("/a/./b/../c"), Path::new("/a/c"));
    assert_eq!(clean("a/b/../../c/."), Path::new("c"));
}

#[test]
fn a_dot_dot_at_the_root_of_an_absolute_path_is_left_out() {
    assert_eq!(clean("/../a"), Path::new("/a"));
    assert_eq!(clean("/a/../../b"), Path::new("/b"));
}

#[test]
fn a_dot_dot_above_the_start_of_a_relative_path_is_kept() {
    assert_eq!(clean("../a"), Path::new("../a"));
    assert_eq!(clean("a/../../b"), Path::new("../b"));
    assert_eq!(clean("../../a/.."), Path::new("../.."));
}

#[test]
fn a_path_with_nothing_to_take_out_is_unchanged() {
    assert_eq!(clean("/a/b"), Path::new("/a/b"));
    assert_eq!(clean("a/b"), Path::new("a/b"));
}
