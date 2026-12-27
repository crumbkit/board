//! The text the example pre-push hook sends to the check through
//! boundary-json. pre-push runs pre-push-check with /usr/bin first on
//! `PATH`, so the tests that set the exact text, or a stand-in perl or
//! awk, run pre-push-check by itself with the stand-in board.

use super::parts::{calls, checked, standing_in};
use super::*;

/// pre-push-check, run by `sh` with the variables pre-push sets and
/// `path` as `PATH`, over `once` as the lines to check, each from a place
/// of its own.
fn check_directly(machine: &Machine, once: &[u8], path: &str) -> Ran {
    let here = machine.bin.workdir().display().to_string();
    machine.bin.write("text.once", Item::Bytes(once));
    let lines = once.split(|&byte| byte == b'\n').count() - usize::from(once.ends_with(b"\n"));
    let places: String = (1..=lines).map(|n| format!("K\tline {n}\n")).collect();
    machine.bin.write("text.places", Item::File(&places));
    let jq = super::super::program("jq").display().to_string();
    let rg = super::super::rg().display().to_string();
    let (board, text_at) = (format!("{here}/board"), format!("{here}/text"));
    let with = [
        ("work", here.as_str()),
        ("text", text_at.as_str()),
        ("to", "github:octo/widgets"),
        ("jq_at", jq.as_str()),
        ("rg_at", rg.as_str()),
        ("board_at", board.as_str()),
        ("BOARD_HOOK_BOARD_PATH", "/usr/bin:/bin"),
        ("PATH", path),
    ];
    machine.run_with("/bin/sh", &[PRE_PUSH_CHECK], "", &with)
}

/// A directory of links to every program in /usr/bin and /bin but perl.
#[expect(
    clippy::disallowed_methods,
    reason = "the test makes a PATH with no perl on it"
)]
pub(super) fn without_perl(machine: &Machine) -> String {
    let directory = machine.home.path().join("no-perl");
    std::fs::create_dir(&directory).unwrap();
    for folder in ["/usr/bin", "/bin"] {
        for entry in std::fs::read_dir(folder).unwrap() {
            let name = entry.unwrap().file_name();
            let link = directory.join(&name);
            if !name.to_string_lossy().starts_with("perl") && !link.exists() {
                std::os::unix::fs::symlink(std::path::Path::new(folder).join(&name), link).unwrap();
            }
        }
    }
    directory.display().to_string()
}

#[test]
fn every_byte_that_is_not_utf8_leaves_each_letter_and_newline_around_it_as_it_was() {
    // Each byte 0x80 to 0xFF, and cut 3- and 4-byte characters, end a run
    // of x at the middle and at the end of lines about 4, 8 and 64 KiB
    // long, where a reader of fixed blocks would split them. The lines
    // reviewers found letters lost in are kept as they were found.
    let mut cuts: Vec<Vec<u8>> = (0x80..=0xFF_u8).map(|byte| vec![byte]).collect();
    cuts.extend([
        b"\xE2\x82".to_vec(),
        b"\xF0\x9F".to_vec(),
        b"\xF0\x9F\x98".to_vec(),
    ]);
    let x = |count: usize| "x".repeat(count).into_bytes();
    let mut texts = Vec::new();
    for size in [4096, 8192, 65_536] {
        for after in [&b"next acme end\n"[..], b"\n"] {
            let line = |cut: &Vec<u8>| [&x(size - 1 - cut.len()), &cut[..], after].concat();
            texts.push(cuts.iter().flat_map(line).collect::<Vec<u8>>());
        }
        texts.push([&x(size - 2), "é😀€ Andrés\n".as_bytes()].concat());
    }
    texts.extend([
        [b"+", &x(4079)[..], b"acme-123\xF0\nnext\n"].concat(),
        [&x(4089)[..], b"\xE9acme-123 end\n"].concat(),
        [b"+", &x(4081)[..], b"acme-12\xF0\n"].concat(),
        [b"+", &x(8172)[..], b"acme-12\xF0\n"].concat(),
        [&x(4086)[..], b"Mu\xF1oz acme\n"].concat(),
        [&x(4090)[..], b"Mu\xF1oz acme\n"].concat(),
        [&x(4090)[..], "Andrés\n".as_bytes()].concat(),
    ]);
    let ascii = |bytes: &[u8]| {
        bytes
            .iter()
            .copied()
            .filter(u8::is_ascii)
            .collect::<Vec<_>>()
    };
    let machine = standing_in();
    for once in texts {
        let before = calls(&machine);
        let ran = check_directly(&machine, &once, &machine.path());
        assert!(matches!(ran.status.code(), Some(0 | 1)), "{ran:?}");
        let after = calls(&machine);
        assert!(after > before, "{ran:?}");
        let sent: String = (before + 1..=after).map(|n| checked(&machine, n)).collect();
        match std::str::from_utf8(&once) {
            Ok(valid) => assert_eq!(sent, valid),
            Err(_) => assert!(ascii(sent.as_bytes()) == ascii(&once), "{:?}", &once[..32]),
        }
    }
}

#[test]
fn boundary_json_writes_text_a_parser_reads_back_and_refuses_empty_text_or_no_address() {
    let machine = Machine::new();
    let boundary_json = |arguments: &[&str], stdin| {
        machine.run("perl", &[&[BOUNDARY_JSON], arguments].concat(), stdin)
    };
    let said = "a \"quote\", a \\ and \u{1} \u{1f} \u{7f}\r\ntab\tend\n";
    let ran = boundary_json(&["github:octo/widgets"], said);
    assert_eq!(ran.status.code(), Some(0), "{ran:?}");
    let read: serde_json::Value = serde_json::from_slice(&ran.stdout).unwrap();
    assert_eq!(read, json!({"to": "github:octo/widgets", "text": said}));
    for (arguments, stdin) in [(&["github:octo/widgets"][..], ""), (&[], "text\n")] {
        let refused = boundary_json(arguments, stdin);
        assert_eq!(refused.status.code(), Some(1), "{arguments:?}: {refused:?}");
        assert!(refused.stdout.is_empty(), "{arguments:?}: {refused:?}");
    }
}

#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "the test links the hook and its helper alone into a folder, as an install that forgot boundary-json"
)]
fn a_missing_perl_or_boundary_json_refuses_the_push_before_any_check_and_names_it() {
    let machine = standing_in();
    let no_perl = without_perl(&machine);
    let path = format!("{}:{no_perl}", machine.bin.workdir().display());
    let refused = check_directly(&machine, b"fine\n", &path);
    assert_eq!(refused.status.code(), Some(1), "{refused:?}");
    assert!(text(&refused.stderr).contains("perl"), "{refused:?}");
    let alone = machine.home.path().join("alone");
    std::fs::create_dir(&alone).unwrap();
    std::os::unix::fs::symlink(PRE_PUSH, alone.join("pre-push")).unwrap();
    std::os::unix::fs::symlink(PRE_PUSH_CHECK, alone.join("pre-push-check")).unwrap();
    let base = machine.base();
    let head = machine.commit("a.txt", "fine\n", "Tidy the readme", "a@example.com");
    let line = format!("refs/heads/main {head} refs/heads/main {base}\n");
    let hook = alone.join("pre-push").display().to_string();
    let refused = machine.run(&hook, &["origin", GITHUB], &line);
    assert_eq!(refused.status.code(), Some(1), "{refused:?}");
    assert!(
        text(&refused.stderr).contains("boundary-json"),
        "{refused:?}"
    );
    assert_eq!(calls(&machine), 0);
}

/// A stand-in for the program /usr/bin/@NAME@, which prints @HERE@/says
/// and exits @EXIT@ when an argument holds @WHEN@, and otherwise runs it.
const STAND_IN_PROGRAM: &str = r#"#!/bin/sh
case $* in
  *@WHEN@*) cat '@HERE@/says'; exit @EXIT@ ;;
esac
exec /usr/bin/@NAME@ "$@"
"#;

#[test]
fn lines_the_hook_cannot_measure_or_split_into_parts_refuse_the_push() {
    // perl measures the lines and awk splits them into parts. 2^64 + 1,
    // 18446744073709551617, is a number `[` cannot read and the shell's
    // arithmetic reads as 1. Of the part lists, main passed only that case.
    let split = |parts| ("awk", "most=", parts, "0", "was not checked");
    for (name, when, says, exit, refusal) in [
        ("perl", "--sizes", "", "1", "could not measure"),
        ("perl", "--sizes", "x\n", "0", "could not measure"),
        split("1 1\n3 3\n"),
        split("1 3 x\n"),
        split("1 4\n"),
        split("1 2\n"),
        split("1 1\n18446744073709551617 18446744073709551616\n"),
        split("18446744073709551616 3\n"),
        split("1 9999999999999999999\n"),
    ] {
        let machine = standing_in();
        let stand_in = Scenario::new();
        let here = stand_in.workdir().display().to_string();
        let script = STAND_IN_PROGRAM
            .replace("@NAME@", name)
            .replace("@WHEN@", when)
            .replace("@EXIT@", exit)
            .replace("@HERE@", &here);
        stand_in.write(name, Item::Executable(&script));
        stand_in.write("says", Item::File(says));
        let path = format!("{here}:{}", machine.path());
        let refused = check_directly(&machine, b"one\ntwo\nthree\n", &path);
        assert_eq!(refused.status.code(), Some(1), "{says:?}: {refused:?}");
        assert!(
            text(&refused.stderr).contains(refusal),
            "{says:?}: {refused:?}"
        );
        assert!(name == "awk" || calls(&machine) == 0, "{says:?}");
    }
}

/// Commits `file` holding `bytes`, which need not be UTF-8; its SHA.
fn commit_bytes(machine: &Machine, file: &str, bytes: &[u8]) -> String {
    machine.checkout.write(file, Item::Bytes(bytes));
    machine.git(&["add", "-A"]);
    let commit = ["-c", "user.name=T", "-c", "user.email=a@example.com"];
    machine.git(&[&commit[..], &["commit", "-qm", "Add a file"]].concat());
    machine.git(&["rev-parse", "HEAD"])
}

#[test]
fn a_line_after_a_cut_character_reaches_the_check_on_its_own_and_its_match_refuses() {
    // A file in an older encoding, such as Latin-1, can end a line with
    // the first byte of what UTF-8 reads as a longer character. The
    // pattern reads the start of a line, so it finds the match only when
    // the next line reaches the check on a line of its own.
    for cut in [&b"caf\xF0\x9F"[..], b"caf\xE9"] {
        let machine = standing_in();
        machine
            .bin
            .write("pattern", Item::File(r"^\+acme-[0-9]{3}"));
        let base = machine.base();
        let head = commit_bytes(&machine, "l.txt", &[cut, b"\nacme-123 here\n"].concat());
        let refused = machine.push(GITHUB, &head, &base);
        assert_eq!(refused.status.code(), Some(1), "{cut:?}: {refused:?}");
        let sent = checked(&machine, 1);
        assert!(sent.contains("\n+acme-123 here\n"), "{cut:?}: {sent}");
        let stderr = text(&refused.stderr);
        assert!(stderr.contains("boundary refused"), "{cut:?}: {stderr}");
        assert!(!stderr.contains("acme-123"), "{cut:?}: {stderr}");
    }
}

#[test]
fn a_refusal_the_hook_cannot_read_refuses_the_push_and_says_so() {
    for answer in ["failed_garbage", "failed_no_line"] {
        let machine = standing_in();
        machine.bin.write("answer-1", Item::File(answer));
        let base = machine.base();
        let head = machine.commit("a.txt", "fine\n", "Tidy the readme", "a@example.com");
        let refused = machine.push(GITHUB, &head, &base);
        assert_eq!(refused.status.code(), Some(1), "{answer}: {refused:?}");
        let stderr = text(&refused.stderr);
        assert!(stderr.contains("could not read"), "{answer}: {stderr}");
    }
}
