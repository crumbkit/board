use board_model::ObjectId;

use super::{Upstream, fetch_arguments, push_arguments};

fn upstream() -> Upstream {
    Upstream {
        remote: "origin".to_owned(),
        branch: "main".to_owned(),
        tracking: "refs/remotes/origin/main".to_owned(),
    }
}

#[test]
fn a_push_is_atomic_leased_and_never_pushes_tags_or_submodules() {
    let expected = ObjectId::from_hex("1111111111111111111111111111111111111111").unwrap();
    let with_expected = push_arguments(&upstream(), "0123abc", Some(expected));
    assert_eq!(
        with_expected,
        [
            "-c",
            "push.followTags=false",
            "-c",
            "push.recurseSubmodules=no",
            "push",
            "--atomic",
            "--porcelain",
            "--quiet",
            "--no-follow-tags",
            "--no-recurse-submodules",
            "--force-with-lease=refs/heads/main:1111111111111111111111111111111111111111",
            "--",
            "origin",
            "0123abc:refs/heads/main",
        ]
    );
    let initial = push_arguments(&upstream(), "0123abc", None);
    assert_eq!(
        initial,
        [
            "-c",
            "push.followTags=false",
            "-c",
            "push.recurseSubmodules=no",
            "push",
            "--atomic",
            "--porcelain",
            "--quiet",
            "--no-follow-tags",
            "--no-recurse-submodules",
            "--force-with-lease=refs/heads/main:",
            "--",
            "origin",
            "0123abc:refs/heads/main",
        ]
    );
    for arguments in [&with_expected, &initial] {
        for argument in arguments {
            assert!(!argument.starts_with('+'), "{argument}");
            assert!(
                !["--force", "-f", "--force-with-lease", "--mirror"].contains(&argument.as_str()),
                "{argument}"
            );
        }
    }
}

/// The `-c` settings git is given before the `fetch` subcommand.
fn settings(arguments: &[String]) -> Vec<&str> {
    let fetch = arguments.iter().position(|word| word == "fetch").unwrap();
    arguments[..fetch]
        .chunks(2)
        .map(|pair| {
            assert_eq!(pair[0], "-c", "{arguments:?}");
            pair[1].as_str()
        })
        .collect()
}

/// Board reads only branches and remote-tracking refs, so git's check
/// after the fetch stops only at those; every other namespace, such as
/// another tool's `refs/t3`, is hidden from it.
#[test]
fn a_fetch_hides_refs_board_does_not_read() {
    let arguments = fetch_arguments(&upstream());
    let hidden: Vec<&str> = settings(&arguments)
        .into_iter()
        .filter_map(|setting| setting.strip_prefix("fetch.hideRefs="))
        .collect();
    assert_eq!(hidden, ["refs", "!refs/heads", "!refs/remotes"]);
}
