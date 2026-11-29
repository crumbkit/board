use std::time::Duration;

use board_scenario::{Item, Scenario};

use super::{Upstream, fetch_arguments, push_arguments, remote_tags, tags_listed};

fn upstream() -> Upstream {
    Upstream {
        remote: "origin".to_owned(),
        branch: "main".to_owned(),
        tracking: "refs/remotes/origin/main".to_owned(),
    }
}

#[test]
fn a_push_is_atomic_and_never_forced() {
    let arguments = push_arguments(&upstream(), "0123abc");
    assert_eq!(
        arguments,
        [
            "push",
            "--atomic",
            "--porcelain",
            "--quiet",
            "--",
            "origin",
            "0123abc:refs/heads/main"
        ]
    );
    for argument in &arguments {
        assert!(!argument.starts_with('+'), "{argument}");
        assert!(!["--force", "-f", "--force-with-lease", "--mirror"].contains(&argument.as_str()));
    }
}

#[test]
fn a_fetch_forces_only_the_remote_tracking_ref() {
    let arguments = fetch_arguments(&upstream());
    assert_eq!(
        arguments,
        [
            "-c",
            "fetch.fsckObjects=true",
            "fetch",
            "--quiet",
            "--",
            "origin",
            "+refs/heads/main:refs/remotes/origin/main"
        ]
    );
    let forced: Vec<&String> = arguments
        .iter()
        .filter(|word| word.starts_with('+'))
        .collect();
    assert_eq!(forced.len(), 1);
    let (_, destination) = forced[0].split_once(':').unwrap();
    assert!(destination.starts_with("refs/remotes/"), "{destination}");
}

#[test]
fn ls_remote_lists_each_tag_by_name_and_an_unreachable_remote_says_why() {
    let remote = Scenario::new();
    let commit = remote.commit(&[("a", "a")]);
    let line = format!("{commit}\n");
    for tag in ["v0.1.8", "v0.1.9"] {
        remote.write(&format!(".git/refs/tags/{tag}"), Item::File(&line));
    }
    let url = remote.workdir().display().to_string();
    let mut tags = remote_tags(&url, Duration::from_secs(30)).unwrap();
    tags.sort();
    assert_eq!(tags, ["v0.1.8", "v0.1.9"]);
    let missing = remote.workdir().join("missing").display().to_string();
    let error = remote_tags(&missing, Duration::from_secs(30)).unwrap_err();
    assert!(error.starts_with("git ls-remote "), "{error}");
}

#[test]
fn a_listed_ref_outside_tags_is_left_out() {
    let stdout = b"abc\trefs/tags/v1.0.0\ndef\trefs/heads/main\n";
    assert_eq!(tags_listed(stdout), ["v1.0.0"]);
}
