use super::{Upstream, fetch_arguments, push_arguments};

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
            "-c",
            "maintenance.auto=false",
            "-c",
            "fetch.hideRefs=refs",
            "-c",
            "fetch.hideRefs=!refs/heads",
            "-c",
            "fetch.hideRefs=!refs/remotes",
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

/// git's own auto-maintenance would start inside the process group Board
/// kills when git exits; Board starts it itself after the fetch.
#[test]
fn a_fetch_turns_off_gits_own_auto_maintenance() {
    let arguments = fetch_arguments(&upstream());
    assert!(
        settings(&arguments).contains(&"maintenance.auto=false"),
        "{arguments:?}"
    );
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
