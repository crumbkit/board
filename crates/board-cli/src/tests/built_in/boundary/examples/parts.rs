//! The example pre-push hook with a stand-in `board` first on `PATH`, for
//! pushes whose text is larger than the 16 MiB Board reads from standard
//! input: the hook checks the text in parts that each fit, every line in
//! exactly one part, and refuses the push when a part is refused, when a
//! part cannot be checked, when one line alone is over the limit, or when
//! its helper `pre-push-check` is missing.

use super::*;

/// The most bytes Board reads from standard input.
const LIMIT: usize = 16 * 1024 * 1024;

/// A stand-in `board`, which never runs Board. It answers `--version`,
/// and answers `get` of a boundary with the pattern file @PATTERNS@. Each
/// `call boundary.check --stdin` adds one to @HERE@/calls and keeps its
/// input as @HERE@/input-<n>.json. Like Board, it refuses an input over
/// 16 MiB as `board::plugin::bad_input`. While @HERE@/answer-<n> holds
/// `cannot_run`, `bad_input`, `garbage` or `passes_garbage`, call n
/// answers with that refusal, or with output that is not JSON and exit 1
/// or exit 0; `failed_garbage` and `failed_no_line` refuse with a
/// `findings` field that is not a list, or an entry with no line.
/// Otherwise it refuses, as `boundary::check::failed`, each line of the
/// input's text that matches the pattern in @HERE@/pattern, or, with no
/// such file, that holds `acme-` and three digits, and passes an input
/// with none.
const STAND_IN: &str = r#"#!/bin/sh
case $* in
  --version) echo 'board stand-in'; exit 0 ;;
  '--personal --json get '*) printf '{"data":[{"record":{"patterns":"%s"}}]}\n' '@PATTERNS@'; exit 0 ;;
  '--personal --json call boundary.check --stdin') ;;
  *) echo "stand-in board: unexpected arguments: $*" >&2; exit 2 ;;
esac
n=$(( $(cat '@HERE@/calls' 2> /dev/null || echo 0) + 1 ))
echo "$n" > '@HERE@/calls'
cat > "@HERE@/input-$n.json"
size=$(wc -c < "@HERE@/input-$n.json" | tr -d ' ')
if [ "$size" -gt @LIMIT@ ]; then
  echo '{"code":"board::plugin::bad_input","message":"the input is not JSON"}'
  exit 1
fi
case $(cat "@HERE@/answer-$n" 2> /dev/null) in
  cannot_run) echo '{"code":"boundary::check::cannot_run","fields":{"boundary":"/boundaries/octo"}}'; exit 1 ;;
  bad_input) echo '{"code":"board::plugin::bad_input","message":"the input is not JSON"}'; exit 1 ;;
  garbage) echo 'not JSON'; exit 1 ;;
  passes_garbage) echo 'not JSON'; exit 0 ;;
  failed_garbage) echo '{"code":"boundary::check::failed","fields":{"findings":"not a list"}}'; exit 1 ;;
  failed_no_line) echo '{"code":"boundary::check::failed","fields":{"findings":[{"boundary":"/boundaries/octo"}]}}'; exit 1 ;;
esac
pattern=$(cat '@HERE@/pattern' 2> /dev/null || echo 'acme-[0-9]{3}')
lines=$('@JQ@' -j .text < "@HERE@/input-$n.json" | '@RG@' --no-config -n -e "$pattern" | sed 's/:.*//')
if [ -z "$lines" ]; then
  echo '{"data":{"warnings":[]}}'
  exit 0
fi
printf '%s\n' "$lines" | '@JQ@' -R -s -c '{code: "boundary::check::failed", fields: {findings: [split("\n")[] | select(length > 0) | {boundary: "/boundaries/octo", line: tonumber}]}}'
exit 1
"#;

/// A machine whose `board` is the stand-in, in place of the link to the
/// built binary, which is removed first so that writing the stand-in
/// never writes through the link.
#[expect(
    clippy::disallowed_methods,
    reason = "the test replaces the link to the built board with a stand-in"
)]
fn standing_in() -> Machine {
    let machine = Machine::new();
    let here = machine.bin.workdir().display().to_string();
    let patterns = machine.home.path().join("octo.txt").display().to_string();
    std::fs::remove_file(machine.bin.workdir().join("board")).unwrap();
    let script = STAND_IN
        .replace("@JQ@", &super::super::program("jq").display().to_string())
        .replace("@RG@", &super::super::rg().display().to_string())
        .replace("@LIMIT@", &LIMIT.to_string())
        .replace("@PATTERNS@", &patterns)
        .replace("@HERE@", &here);
    machine.bin.write("board", Item::Executable(&script));
    machine
}

/// How many checks the stand-in answered.
fn calls(machine: &Machine) -> usize {
    std::fs::read_to_string(machine.bin.workdir().join("calls"))
        .map_or(0, |calls| calls.trim().parse().unwrap())
}

/// The input of the stand-in's check `n`, as bytes.
fn input(machine: &Machine, n: usize) -> Vec<u8> {
    std::fs::read(machine.bin.workdir().join(format!("input-{n}.json"))).unwrap()
}

/// The text of the stand-in's check `n`.
fn checked(machine: &Machine, n: usize) -> String {
    let input: serde_json::Value = serde_json::from_slice(&input(machine, n)).unwrap();
    input["text"].as_str().unwrap().to_owned()
}

/// `count` numbered lines of 64 bytes for the file `name`, each unique.
fn numbered(name: &str, count: usize) -> String {
    use std::fmt::Write as _;
    let pad = "x".repeat(48 - name.len());
    (1..=count).fold(String::new(), |mut lines, n| {
        writeln!(lines, "{name} line {n:08} {pad}").unwrap();
        lines
    })
}

/// Lines in each of the three files of [`big_push`]: 3 x 12 MiB.
const LINES: usize = 12 * 1024 * 1024 / 64;

/// Three commits of 12 MiB each on top of the first one, the last line of
/// the first file, a.txt, replaced by `last`. git reads the newest commit
/// first, so that line comes late in the text the hook checks. Returns
/// the first commit, the commit of a.txt and the head.
fn big_push(machine: &Machine, last: &str) -> (String, String, String) {
    let base = machine.base();
    let mut a = numbered("a.txt", LINES - 1);
    a.push_str(last);
    a.push('\n');
    let first = machine.commit("a.txt", &a, "Add part a", "a@example.com");
    machine.commit(
        "b.txt",
        &numbered("b.txt", LINES),
        "Add part b",
        "a@example.com",
    );
    let head = machine.commit(
        "c.txt",
        &numbered("c.txt", LINES),
        "Add part c",
        "a@example.com",
    );
    (base, first, head)
}

#[test]
fn a_push_over_16_mib_is_checked_in_parts_that_each_fit_and_hold_every_line_once() {
    let machine = standing_in();
    let (base, _, head) = big_push(&machine, "a.txt the last line");
    let passed = machine.push(GITHUB, &head, &base);
    assert_eq!(passed.status.code(), Some(0), "{passed:?}");
    let parts = calls(&machine);
    assert!(parts >= 3, "{parts} parts");
    let mut seen = std::collections::HashMap::<String, usize>::new();
    for n in 1..=parts {
        assert!(input(&machine, n).len() <= LIMIT, "part {n}");
        for line in checked(&machine, n).lines() {
            *seen.entry(line.to_owned()).or_default() += 1;
        }
    }
    let twice: Vec<_> = seen.iter().filter(|(_, count)| **count > 1).collect();
    assert!(twice.is_empty(), "{:?}", twice.first());
    for name in ["b.txt", "c.txt"] {
        for line in numbered(name, LINES).lines() {
            assert!(seen.contains_key(&format!("+{line}")), "{line}");
        }
    }
    for line in numbered("a.txt", LINES - 1).lines() {
        assert!(seen.contains_key(&format!("+{line}")), "{line}");
    }
    assert!(seen.contains_key("+a.txt the last line"));
    for message in [
        "message: Add part a",
        "message: Add part b",
        "message: Add part c",
    ] {
        assert!(seen.contains_key(message), "{message}");
    }
}

#[test]
fn a_match_in_a_later_part_refuses_the_push_and_names_its_place() {
    let machine = standing_in();
    let (base, first, head) = big_push(&machine, "a.txt mentions acme-123");
    let refused = machine.push(GITHUB, &head, &base);
    let parts = calls(&machine);
    assert!(parts >= 3, "{refused:?}");
    let holding: Vec<usize> = (1..=parts)
        .filter(|n| checked(&machine, *n).contains("+a.txt mentions acme-123\n"))
        .collect();
    assert!(holding.len() == 1 && holding[0] > 1, "{holding:?}");
    let place = format!("/boundaries/octo: file a.txt line {LINES} of commit {first}");
    refused_at(&refused, &[&place], &["acme-123"]);
}

#[test]
fn lines_that_json_escapes_are_measured_as_sent_and_split_to_fit() {
    use std::fmt::Write as _;
    let machine = standing_in();
    let base = machine.base();
    // 9 MiB as written, each line 54 quotes that JSON writes as 108 bytes,
    // so about 17 MiB once sent: two parts, though the file fits in one.
    let quotes = "\"".repeat(54);
    let lines = (1..=9 * 1024 * 1024 / 64).fold(String::new(), |mut lines, n| {
        writeln!(lines, "q{n:08}{quotes}").unwrap();
        lines
    });
    let head = machine.commit("q.txt", &lines, "Add quotes", "a@example.com");
    let passed = machine.push(GITHUB, &head, &base);
    assert_eq!(passed.status.code(), Some(0), "{passed:?}");
    let parts = calls(&machine);
    assert!(parts >= 2, "{parts} parts");
    for n in 1..=parts {
        assert!(input(&machine, n).len() <= LIMIT, "part {n}");
    }
}

#[test]
fn a_part_that_cannot_be_checked_refuses_the_push_and_no_later_part_is_sent() {
    for (answer, said) in [
        ("cannot_run", "(boundary::check::cannot_run)"),
        ("garbage", "with code none"),
        ("bad_input", "16 MiB"),
        ("passes_garbage", "exited 0 with code none"),
    ] {
        let machine = standing_in();
        machine.bin.write("answer-2", Item::File(answer));
        let (base, _, head) = big_push(&machine, "a.txt the last line");
        let refused = machine.push(GITHUB, &head, &base);
        assert_eq!(refused.status.code(), Some(1), "{answer}: {refused:?}");
        let stderr = text(&refused.stderr);
        assert!(stderr.contains("was not checked"), "{answer}: {stderr}");
        assert!(stderr.contains(said), "{answer}: {stderr}");
        assert_eq!(calls(&machine), 2, "{answer}");
    }
}

#[test]
fn one_line_over_the_limit_refuses_the_push_before_any_check_and_names_the_limit() {
    let machine = standing_in();
    let base = machine.base();
    let mut long = "y".repeat(LIMIT + 1024);
    long.push('\n');
    let head = machine.commit("long.txt", &long, "Add a long line", "a@example.com");
    let refused = machine.push(GITHUB, &head, &base);
    assert_eq!(refused.status.code(), Some(1), "{refused:?}");
    let stderr = text(&refused.stderr);
    assert!(stderr.contains("16 MiB"), "{stderr}");
    assert!(stderr.contains("was not checked"), "{stderr}");
    assert!(
        stderr.contains(&format!("line 1 of a file in commit {head}")),
        "{stderr}"
    );
    assert!(!stderr.contains("long.txt"), "{stderr}");
    assert_eq!(calls(&machine), 0);
}

#[test]
fn one_line_over_the_limit_after_a_full_part_refuses_the_push_before_any_check() {
    let machine = standing_in();
    let base = machine.base();
    // 16 MiB of short lines fill a first part before the long line, and a
    // match after it would pass if the hook checked only that part.
    let mut lines = numbered("d.txt", 16 * 1024 * 1024 / 64);
    lines.push_str(&"y".repeat(LIMIT + 1024));
    lines.push_str("\nd.txt mentions acme-123\n");
    let head = machine.commit("d.txt", &lines, "Add a long line late", "a@example.com");
    let refused = machine.push(GITHUB, &head, &base);
    assert_eq!(refused.status.code(), Some(1), "{refused:?}");
    let stderr = text(&refused.stderr);
    assert!(stderr.contains("16 MiB"), "{stderr}");
    assert!(stderr.contains("was not checked"), "{stderr}");
    let place = format!(
        "line {} of a file in commit {head}",
        16 * 1024 * 1024 / 64 + 1
    );
    assert!(stderr.contains(&place), "{place}: {stderr}");
    assert_eq!(calls(&machine), 0);
}

#[test]
fn a_small_push_is_one_check_and_passes() {
    let machine = standing_in();
    let base = machine.base();
    let head = machine.commit("a.txt", "fine\n", "Tidy the readme", "a@example.com");
    let passed = machine.push(GITHUB, &head, &base);
    assert_eq!(passed.status.code(), Some(0), "{passed:?}");
    assert_eq!(calls(&machine), 1);
}

#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "the test copies the hook alone into a folder, as an install that forgot its helper"
)]
fn the_hook_copied_without_its_helper_refuses_the_push_and_names_the_helper() {
    let machine = standing_in();
    let alone = machine.home.path().join("alone");
    std::fs::create_dir(&alone).unwrap();
    let hook = alone.join("pre-push");
    std::fs::copy(PRE_PUSH, &hook).unwrap();
    let base = machine.base();
    let head = machine.commit("a.txt", "fine\n", "Tidy the readme", "a@example.com");
    let line = format!("refs/heads/main {head} refs/heads/main {base}\n");
    let refused = machine.run(hook.to_str().unwrap(), &["origin", GITHUB], &line);
    assert_eq!(refused.status.code(), Some(1), "{refused:?}");
    let stderr = text(&refused.stderr);
    assert!(stderr.contains("pre-push-check"), "{stderr}");
    assert_eq!(calls(&machine), 0);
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
        assert!(
            checked(&machine, 1).contains("\n+acme-123 here\n"),
            "{cut:?}: {}",
            checked(&machine, 1)
        );
        let stderr = text(&refused.stderr);
        assert!(stderr.contains("boundary refused"), "{cut:?}: {stderr}");
        assert!(!stderr.contains("acme-123"), "{cut:?}: {stderr}");
    }
}

/// Whether the byte at 64 KiB of what jq read, each line of `text` with
/// the three spaces the hook adds, is inside a character.
fn cut_at_64_kib(text: &str) -> bool {
    let read: Vec<u8> = text
        .lines()
        .flat_map(|line| format!("{line}   \n").into_bytes())
        .collect();
    read.get(64 * 1024).is_some_and(|byte| byte & 0xC0 == 0x80)
}

#[test]
fn the_letters_after_a_cut_character_and_a_long_line_reach_the_check_unchanged() {
    // jq reads 64 KiB at a time. A line of two-byte characters past that
    // mark, once from an even byte and once from an odd one, has a
    // character across it in one of the two pushes.
    let mut cut = 0;
    for lead in ["", "x"] {
        let machine = standing_in();
        let base = machine.base();
        let long = format!("{lead}{}", "é".repeat(40_000));
        let bytes = [&b"x\xE9a\nx\xF0ab\n"[..], long.as_bytes(), b"\n"].concat();
        let head = commit_bytes(&machine, "l.txt", &bytes);
        let passed = machine.push(GITHUB, &head, &base);
        assert_eq!(passed.status.code(), Some(0), "{passed:?}");
        let sent = checked(&machine, 1);
        for line in ["+x\u{FFFD}a\n", "+x\u{FFFD}ab\n", &format!("+{long}\n")] {
            assert!(sent.contains(line), "{lead:?}: {line:.20}");
        }
        cut += usize::from(cut_at_64_kib(&sent));
    }
    assert_eq!(cut, 1);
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

/// A stand-in `jq`, which runs @JQ@ except where it measures the lines:
/// there it exits 1 while @HERE@/measures holds `fails`, and prints `x`
/// otherwise.
const MEASURES: &str = r#"#!/bin/sh
case $* in
  *utf8bytelength*) [ "$(cat '@HERE@/measures')" = fails ] && exit 1; echo x; exit 0 ;;
esac
exec '@JQ@' "$@"
"#;

#[test]
fn lines_the_hook_cannot_measure_refuse_the_push_before_any_check() {
    for measures in ["fails", "prints"] {
        let machine = standing_in();
        let here = machine.bin.workdir().display().to_string();
        let jq = super::super::program("jq").display().to_string();
        let script = MEASURES.replace("@JQ@", &jq).replace("@HERE@", &here);
        machine.bin.write("jq", Item::Executable(&script));
        machine.bin.write("measures", Item::File(measures));
        let base = machine.base();
        let head = machine.commit("a.txt", "fine\n", "Tidy the readme", "a@example.com");
        let refused = machine.push(GITHUB, &head, &base);
        assert_eq!(refused.status.code(), Some(1), "{measures}: {refused:?}");
        let stderr = text(&refused.stderr);
        assert!(stderr.contains("could not measure"), "{measures}: {stderr}");
        assert_eq!(calls(&machine), 0, "{measures}");
    }
}

/// A stand-in `awk`, which prints @HERE@/split for the program that
/// splits the lines into parts, and runs /usr/bin/awk for every other.
const SPLITS: &str = r#"#!/bin/sh
case $* in
  *most=*) cat '@HERE@/split'; exit 0 ;;
esac
exec /usr/bin/awk "$@"
"#;

#[test]
fn a_list_of_parts_that_misses_or_repeats_a_line_refuses_the_push() {
    // pre-push runs pre-push-check with /usr/bin first on PATH, so the
    // test runs pre-push-check itself, with its variables set and the
    // stand-in awk first on PATH. 18446744073709551617 is 2^64 + 1,
    // which the shell's `[` cannot read and its arithmetic reads as 1.
    for parts in [
        "1 1\n3 3\n",
        "1 3 x\n",
        "1 4\n",
        "1 2\n",
        "1 1\n18446744073709551617 18446744073709551616\n",
    ] {
        let machine = standing_in();
        let here = machine.bin.workdir().display().to_string();
        machine
            .bin
            .write("awk", Item::Executable(&SPLITS.replace("@HERE@", &here)));
        machine.bin.write("split", Item::File(parts));
        machine
            .bin
            .write("text.once", Item::File("one\ntwo\nthree\n"));
        let places = "K\tline one\nK\tline two\nK\tline three\n";
        machine.bin.write("text.places", Item::File(places));
        let jq = super::super::program("jq").display().to_string();
        let rg = super::super::rg().display().to_string();
        let board = format!("{here}/board");
        let text_at = format!("{here}/text");
        let with = [
            ("work", here.as_str()),
            ("text", text_at.as_str()),
            ("to", "github:octo/widgets"),
            ("jq_at", jq.as_str()),
            ("rg_at", rg.as_str()),
            ("board_at", board.as_str()),
            ("BOARD_HOOK_BOARD_PATH", "/usr/bin:/bin"),
        ];
        let refused = machine.run_with("/bin/sh", &[PRE_PUSH_CHECK], "", &with);
        assert_eq!(refused.status.code(), Some(1), "{parts:?}: {refused:?}");
        let stderr = text(&refused.stderr);
        assert!(stderr.contains("was not checked"), "{parts:?}: {stderr}");
    }
}
