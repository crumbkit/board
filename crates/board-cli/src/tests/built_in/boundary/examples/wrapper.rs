//! The example gh wrapper with the repository gh itself resolves, remote
//! push URLs and ssh host aliases, every GitHub URL spelling gh reads,
//! base64 content, commands that are not gh's own, text gh copies or
//! uploads itself, and its temporary files.

use super::*;

/// The wrapper's run of `arguments`, which must be refused for
/// `github:octo/widgets` before gh runs.
fn refused_for_octo(machine: &Machine, arguments: &[&str], stdin: &str) {
    let ran = machine.run(GH, arguments, stdin);
    assert_eq!(ran.status.code(), Some(1), "{arguments:?}: {ran:?}");
    let said = text(&ran.stderr);
    assert!(
        said.contains("github:octo/widgets"),
        "{arguments:?}: {said}"
    );
    assert_eq!(machine.gh_argv(), None, "{arguments:?}");
}

/// The wrapper's run of `arguments`, which must be refused before gh
/// runs, saying `says`.
fn refused_saying(machine: &Machine, arguments: &[&str], stdin: &str, says: &str) {
    let ran = machine.run(GH, arguments, stdin);
    assert_eq!(ran.status.code(), Some(1), "{arguments:?}: {ran:?}");
    assert!(text(&ran.stderr).contains(says), "{arguments:?}: {ran:?}");
    assert_eq!(machine.gh_argv(), None, "{arguments:?}");
}

/// The wrapper's run of `arguments`, which must reach gh unchanged, with
/// `stdin` handed on.
fn passed(machine: &Machine, arguments: &[&str], stdin: &str) {
    let ran = machine.run(GH, arguments, stdin);
    assert_eq!(ran.status.code(), Some(0), "{arguments:?}: {ran:?}");
    assert_eq!(machine.gh_argv().unwrap(), arguments);
    assert_eq!(machine.gh_stdin(), stdin, "{arguments:?}");
}

const COMMENT: [&str; 5] = ["pr", "comment", "7", "--body", "acme-123"];

#[test]
fn a_write_is_checked_against_the_repository_gh_set_default_chose_and_a_base_default_passes() {
    let machine = Machine::new();
    machine.git(&["remote", "set-url", "origin", PERSONAL]);
    machine.git(&["config", "remote.origin.gh-resolved", "octo/widgets"]);
    refused_for_octo(&machine, &COMMENT, "");
    machine.git(&["config", "remote.origin.gh-resolved", "base"]);
    passed(&machine, &COMMENT, "");
}

#[test]
fn a_write_is_checked_against_a_remotes_push_url_and_one_pushing_to_an_uncovered_repository_passes()
{
    let machine = Machine::new();
    machine.git(&["remote", "set-url", "origin", "/srv/mirror/widgets.git"]);
    machine.git(&["remote", "set-url", "--push", "origin", GITHUB]);
    machine.git(&["remote", "add", "personal", PERSONAL]);
    refused_for_octo(&machine, &COMMENT, "");
    machine.git(&[
        "remote",
        "set-url",
        "--push",
        "origin",
        "https://github.com/someone/other.git",
    ]);
    passed(&machine, &COMMENT, "");
}

#[test]
fn a_write_is_checked_against_a_remote_behind_an_ssh_alias_and_one_for_another_host_passes() {
    let machine = Machine::new();
    machine.git(&["remote", "set-url", "origin", "work:octo/widgets.git"]);
    let arguments = [
        "pr",
        "comment",
        "7",
        "--repo",
        "someone/personal",
        "--body",
        "acme-123",
    ];
    machine.ssh_maps("work", "github.com");
    refused_for_octo(&machine, &arguments, "");
    machine.ssh_fails(true);
    refused_saying(
        &machine,
        &arguments,
        "",
        "cannot tell which GitHub repository",
    );
    machine.ssh_fails(false);
    machine.ssh_maps("work", "gitlab.example");
    passed(&machine, &arguments, "");
}

#[test]
fn when_gh_cannot_say_where_a_checkouts_calls_go_a_write_naming_no_repository_is_refused_and_one_naming_one_runs()
 {
    let machine = Machine::new();
    machine.git(&["remote", "set-url", "origin", "/srv/mirror/widgets.git"]);
    let arguments = ["pr", "comment", "7", "--body", "fine"];
    refused_saying(
        &machine,
        &arguments,
        "",
        "cannot tell which GitHub repository",
    );
    passed(
        &machine,
        &["pr", "comment", "7", "-R", "octo/widgets", "--body", "fine"],
        "",
    );
}

#[test]
fn every_github_url_spelling_gh_reads_is_checked_and_one_it_cannot_read_is_refused() {
    let machine = Machine::new();
    machine.git(&["remote", "set-url", "origin", PERSONAL]);
    for url in [
        "https://www.github.com/octo/widgets/pull/7",
        "https://GitHub.com/octo/widgets/pull/7",
        "HTTPS://github.com/octo/widgets/pull/7",
        "https://github.com:443/octo/widgets/pull/7",
        "https://someone@WWW.GITHUB.COM:443/Octo/Widgets/pull/7/files",
    ] {
        refused_for_octo(&machine, &["pr", "comment", url, "-b", "acme-123"], "");
    }
    for repo in [
        "www.github.com/octo/widgets",
        "HTTPS://GITHUB.COM/octo/widgets",
        "git@github.com:octo/widgets.git",
        "ssh://git@github.com/octo/widgets.git",
        "git+ssh://git@GitHub.com:22/octo/widgets",
    ] {
        let arguments = ["issue", "comment", "7", "--repo", repo, "-b", "acme-123"];
        refused_for_octo(&machine, &arguments, "");
    }
    refused_for_octo(
        &machine,
        &[
            "repo",
            "edit",
            "WWW.GitHub.com/octo/widgets",
            "-d",
            "acme-123",
        ],
        "",
    );
    for url in [
        "https://github.com:8443/octo/widgets/pull/7",
        "https://github.com/oct%6f/widgets/pull/7",
        "https://github.example.com/octo/widgets/pull/7",
    ] {
        refused_saying(
            &machine,
            &["pr", "comment", url, "-b", "fine"],
            "",
            "cannot tell which GitHub repository",
        );
    }
    passed(
        &machine,
        &[
            "pr",
            "comment",
            "https://WWW.GitHub.com:443/octo/widgets/pull/7",
            "-b",
            "fine",
        ],
        "",
    );
}

#[test]
fn base64_content_for_the_contents_and_blobs_apis_is_decoded_and_checked_and_clean_content_passes()
{
    let machine = Machine::new();
    machine.git(&["remote", "set-url", "origin", PERSONAL]);
    let contents = "repos/octo/widgets/contents/x.md";
    let encoded = machine.file("encoded.txt", "YWNtZS0x\nMjM=\n");
    let attached = format!("content=@{encoded}");
    let body = r#"{"message": "m", "content": "YWNtZS0xMjM="}"#;
    let input = machine.file("body.json", body);
    for arguments in [
        &["api", "-X", "PUT", contents, "-f", "content=YWNtZS0xMjM="][..],
        &["api", "-XPUT", contents, "--raw-field=content=YWNtZS0xMjM="],
        &["api", "--method", "PUT", contents, "-F", &attached],
        &["api", "-X", "PUT", contents, "--input", &input],
        &[
            "api",
            "repos/octo/widgets/git/blobs",
            "-f",
            "encoding=base64",
            "-fcontent=YWNtZS0xMjM=",
        ],
    ] {
        refused_for_octo(&machine, arguments, "");
    }
    let from_stdin = ["api", "-X", "PUT", contents, "--input", "-"];
    refused_for_octo(&machine, &from_stdin, body);
    refused_saying(
        &machine,
        &["api", "-X", "PUT", contents, "-f", "content=not base64!"],
        "",
        "not base64",
    );
    passed(
        &machine,
        &["api", "-X", "PUT", contents, "-f", "content=ZmluZQ=="],
        "",
    );
    let clean = r#"{"message": "m", "content": "ZmluZQ=="}"#;
    passed(&machine, &from_stdin, clean);
}

#[test]
fn a_first_argument_that_is_not_a_built_in_gh_command_is_refused_and_a_built_in_one_runs() {
    let machine = Machine::new();
    for arguments in [
        &["co", "7"][..],
        &["my-extension", "--body", "fine"],
        &["-R", "octo/widgets", "pr", "comment", "7", "-b", "fine"],
    ] {
        refused_saying(&machine, arguments, "", "not one of gh's own commands");
    }
    passed(&machine, &["pr", "comment", "7", "--body", "fine"], "");
    passed(&machine, &["cs", "list"], "");
}

#[test]
fn a_write_that_copies_text_gh_reads_itself_is_refused_and_one_that_passes_the_text_runs() {
    let machine = Machine::new();
    for arguments in [
        &["pr", "create", "--fill"][..],
        &["pr", "create", "-f"],
        &["pr", "new", "--fill-first"],
        &["pr", "create", "--draft", "--fill-verbose"],
        &["pr", "-R", "octo/widgets", "create", "-df"],
        &["release", "create", "v1", "--notes-from-tag"],
    ] {
        refused_saying(&machine, arguments, "", "copies text");
    }
    passed(
        &machine,
        &["pr", "create", "--title", "Fix", "--body", "fine"],
        "",
    );
    passed(
        &machine,
        &["release", "create", "v1", "--notes", "fine"],
        "",
    );
}

#[test]
fn release_assets_are_read_and_checked_and_clean_ones_pass() {
    let machine = Machine::new();
    let matching = machine.file("matching.txt", "about acme-123\n");
    let clean = machine.file("clean.txt", "about the team\n");
    let labelled = format!("{matching}#Notes");
    for arguments in [
        &["release", "create", "v1", "--notes", "fine", &matching][..],
        &["release", "create", "v1", "-d", &matching],
        &["release", "upload", "v1", &labelled],
        &[
            "release",
            "-R",
            "octo/widgets",
            "upload",
            "v1",
            &clean,
            &matching,
        ],
    ] {
        refused_saying(&machine, arguments, "", "acme-123");
    }
    let labelled = format!("{clean}#Clean");
    passed(&machine, &["release", "upload", "v1", &labelled], "");
}

#[test]
fn gist_files_and_stdin_are_read_and_checked_and_clean_ones_pass() {
    let machine = Machine::new();
    let matching = machine.file("matching.txt", "about acme-123\n");
    let clean = machine.file("clean.txt", "about the team\n");
    for (arguments, stdin) in [
        (&["gist", "create", &matching][..], ""),
        (&["gist", "create", "-d", "notes", &clean, &matching], ""),
        (&["gist", "create", "-"], "about acme-123\n"),
        (&["gist", "create", "--public"], "about acme-123\n"),
        (&["gist", "edit", "abc123", "-a", &matching], ""),
        (
            &["gist", "edit", "abc123", "--filename", "x.md", &matching],
            "",
        ),
    ] {
        refused_saying(&machine, arguments, stdin, "acme-123");
    }
    let pattern = format!("{}/*.txt", machine.home.path().display());
    refused_saying(&machine, &["gist", "create", &pattern], "", "pattern");
    passed(
        &machine,
        &["gist", "create", "-d", "Is it? Yes", &clean],
        "",
    );
    passed(&machine, &["gist", "create"], "about the team\n");
}

/// A mktemp that makes each file in the folder MADE and lists it in LOG,
/// so the test sees what the wrapper leaves behind: macOS's own mktemp
/// ignores TMPDIR.
const COUNTED_MKTEMP: &str = "#!/bin/sh
file=$(/usr/bin/mktemp 'MADE/tmp.XXXXXXXX') || exit 1
echo \"$file\" >> 'LOG'
echo \"$file\"
";

#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "the test makes a mktemp and reads the folder it writes to"
)]
fn a_write_that_reaches_gh_or_is_refused_leaves_no_temporary_file() {
    use std::os::unix::fs::PermissionsExt as _;
    let machine = Machine::new();
    let made = machine.home.path().join("made");
    let programs = machine.home.path().join("counted");
    let log = programs.join("made.log");
    std::fs::create_dir(&made).unwrap();
    std::fs::create_dir(&programs).unwrap();
    let mktemp = programs.join("mktemp");
    let script = COUNTED_MKTEMP
        .replace("MADE", &made.display().to_string())
        .replace("LOG", &log.display().to_string());
    std::fs::write(&mktemp, script).unwrap();
    std::fs::set_permissions(&mktemp, std::fs::Permissions::from_mode(0o755)).unwrap();
    let path = format!("{}:{}", programs.display(), machine.path());
    let with = [("PATH", path.as_str())];
    let left = || std::fs::read_dir(&made).unwrap().count();
    let arguments = ["pr", "comment", "7", "--body-file", "-"];
    let ran = machine.run_with(GH, &arguments, "fine\n", &with);
    assert_eq!(ran.status.code(), Some(0), "{ran:?}");
    assert_eq!(machine.gh_stdin(), "fine\n");
    assert!(std::fs::read_to_string(&log).unwrap().lines().count() > 0);
    assert_eq!(left(), 0);
    let ran = machine.run_with(GH, &COMMENT, "", &with);
    assert_eq!(ran.status.code(), Some(1), "{ran:?}");
    assert_eq!(left(), 0);
}

#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "the test links the wrapper alone into a folder"
)]
fn a_body_line_after_a_cut_character_or_a_nul_byte_is_checked_whole_and_refused() {
    // The pattern reads the start of a line, so it finds the first two
    // matches only when the line after the cut character reaches the
    // check on its own; the third must keep the text after its NUL byte.
    let machine = Machine::new();
    machine.file("octo.txt", "^acme-\\d{3}\nheader\\x00acme-\\d{3}\n");
    let body = machine.bin.workdir().join("body.txt").display().to_string();
    let arguments = [
        "pr",
        "comment",
        "7",
        "-R",
        "octo/widgets",
        "--body-file",
        &body,
    ];
    for bytes in [
        &b"caf\xF0\x9F\nacme-123 here\n"[..],
        b"caf\xE9\nacme-123 here\n",
        b"header\0acme-123\n",
    ] {
        machine.bin.write("body.txt", Item::Bytes(bytes));
        refused_for_octo(&machine, &arguments, "");
    }
    machine
        .bin
        .write("body.txt", Item::Bytes(b"header\0fine\ncaf\xE9\n"));
    passed(&machine, &arguments, "");
    // The caller's perl settings change nothing, and a missing perl or
    // boundary-json refuses the write.
    let with = [("PERL5OPT", "-MO=Deparse"), ("PERL_UNICODE", "SDA")];
    let clean = ["pr", "comment", "7", "--body", "for the team"];
    let ran = machine.run_with(GH, &clean, "", &with);
    assert_eq!(ran.status.code(), Some(0), "{ran:?}");
    let ran = machine.run_with(GH, &COMMENT, "", &with);
    assert_eq!(ran.status.code(), Some(1), "{ran:?}");
    assert!(text(&ran.stderr).contains("acme-123"), "{ran:?}");
    let no_perl = super::bytes::without_perl(&machine);
    let path = format!("{}:{no_perl}", machine.bin.workdir().display());
    let ran = machine.run_with(GH, &clean, "", &[("PATH", path.as_str())]);
    assert_eq!(ran.status.code(), Some(1), "{ran:?}");
    assert!(
        text(&ran.stderr).starts_with("gh: perl is missing"),
        "{ran:?}"
    );
    let alone = machine.home.path().join("alone");
    std::fs::create_dir(&alone).unwrap();
    std::os::unix::fs::symlink(GH, alone.join("gh")).unwrap();
    let ran = machine.run(&alone.join("gh").display().to_string(), &clean, "");
    assert_eq!(ran.status.code(), Some(1), "{ran:?}");
    let missing = format!("gh: {}/boundary-json is missing", alone.display());
    assert!(text(&ran.stderr).starts_with(&missing), "{ran:?}");
}
