use super::*;

#[test]
fn numstat_names_each_path_a_rename_by_its_target_and_binary_files_by_their_dashes() {
    let numstat = "1\t0\ta.txt\0-\t-\timage.png\0\n0\t0\t\0old.txt\0new.txt\0";
    assert_eq!(
        changed(numstat),
        [
            ("a.txt".to_owned(), false),
            ("image.png".to_owned(), true),
            ("new.txt".to_owned(), false)
        ]
    );
}

#[test]
fn headers_keep_the_lines_not_skipped_with_their_continuations() {
    let commit = "tree t\nparent p\nauthor a\ncommitter c\nencoding x\nmergetag object o\n \
                  tag v1\n\nThe message\n";
    assert_eq!(
        headers(commit, &["tree", "parent", "author", "committer"]),
        "encoding x\nmergetag object o\n tag v1\n"
    );
    assert_eq!(headers("tree t\n\nmessage\n", &["tree"]), "");
}

#[test]
fn headers_keep_a_carriage_return_before_a_line_feed_as_git_sends_it() {
    let commit = "tree t\nencoding x\r\nmergetag a\r\n b\r\n\nThe message\n";
    assert_eq!(
        headers(commit, &["tree"]),
        "encoding x\r\nmergetag a\r\n b\r\n"
    );
    assert_eq!(headers("tree t\nencoding x\n", &["tree"]), "encoding x\n");
}

#[test]
fn only_the_nine_font_and_image_extensions_are_skipped_whatever_their_case() {
    for path in [
        "a.woff2",
        "a.woff",
        "a.ttf",
        "a.otf",
        "a.png",
        "a.jpg",
        "a.gif",
        "a.ico",
        "a.webp",
        "fonts/Body.WOFF2",
        "img/Logo.PNG",
        "x.y.JpG",
    ] {
        assert!(is_font_or_image(path), "{path} should be skipped");
    }
    for path in [
        "fixture.sqlite",
        "doc.pdf",
        "a.zip",
        "a.jpeg",
        "a.svg",
        "png",
        "a.png.bin",
        "woff2",
        "dir.png/file",
        ".png",
    ] {
        assert!(!is_font_or_image(path), "{path} should be scanned");
    }
}
