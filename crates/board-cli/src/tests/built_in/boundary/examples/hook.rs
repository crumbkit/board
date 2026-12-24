//! The example pre-push hook with a remote whose push URL is another
//! repository, an ssh host alias, files git shows as binary, images
//! whose random bytes hold a pattern, text with a stray byte, text
//! whose fields a control byte separates, UTF-8 text in Japanese and
//! Russian with control bytes on its lines, a root
//! commit a user's setting hides, commit names, paths of renamed and
//! empty files, a branch rebased past commits the target already has, a
//! new branch built on commits a stale tracking ref holds, a fetch mirror
//! of the target, replaced commits, a remote whose name starts with
//! another's, a tag that points at another tag, a log output encoding
//! other than UTF-8, a commit whose encoding header misnames its bytes, a
//! merge of a signed tag, a merge whose headers end at its mergetag, a
//! second `commit` header, a header with no value, a pattern file in the
//! shape the owner builds, environment variables and exported shell
//! functions that change the tools the hook runs, version manager shims
//! that do not run ahead of rg and board, a commit made by GitHub, NUL
//! bytes, signature armor and a signal that ends the hook.

use super::*;

#[test]
fn a_remote_that_pushes_elsewhere_does_not_hide_commits_and_one_that_pushes_to_the_target_does() {
    let machine = Machine::new();
    machine.git(&["remote", "set-url", "--push", "origin", PERSONAL]);
    let known = machine.commit("a.txt", "fine\n", "Mention acme-555", "a@example.com");
    machine.git(&["update-ref", "refs/remotes/origin/main", &known]);
    let clean = machine.commit("b.txt", "fine\n", "Fix the bug", "a@example.com");
    let refused = machine.push_as(GITHUB, GITHUB, &clean, ZERO);
    let place = format!("the message of commit {known}");
    refused_at(&refused, &[&place], &["acme-555"]);
    machine.git(&["config", "--unset-all", "remote.origin.pushurl"]);
    machine.serve(&[(&known, "refs/heads/main")]);
    let passed = machine.push_as(GITHUB, GITHUB, &clean, ZERO);
    assert_eq!(passed.status.code(), Some(0), "{passed:?}");
}

#[test]
fn a_push_to_an_ssh_alias_for_github_is_checked_and_one_for_another_host_is_not() {
    let machine = Machine::new();
    let base = machine.base();
    let head = machine.commit("a.txt", "fine\n", "Mention acme-123", "a@example.com");
    for url in ["work:octo/widgets.git", "ssh://git@work/Octo/Widgets.git"] {
        machine.ssh_maps("work", "github.com");
        let refused = machine.push(url, &head, &base);
        let place = format!("the message of commit {head}");
        refused_at(&refused, &[&place], &["acme-123"]);
        machine.ssh_maps("work", "gitlab.example");
        let passed = machine.push(url, &head, &base);
        assert_eq!(passed.status.code(), Some(0), "{url}: {passed:?}");
    }
}

#[test]
fn a_push_whose_ssh_host_cannot_be_resolved_is_refused_and_a_resolved_one_is_checked() {
    let machine = Machine::new();
    let base = machine.base();
    let head = machine.commit("a.txt", "fine\n", "Fix the bug", "a@example.com");
    machine.ssh_fails(true);
    let refused = machine.push("work:octo/widgets.git", &head, &base);
    assert_eq!(refused.status.code(), Some(1), "{refused:?}");
    assert!(
        text(&refused.stderr).contains("cannot tell which GitHub repository"),
        "{refused:?}"
    );
    machine.ssh_fails(false);
    machine.ssh_maps("work", "github.com");
    let passed = machine.push("work:octo/widgets.git", &head, &base);
    assert_eq!(passed.status.code(), Some(0), "{passed:?}");
}

#[test]
fn a_file_git_shows_as_binary_is_read_as_text_and_a_clean_one_passes() {
    for (file, content, refuses) in [
        ("notes.md", "see acme-123\n", true),
        ("data.bin", "\0see acme-123\n", true),
        ("notes.md", "see nothing\n", false),
        ("data.bin", "\0see nothing\n", false),
    ] {
        let machine = Machine::new();
        let base = machine.base();
        machine
            .checkout
            .write(".gitattributes", Item::File("*.md -diff\n"));
        let head = machine.commit(file, content, "Add a file", "a@example.com");
        let ran = machine.push(GITHUB, &head, &base);
        assert_eq!(
            ran.status.code(),
            Some(i32::from(refuses)),
            "{file} {content:?}: {ran:?}"
        );
    }
}

/// `len` bytes from a fixed xorshift seeded with `seed`, which stand in
/// for the compressed data of an image: about one byte in ten is a
/// control byte, NULs included.
fn noise(seed: u64, len: usize) -> Vec<u8> {
    let mut state = seed;
    (0..len)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state.to_le_bytes()[0]
        })
        .collect()
}

/// A JPEG-shaped file: the start of image, a JFIF header, 4096 bytes of
/// [`noise`] from `seed` with `word` in their middle, and the end of
/// image. It holds no text of its own; `word` lies among the random bytes
/// as a pattern can by chance.
fn jpeg_holding(seed: u64, word: &str) -> Vec<u8> {
    let mut bytes =
        b"\xff\xd8\xff\xe0\x00\x10JFIF\x00\x01\x01\x00\x00\x01\x00\x01\x00\x00".to_vec();
    let random = noise(seed, 4096);
    bytes.extend_from_slice(&random[..2048]);
    bytes.extend_from_slice(word.as_bytes());
    bytes.extend_from_slice(&random[2048..]);
    bytes.extend_from_slice(b"\xff\xd9");
    bytes
}

/// Commits each `(file, bytes)` of `files` with a clean message; the
/// commit's SHA.
fn commit_bytes(machine: &Machine, files: &[(&str, Vec<u8>)]) -> String {
    for (file, bytes) in files {
        machine.checkout.write(file, Item::Bytes(bytes));
    }
    machine.git(&["add", "-A"]);
    machine.git(&[
        "-c",
        "user.name=T",
        "-c",
        "user.email=a@example.com",
        "commit",
        "-qm",
        "Add files",
    ]);
    machine.git(&["rev-parse", "HEAD"])
}

#[test]
fn three_images_whose_random_bytes_hold_a_refused_word_pass_and_a_text_file_with_it_is_refused() {
    let images = || {
        (1..=3)
            .map(|seed| (format!("slip-{seed}.jpg"), jpeg_holding(seed, "acme-123")))
            .collect::<Vec<_>>()
    };
    let text = vec![("notes.md".to_owned(), b"see acme-123\n".to_vec())];
    let mut both = images();
    both.extend(text.clone());
    for (files, refuses) in [(images(), false), (text, true), (both, true)] {
        let machine = Machine::new();
        let base = machine.base();
        let files: Vec<(&str, Vec<u8>)> = files
            .iter()
            .map(|(name, bytes)| (name.as_str(), bytes.clone()))
            .collect();
        let head = commit_bytes(&machine, &files);
        let ran = machine.push(GITHUB, &head, &base);
        let names: Vec<&str> = files.iter().map(|(name, _)| *name).collect();
        assert_eq!(
            ran.status.code(),
            Some(i32::from(refuses)),
            "{names:?}: {ran:?}"
        );
    }
}

#[test]
fn an_image_at_a_refused_path_is_refused_and_one_at_a_clean_path_passes() {
    for (file, refuses) in [("acme-123.jpg", true), ("slip.jpg", false)] {
        let machine = Machine::new();
        let base = machine.base();
        let head = commit_bytes(&machine, &[(file, jpeg_holding(7, "nothing"))]);
        let ran = machine.push(GITHUB, &head, &base);
        assert_eq!(
            ran.status.code(),
            Some(i32::from(refuses)),
            "{file}: {ran:?}"
        );
    }
}

#[test]
fn a_text_file_with_one_stray_byte_is_still_checked_and_a_clean_one_passes() {
    for stray in *b"\xff\x00\x01" {
        for (word, refuses) in [("acme-123", true), ("nothing", false)] {
            let mut bytes = b"caf".to_vec();
            bytes.push(stray);
            bytes.extend_from_slice(format!(" menu\nsee {word}\n").as_bytes());
            let machine = Machine::new();
            let base = machine.base();
            let head = commit_bytes(&machine, &[("menu.txt", bytes)]);
            let ran = machine.push(GITHUB, &head, &base);
            assert_eq!(
                ran.status.code(),
                Some(i32::from(refuses)),
                "{stray:#04x} {word}: {ran:?}"
            );
        }
    }
}

#[test]
fn an_image_replaced_by_text_with_a_refused_word_is_refused_and_by_clean_text_passes() {
    for (word, refuses) in [("acme-123", true), ("nothing", false)] {
        let machine = Machine::new();
        let image = commit_bytes(&machine, &[("slip.jpg", jpeg_holding(5, "nothing"))]);
        let text = format!("see {word}\n");
        let head = commit_bytes(&machine, &[("slip.jpg", text.into_bytes())]);
        let ran = machine.push(GITHUB, &head, &image);
        assert_eq!(
            ran.status.code(),
            Some(i32::from(refuses)),
            "{word}: {ran:?}"
        );
    }
}

/// Makes the bytes of a file that holds a word on a plain line.
type Holding = fn(&str) -> Vec<u8>;

/// A saved man page: a heading in nroff bold, where each letter is the
/// letter, a backspace and the letter again, then `word` on a plain line.
fn man_page_holding(word: &str) -> Vec<u8> {
    let mut bytes = Vec::new();
    for letter in "SYNOPSIS AND DESCRIPTION".bytes() {
        bytes.extend_from_slice(&[letter, 0x08, letter]);
    }
    bytes.extend_from_slice(format!("\n       see {word}\n").as_bytes());
    bytes
}

/// A terminal session saved by script(1): twenty prompts that each set
/// the window title with a line ended by BEL, then `word` on a plain line.
fn terminal_log_holding(word: &str) -> Vec<u8> {
    let mut bytes = b"\x1b]0;user@host: ~\x07$ ls\n".repeat(20);
    bytes.extend_from_slice(format!("see {word}\n").as_bytes());
    bytes
}

/// An image with a line of text appended after its end marker.
fn image_then_text_holding(word: &str) -> Vec<u8> {
    let mut bytes = jpeg_holding(9, "nothing");
    bytes.extend_from_slice(format!("\nsee {word}\n").as_bytes());
    bytes
}

#[test]
fn a_plain_line_of_a_file_the_hook_classes_binary_is_still_checked_and_a_clean_one_passes() {
    // Each file holds more than 16 control bytes, more than 1 in 32 of
    // its bytes. The image is binary; the man page and the terminal log
    // are ASCII, so every byte is valid UTF-8 and they are text and read
    // whole.
    let files: [(&str, Holding); 3] = [
        ("ls.1.txt", man_page_holding),
        ("session.log", terminal_log_holding),
        ("slip.jpg", image_then_text_holding),
    ];
    for (file, holding) in files {
        for (word, refuses) in [("acme-123", true), ("nothing", false)] {
            let machine = Machine::new();
            let base = machine.base();
            let head = commit_bytes(&machine, &[(file, holding(word))]);
            let ran = machine.push(GITHUB, &head, &base);
            assert_eq!(
                ran.status.code(),
                Some(i32::from(refuses)),
                "{file} {word}: {ran:?}"
            );
        }
    }
}

/// A list of thirty file names separated by NUL, as `find -print0` or
/// `git ls-files -z` writes it, all on one line, with `word` in one name.
fn nul_list_holding(word: &str) -> Vec<u8> {
    let mut bytes = Vec::new();
    for at in 0..30 {
        let name = if at == 12 {
            format!("notes/{word}.md")
        } else {
            format!("notes/page-{at}.md")
        };
        bytes.extend_from_slice(name.as_bytes());
        bytes.push(0);
    }
    bytes
}

/// A data export of twenty rows whose fields are separated by SOH, with
/// `word` in one field.
fn soh_export_holding(word: &str) -> Vec<u8> {
    let mut bytes = b"id\x01name\x01city\n".to_vec();
    for row in 0..20 {
        let name = if row == 9 { word } else { "plain" };
        bytes.extend_from_slice(format!("{row}\x01{name}\x01Leeds\n").as_bytes());
    }
    bytes
}

/// A FIX message log of ten messages, each field ended by SOH, with
/// `word` in the text field of one message.
fn fix_log_holding(word: &str) -> Vec<u8> {
    let mut bytes = Vec::new();
    for message in 0..10 {
        let note = if message == 4 { word } else { "ok" };
        let line = format!(
            "8=FIX.4.2\x019=70\x0135=D\x0149=SENDER\x0156=TARGET\x0134={message}\x0158={note}\x0110=128\x01\n"
        );
        bytes.extend_from_slice(line.as_bytes());
    }
    bytes
}

/// A file of 5,000 random bytes with `word` in their middle and no
/// header of any format.
fn random_holding(word: &str) -> Vec<u8> {
    let random = noise(11, 5000);
    let mut bytes = random[..2500].to_vec();
    bytes.extend_from_slice(word.as_bytes());
    bytes.extend_from_slice(&random[2500..]);
    bytes
}

#[test]
fn a_text_file_whose_fields_a_control_byte_separates_is_checked_and_a_clean_one_passes() {
    // Each file holds more than 16 control bytes, more than 1 in 32 of
    // its bytes, and every line holds one, but it is ASCII, so every byte
    // is valid UTF-8 and it is text.
    let files: [(&str, Holding); 3] = [
        ("names.txt", nul_list_holding),
        ("export.dat", soh_export_holding),
        ("orders.log", fix_log_holding),
    ];
    let mut wrong = Vec::new();
    for (file, holding) in files {
        for (word, refuses) in [("acme-123", true), ("nothing", false)] {
            let machine = Machine::new();
            let base = machine.base();
            let head = commit_bytes(&machine, &[(file, holding(word))]);
            let ran = machine.push(GITHUB, &head, &base);
            if ran.status.code() != Some(i32::from(refuses)) {
                wrong.push(format!("{file} {word}: {ran:?}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// A list of thirty Japanese file names separated by NUL, as
/// `find -print0` writes it, all on one line, with `word` in one name.
/// Most of its bytes are UTF-8 above 0x7f.
fn japanese_nul_list_holding(word: &str) -> Vec<u8> {
    let mut bytes = Vec::new();
    for at in 0..30 {
        let name = if at == 12 {
            format!("会議録{word}.txt")
        } else {
            format!("会議録第{at}回.txt")
        };
        bytes.extend_from_slice(name.as_bytes());
        bytes.push(0);
    }
    bytes
}

/// `text` in nroff bold: each letter, a backspace and the letter again.
fn overstruck(text: &str) -> Vec<u8> {
    let mut bytes = Vec::new();
    for letter in text.chars() {
        let mut at = [0; 4];
        let letter = letter.encode_utf8(&mut at).as_bytes();
        bytes.extend_from_slice(letter);
        bytes.push(0x08);
        bytes.extend_from_slice(letter);
    }
    bytes
}

/// A saved Russian man page whose headings and cross-references are in
/// nroff bold, with `word` after a bold reference on the same line.
fn russian_man_page_holding(word: &str) -> Vec<u8> {
    let mut bytes = Vec::new();
    for heading in ["ИМЯ", "ОБЗОР", "ОПИСАНИЕ", "ПАРАМЕТРЫ"] {
        bytes.extend_from_slice(&overstruck(heading));
        bytes.extend_from_slice("\n       описание раздела\n".as_bytes());
    }
    bytes.extend_from_slice(&overstruck("СМОТРИТЕ ТАКЖЕ"));
    bytes.extend_from_slice(format!(" {word}\n").as_bytes());
    bytes
}

#[test]
fn utf8_text_whose_lines_hold_control_bytes_is_checked_and_a_clean_one_passes() {
    // Each file holds more than 16 control bytes, more than 1 in 32 of
    // its bytes, and most of its bytes lie above 0x7f, but every byte
    // belongs to a valid UTF-8 sequence, so it is text and read whole.
    let files: [(&str, Holding); 2] = [
        ("names.txt", japanese_nul_list_holding),
        ("ls.1.txt", russian_man_page_holding),
    ];
    let mut wrong = Vec::new();
    for (file, holding) in files {
        for (word, refuses) in [("acme-123", true), ("nothing", false)] {
            let machine = Machine::new();
            let base = machine.base();
            let head = commit_bytes(&machine, &[(file, holding(word))]);
            let ran = machine.push(GITHUB, &head, &base);
            if ran.status.code() != Some(i32::from(refuses)) {
                wrong.push(format!("{file} {word}: {ran:?}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// A gzip-shaped file: a gzip header, 4096 bytes of [`noise`] from
/// `seed` standing in for its deflate stream, with `word` in their
/// middle, and an eight-byte trailer.
fn gzip_holding(seed: u64, word: &str) -> Vec<u8> {
    let mut bytes = b"\x1f\x8b\x08\x00\x00\x00\x00\x00\x00\x03".to_vec();
    let random = noise(seed, 4096);
    bytes.extend_from_slice(&random[..2048]);
    bytes.extend_from_slice(word.as_bytes());
    bytes.extend_from_slice(&random[2048..]);
    bytes.extend_from_slice(b"\x3c\x1a\x09\xa7\x00\x10\x00\x00");
    bytes
}

#[test]
fn random_bytes_and_images_holding_a_refused_word_still_pass() {
    let files: [(&str, Vec<u8>); 6] = [
        ("blob.bin", random_holding("acme-123")),
        ("a.jpg", jpeg_holding(21, "acme-123")),
        ("b.jpg", jpeg_holding(22, "acme-123")),
        ("c.jpg", jpeg_holding(23, "acme-123")),
        ("d.gz", gzip_holding(31, "acme-123")),
        ("e.gz", gzip_holding(32, "acme-123")),
    ];
    for (file, bytes) in files {
        let machine = Machine::new();
        let base = machine.base();
        let head = commit_bytes(&machine, &[(file, bytes)]);
        let ran = machine.push(GITHUB, &head, &base);
        assert_eq!(ran.status.code(), Some(0), "{file}: {ran:?}");
    }
}

/// A `tr` that fails when the hook marks the diff's bytes for its
/// classification, and runs the system's `tr` otherwise.
const FAILING_TR: &str = r#"#!/bin/sh
if [ "$1" = -c ] && [ "$3" = x ]; then
  exit 1
fi
exec /usr/bin/tr "$@"
"#;

/// A `tr` that stops at once and succeeds when the hook marks the diff's
/// bytes, so the classification has no line, and runs the system's `tr`
/// otherwise.
const SILENT_TR: &str = r#"#!/bin/sh
if [ "$1" = -c ] && [ "$3" = x ]; then
  exit 0
fi
exec /usr/bin/tr "$@"
"#;

/// A `tr` that fails when the hook sorts the diff's bytes above 0x7f into
/// the kinds of byte a UTF-8 sequence holds, and runs the system's `tr`
/// otherwise.
const FAILING_UTF8_TR: &str = r#"#!/bin/sh
case $2 in
  '[t*64]'*) exit 1 ;;
esac
exec /usr/bin/tr "$@"
"#;

/// A `tr` that stops at once and succeeds when the hook sorts the diff's
/// bytes above 0x7f, so the classification has no line, and runs the
/// system's `tr` otherwise.
const SILENT_UTF8_TR: &str = r#"#!/bin/sh
case $2 in
  '[t*64]'*) exit 0 ;;
esac
exec /usr/bin/tr "$@"
"#;

/// The hook's inner run, started as its outer run starts it for a push
/// of `local` over `remote` to `main` at [`GITHUB`], with `first` ahead of
/// `/usr/bin` and `/bin` on its `PATH`. The outer run's own `PATH` cannot
/// put a program ahead of `/usr/bin`, so a test that replaces one of the
/// system's tools starts the inner run itself.
#[expect(
    clippy::disallowed_methods,
    reason = "the test writes the refs file the outer run would write"
)]
fn inner_run(machine: &Machine, local: &str, remote: &str, first: &str) -> Ran {
    let tools = machine.path();
    let tools = tools.split(':').nth(1).unwrap().to_owned();
    let bin = machine.bin.workdir().display().to_string();
    let work = tempfile::tempdir().unwrap();
    let line = format!("refs/heads/main {local} refs/heads/main {remote}\n");
    std::fs::write(work.path().join("refs"), line).unwrap();
    let work_at = work.path().display().to_string();
    let path = format!("{first}:/usr/bin:/bin");
    let board_path = format!("{bin}:{tools}:/usr/bin:/bin");
    let with: [(&str, &str); 9] = [
        ("PATH", path.as_str()),
        ("LC_ALL", "C"),
        ("BOARD_HOOK_WORK", work_at.as_str()),
        ("BOARD_HOOK_GIT", &format!("{bin}/git")),
        ("BOARD_HOOK_SSH", &format!("{bin}/ssh")),
        ("BOARD_HOOK_JQ", &format!("{tools}/jq")),
        ("BOARD_HOOK_BOARD", &format!("{bin}/board")),
        ("BOARD_HOOK_RG", &format!("{tools}/rg")),
        ("BOARD_HOOK_BOARD_PATH", board_path.as_str()),
    ];
    machine.run_in(
        machine.checkout.workdir(),
        "/bin/sh",
        &[PRE_PUSH, "origin", GITHUB],
        "",
        &with,
    )
}

#[test]
fn a_push_whose_binary_classification_fails_or_stops_early_is_refused() {
    let machine = Machine::new();
    let base = machine.base();
    let head = machine.commit("notes.md", "see acme-123\n", "Fix the bug", "a@example.com");
    let nothing = Scenario::new();
    let checked = inner_run(
        &machine,
        &head,
        &base,
        &nothing.workdir().display().to_string(),
    );
    let place = format!("file notes.md line 1 of commit {head}");
    refused_at(&checked, &[&place], &["acme-123"]);
    for (name, script) in [
        ("failing", FAILING_TR),
        ("silent", SILENT_TR),
        ("failing UTF-8", FAILING_UTF8_TR),
        ("silent UTF-8", SILENT_UTF8_TR),
    ] {
        let shims = shim_folder("tr", script);
        let ran = inner_run(
            &machine,
            &head,
            &base,
            &shims.workdir().display().to_string(),
        );
        assert_eq!(ran.status.code(), Some(1), "{name}: {ran:?}");
        assert!(
            text(&ran.stderr).contains("could not tell which files of a pushed commit are binary"),
            "{name}: {ran:?}"
        );
    }
}

#[test]
fn a_root_commit_is_checked_when_log_show_root_is_off_and_a_clean_one_passes() {
    for (content, refuses) in [("see acme-123\n", true), ("see nothing\n", false)] {
        let machine = Machine::new();
        machine.git(&["config", "log.showRoot", "false"]);
        machine.git(&["checkout", "-q", "--orphan", "fresh"]);
        let head = machine.commit("a.txt", content, "Start afresh", "a@example.com");
        let ran = machine.push(GITHUB, &head, ZERO);
        assert_eq!(
            ran.status.code(),
            Some(i32::from(refuses)),
            "{content}: {ran:?}"
        );
    }
}

#[test]
fn an_author_or_committer_name_that_matches_refuses_and_a_clean_one_passes() {
    for (variable, name, refuses) in [
        ("GIT_AUTHOR_NAME", "acme-123", true),
        ("GIT_COMMITTER_NAME", "acme-123", true),
        ("GIT_AUTHOR_NAME", "Ann", false),
    ] {
        let machine = Machine::new();
        let base = machine.base();
        machine.checkout.write("a.txt", Item::File("fine\n"));
        machine.git(&["add", "-A"]);
        let who = ["-c", "user.name=T", "-c", "user.email=a@example.com"];
        let committed = machine.run_with(
            "git",
            &[&who[..], &["commit", "-qm", "Add a file"]].concat(),
            "",
            &[(variable, name)],
        );
        assert!(committed.status.success(), "{committed:?}");
        let head = machine.git(&["rev-parse", "HEAD"]);
        let ran = machine.push(GITHUB, &head, &base);
        assert_eq!(
            ran.status.code(),
            Some(i32::from(refuses)),
            "{variable}={name}: {ran:?}"
        );
    }
}

#[test]
fn a_pure_rename_into_a_matching_path_refuses_and_one_into_a_clean_path_passes() {
    for (to, refuses) in [("acme-123.txt", true), ("widgets.txt", false)] {
        let machine = Machine::new();
        let base = machine.commit("a.txt", "fine\n", "Add a file", "a@example.com");
        machine.git(&["mv", "a.txt", to]);
        machine.git(&[
            "-c",
            "user.name=T",
            "-c",
            "user.email=a@example.com",
            "commit",
            "-qm",
            "Rename a file",
        ]);
        let head = machine.git(&["rev-parse", "HEAD"]);
        let ran = machine.push(GITHUB, &head, &base);
        assert_eq!(ran.status.code(), Some(i32::from(refuses)), "{to}: {ran:?}");
    }
}

#[test]
fn a_new_empty_file_at_a_matching_path_refuses_and_one_at_a_clean_path_passes() {
    for (file, refuses) in [
        ("customers/acme-123/.gitkeep", true),
        ("customers/widgets/.gitkeep", false),
    ] {
        let machine = Machine::new();
        let base = machine.base();
        let head = machine.commit(file, "", "Add a folder", "a@example.com");
        let ran = machine.push(GITHUB, &head, &base);
        assert_eq!(
            ran.status.code(),
            Some(i32::from(refuses)),
            "{file}: {ran:?}"
        );
    }
}

#[test]
fn a_branch_rebased_past_a_refused_public_commit_passes_when_git_no_longer_reads_ls_remote_heads() {
    let machine = Machine::new();
    let (merged, feature, rebased) = machine.rebased_past("dev@acme-789.example");
    machine.serve(&[
        (&merged, "refs/heads/main"),
        (&feature, "refs/heads/feature"),
    ]);
    let passed = machine.push(GITHUB, &rebased, &feature);
    assert_eq!(passed.status.code(), Some(0), "{passed:?}");
    assert_eq!(machine.listed(), 1);
    let added = machine.commit("g.txt", "fine\n", "Add more", "dev@acme-790.example");
    let refused = machine.push(GITHUB, &added, &feature);
    let place = format!("an author or committer address of commit {added}");
    refused_at(&refused, &[&place], &["acme-790", "acme-789"]);
    assert!(!text(&refused.stderr).contains(&merged), "{refused:?}");
}

#[test]
fn a_refused_commit_only_a_stale_tracking_ref_holds_is_refused_and_one_the_target_has_passes() {
    let machine = Machine::new();
    let (merged, feature, rebased) = machine.rebased_past("dev@acme-789.example");
    let base = machine.base();
    machine.serve(&[(&base, "refs/heads/main"), (&feature, "refs/heads/feature")]);
    let refused = machine.push(GITHUB, &rebased, &feature);
    assert_eq!(refused.status.code(), Some(1), "{refused:?}");
    let place = format!("an author or committer address of commit {merged}");
    refused_at(&refused, &[&place], &["acme-789"]);
    machine.serve(&[
        (&merged, "refs/heads/main"),
        (&feature, "refs/heads/feature"),
    ]);
    let passed = machine.push(GITHUB, &rebased, &feature);
    assert_eq!(passed.status.code(), Some(0), "{passed:?}");
}

#[test]
fn a_rebase_push_the_target_cannot_confirm_is_refused_and_a_fast_forward_never_asks_it() {
    let machine = Machine::new();
    let (_, feature, rebased) = machine.rebased_past("dev@acme-789.example");
    machine.unreachable();
    let refused = machine.push(GITHUB, &rebased, &feature);
    refused_by_ls_remote(&refused);
    assert_eq!(machine.listed(), 1);
    machine.git(&["update-ref", "refs/remotes/origin/feature", &rebased]);
    let added = machine.commit("g.txt", "fine\n", "Add more", "a@example.com");
    let passed = machine.push(GITHUB, &added, &rebased);
    assert_eq!(passed.status.code(), Some(0), "{passed:?}");
    assert_eq!(machine.listed(), 1);
}

#[test]
fn a_refused_commit_the_target_holds_only_under_a_pull_ref_is_refused_and_one_on_main_passes() {
    let machine = Machine::new();
    let (merged, feature, rebased) = machine.rebased_past("dev@acme-789.example");
    let base = machine.base();
    machine.serve(&[
        (&base, "refs/heads/main"),
        (&feature, "refs/heads/feature"),
        (&merged, "refs/pull/1/head"),
    ]);
    let refused = machine.push(GITHUB, &rebased, &feature);
    assert_eq!(refused.status.code(), Some(1), "{refused:?}");
    let place = format!("an author or committer address of commit {merged}");
    refused_at(&refused, &[&place], &["acme-789"]);
    machine.serve(&[
        (&merged, "refs/heads/main"),
        (&feature, "refs/heads/feature"),
        (&merged, "refs/pull/1/head"),
    ]);
    let passed = machine.push(GITHUB, &rebased, &feature);
    assert_eq!(passed.status.code(), Some(0), "{passed:?}");
}

#[test]
fn a_new_branch_on_a_refused_commit_only_a_stale_tracking_ref_holds_is_refused_and_one_the_target_has_passes()
 {
    let machine = Machine::new();
    let base = machine.base();
    let public = machine.commit(
        "p.txt",
        "fine\n",
        "Merge a pull request",
        "dev@acme-789.example",
    );
    machine.git(&["update-ref", "refs/remotes/origin/main", &public]);
    let head = machine.commit("f.txt", "fine\n", "Add a feature", "a@example.com");
    machine.serve(&[(&base, "refs/heads/main")]);
    let refused = machine.push(GITHUB, &head, ZERO);
    assert_eq!(refused.status.code(), Some(1), "{refused:?}");
    let place = format!("an author or committer address of commit {public}");
    refused_at(&refused, &[&place], &["acme-789"]);
    machine.serve(&[(&public, "refs/heads/main")]);
    let passed = machine.push(GITHUB, &head, ZERO);
    assert_eq!(passed.status.code(), Some(0), "{passed:?}");
}

#[test]
fn a_new_branch_on_a_refused_commit_the_target_holds_only_under_a_pull_ref_is_refused_and_one_on_main_passes()
 {
    let machine = Machine::new();
    let base = machine.base();
    let public = machine.commit(
        "p.txt",
        "fine\n",
        "Merge a pull request",
        "dev@acme-789.example",
    );
    machine.git(&["update-ref", "refs/remotes/origin/main", &public]);
    let head = machine.commit("f.txt", "fine\n", "Add a feature", "a@example.com");
    machine.serve(&[(&base, "refs/heads/main"), (&public, "refs/pull/1/head")]);
    let refused = machine.push(GITHUB, &head, ZERO);
    assert_eq!(refused.status.code(), Some(1), "{refused:?}");
    let place = format!("an author or committer address of commit {public}");
    refused_at(&refused, &[&place], &["acme-789"]);
    machine.serve(&[(&public, "refs/heads/main"), (&public, "refs/pull/1/head")]);
    let passed = machine.push(GITHUB, &head, ZERO);
    assert_eq!(passed.status.code(), Some(0), "{passed:?}");
}

#[test]
fn a_new_branch_the_target_cannot_confirm_is_checked_whole_or_refused_and_the_target_is_asked_once_per_push()
 {
    let machine = Machine::new();
    let public = machine.commit(
        "p.txt",
        "fine\n",
        "Merge a pull request",
        "dev@acme-789.example",
    );
    let head = machine.commit("f.txt", "fine\n", "Add a feature", "a@example.com");
    machine.unreachable();
    let refused = machine.push(GITHUB, &head, ZERO);
    assert_eq!(refused.status.code(), Some(1), "{refused:?}");
    let place = format!("an author or committer address of commit {public}");
    refused_at(&refused, &[&place], &["acme-789"]);
    assert_eq!(machine.listed(), 0);
    machine.git(&["update-ref", "refs/remotes/origin/main", &public]);
    let refused = machine.push(GITHUB, &head, ZERO);
    refused_by_ls_remote(&refused);
    assert_eq!(machine.listed(), 1);

    let clean = Machine::new();
    let known = clean.commit("a.txt", "fine\n", "Fix the bug", "a@example.com");
    clean.git(&["update-ref", "refs/remotes/origin/main", &known]);
    let one = clean.commit("b.txt", "fine\n", "Add a feature", "a@example.com");
    let two = clean.commit("c.txt", "fine\n", "Add another", "a@example.com");
    clean.unreachable();
    let lines = format!(
        "refs/heads/one {one} refs/heads/one {ZERO}\nrefs/heads/two {two} refs/heads/two {ZERO}\n"
    );
    let refused = clean.run(PRE_PUSH, &["origin", GITHUB], &lines);
    refused_by_ls_remote(&refused);
    assert_eq!(clean.listed(), 1);
}

/// The target's main moved on, as when another machine pushed, to a commit
/// the checkout does not hold. git hands the hook that commit, and would
/// send all history the target's other refs do not cover on a forced push,
/// so the hook refuses at once, before it reads any history or asks the
/// target, and says to fetch. Once the checkout holds that commit, the
/// push is checked as a fast-forward.
#[test]
fn a_push_over_a_target_tip_the_checkout_lacks_is_refused_unread_and_one_after_a_fetch_passes() {
    let machine = Machine::new();
    let base = machine.base();
    let target = machine.bare("target.git", &[(&base, "refs/heads/main")]);
    let tree = format!("{base}^{{tree}}");
    let who = ["-c", "user.name=T", "-c", "user.email=a@example.com"];
    let theirs = machine.git(
        &[
            &["--git-dir", &target][..],
            &who[..],
            &["commit-tree", &tree, "-p", &base, "-m", "Add theirs"],
        ]
        .concat(),
    );
    machine.git(&[
        "--git-dir",
        &target,
        "update-ref",
        "refs/heads/main",
        &theirs,
    ]);
    let head = machine.commit("a.txt", "fine\n", "Add mine", "a@example.com");
    let refused = machine.push(GITHUB, &head, &theirs);
    assert_eq!(refused.status.code(), Some(1), "{refused:?}");
    let said = text(&refused.stderr);
    assert!(
        said.contains(&format!("refs/heads/main at {theirs}")),
        "{said}"
    );
    assert!(said.contains("fetch"), "{said}");
    assert!(!said.contains("boundary::"), "{said}");
    assert_eq!(machine.listed(), 0);
    machine.git(&["fetch", "-q", &target, "main:refs/remotes/origin/main"]);
    machine.git(&[&who[..], &["merge", "-q", "--no-edit", &theirs]].concat());
    let merged = machine.git(&["rev-parse", "HEAD"]);
    let passed = machine.push(GITHUB, &merged, &theirs);
    assert_eq!(passed.status.code(), Some(0), "{passed:?}");
}

#[test]
fn a_target_read_through_an_insteadof_mirror_is_not_asked_and_its_whole_range_is_checked() {
    let machine = Machine::new();
    let (merged, feature, rebased) = machine.rebased_past("dev@acme-789.example");
    let base = machine.base();
    machine.serve(&[(&base, "refs/heads/main"), (&feature, "refs/heads/feature")]);
    machine.mirror(&[
        (&merged, "refs/heads/main"),
        (&feature, "refs/heads/feature"),
    ]);
    let refused = machine.push(GITHUB, &rebased, &feature);
    assert_eq!(refused.status.code(), Some(1), "{refused:?}");
    let said = text(&refused.stderr);
    let place = format!("an author or committer address of commit {merged}");
    refused_at(&refused, &[&place], &["acme-789"]);
    assert!(said.contains("insteadOf rewrites"), "{said}");
    assert_eq!(machine.listed(), 0);

    let direct = Machine::new();
    let (merged, feature, rebased) = direct.rebased_past("dev@acme-789.example");
    direct.serve(&[
        (&merged, "refs/heads/main"),
        (&feature, "refs/heads/feature"),
    ]);
    let passed = direct.push(GITHUB, &rebased, &feature);
    assert_eq!(passed.status.code(), Some(0), "{passed:?}");
    assert_eq!(direct.listed(), 1);
}

#[test]
fn a_replaced_commit_is_checked_as_the_commit_the_push_sends() {
    for (author, replacement, refuses) in [
        ("dev@acme-789.example", "a@example.com", true),
        ("a@example.com", "dev@acme-789.example", false),
    ] {
        let machine = Machine::new();
        let base = machine.base();
        let head = machine.commit("a.txt", "fine\n", "Add a file", author);
        let original = machine.git(&["--no-replace-objects", "cat-file", "commit", &head]);
        let copy = machine.run(
            "git",
            &["hash-object", "-t", "commit", "-w", "--stdin"],
            &format!("{}\n", original.replace(author, replacement)),
        );
        assert!(copy.status.success(), "{copy:?}");
        machine.git(&["replace", &head, text(&copy.stdout).trim()]);
        let ran = machine.push(GITHUB, &head, &base);
        assert_eq!(
            ran.status.code(),
            Some(i32::from(refuses)),
            "{author} replaced by {replacement}: {ran:?}"
        );
    }
}

#[test]
fn only_a_named_remotes_own_tracking_refs_make_the_hook_ask_the_target() {
    let machine = Machine::new();
    let public = machine.commit(
        "p.txt",
        "fine\n",
        "Merge a pull request",
        "dev@acme-789.example",
    );
    let head = machine.commit("f.txt", "fine\n", "Add a feature", "a@example.com");
    // `git remote add` refuses a name under an existing remote's, but git
    // reads one set in the config.
    machine.git(&[
        "config",
        "remote.origin/fork.url",
        "https://gitlab.example/octo/widgets.git",
    ]);
    machine.git(&["update-ref", "refs/remotes/origin/fork/main", &public]);
    machine.unreachable();
    let refused = machine.push(GITHUB, &head, ZERO);
    assert_eq!(refused.status.code(), Some(1), "{refused:?}");
    let place = format!("an author or committer address of commit {public}");
    refused_at(&refused, &[&place], &["acme-789"]);
    assert_eq!(machine.listed(), 0);
    machine.git(&["update-ref", "refs/remotes/origin/main", &public]);
    let refused = machine.push(GITHUB, &head, ZERO);
    refused_by_ls_remote(&refused);
    assert_eq!(machine.listed(), 1);
}

/// Push URLs to the target whose user part holds a made-up credential:
/// each URL, the URL git prints for it, without the user part, and the
/// words of the user part, none of which the hook may print.
const CREDENTIAL_URLS: [(&str, &str, &[&str]); 2] = [
    (
        "https://x-access-token:made-up-secret@github.com:443/octo/widgets.git",
        "https://github.com:443/octo/widgets.git",
        &["x-access-token", "made-up-secret"],
    ),
    (
        "https://made-up-token@github.com/octo/widgets.git",
        GITHUB,
        &["made-up-token"],
    ),
];

/// Asserts that `ran` printed none of `words`, on stdout or stderr.
fn never_printed(ran: &Ran, words: &[&str]) {
    for word in words {
        assert!(!text(&ran.stdout).contains(word), "{word}: {ran:?}");
        assert!(!text(&ran.stderr).contains(word), "{word}: {ran:?}");
    }
}

#[test]
fn a_failed_ls_remote_names_the_target_as_git_does_without_the_user_part_of_its_url() {
    for (url, shown, words) in CREDENTIAL_URLS {
        let machine = Machine::new();
        let public = machine.commit(
            "p.txt",
            "fine\n",
            "Merge a pull request",
            "dev@acme-789.example",
        );
        let head = machine.commit("f.txt", "fine\n", "Add a feature", "a@example.com");
        machine.git(&["update-ref", "refs/remotes/origin/main", &public]);
        machine.unreachable();
        let refused = machine.push(url, &head, ZERO);
        refused_by_ls_remote(&refused);
        assert_eq!(machine.listed(), 1, "{url}");
        let said = text(&refused.stderr);
        assert!(said.contains(&format!("tags at {shown}, which")), "{said}");
        assert!(
            said.contains(&format!("unable to access '{shown}/'")),
            "{said}"
        );
        never_printed(&refused, words);
    }
}

#[test]
fn an_insteadof_rewrite_names_the_target_as_git_does_without_the_user_part_of_its_url() {
    for (url, shown, words) in CREDENTIAL_URLS {
        let machine = Machine::new();
        let (merged, feature, rebased) = machine.rebased_past("dev@acme-789.example");
        let mirror = machine.bare(
            "mirror.git",
            &[
                (&merged, "refs/heads/main"),
                (&feature, "refs/heads/feature"),
            ],
        );
        machine.git(&["config", &format!("url.{mirror}.insteadOf"), url]);
        let refused = machine.push(url, &rebased, &feature);
        assert_eq!(refused.status.code(), Some(1), "{refused:?}");
        let said = text(&refused.stderr);
        let place = format!("an author or committer address of commit {merged}");
        refused_at(&refused, &[&place], &["acme-789"]);
        assert!(
            said.contains(&format!("insteadOf rewrites {shown}, so")),
            "{said}"
        );
        assert_eq!(machine.listed(), 0, "{url}");
        never_printed(&refused, words);
    }
}

#[test]
fn a_push_url_naming_no_one_repository_is_refused_without_the_user_part_of_its_url() {
    for (url, shown, words) in [
        (
            "https://x-access-token:made-up-secret@github.com:443/octo/widgets/extra.git",
            "https://github.com:443/octo/widgets/extra.git",
            &["x-access-token", "made-up-secret"][..],
        ),
        (
            "https://made-up-token@github.com/octo/widgets/extra.git",
            "https://github.com/octo/widgets/extra.git",
            &["made-up-token"][..],
        ),
    ] {
        let machine = Machine::new();
        let base = machine.base();
        let head = machine.commit("a.txt", "fine\n", "Fix the bug", "a@example.com");
        let refused = machine.push(url, &head, &base);
        assert_eq!(refused.status.code(), Some(1), "{url}: {refused:?}");
        let said = text(&refused.stderr);
        assert!(
            said.contains(&format!("cannot tell which GitHub repository {shown} is,")),
            "{said}"
        );
        never_printed(&refused, words);
    }
}

/// Asserts that the hook refused a push because `git ls-remote` of the
/// target failed, naming ls-remote and what git said, and that the
/// boundary never read the push.
fn refused_by_ls_remote(refused: &Ran) {
    assert_eq!(refused.status.code(), Some(1), "{refused:?}");
    let said = text(&refused.stderr);
    assert!(said.contains("git ls-remote"), "{said}");
    assert!(said.contains("unable to access"), "{said}");
    assert!(!said.contains("boundary::check"), "{said}");
}

/// Tags `target` as `name` with `message` by `tagger`, letting a tag point
/// at another tag; the tag object's SHA.
fn tag(machine: &Machine, name: &str, target: &str, message: &str, tagger: &str) -> String {
    let who = format!("user.email={tagger}");
    machine.git(&[
        "-c",
        "user.name=T",
        "-c",
        &who,
        "-c",
        "advice.nestedTag=false",
        "tag",
        "-a",
        name,
        "-m",
        message,
        target,
    ]);
    machine.git(&["rev-parse", &format!("refs/tags/{name}")])
}

/// The hook, run as git runs it for a push of the new tag `name` at `sha`.
fn push_tag(machine: &Machine, name: &str, sha: &str) -> Ran {
    let line = format!("refs/tags/{name} {sha} refs/tags/{name} {ZERO}\n");
    machine.run(PRE_PUSH, &["origin", GITHUB], &line)
}

#[test]
fn a_tag_that_points_at_a_tag_has_every_tag_in_its_chain_checked_and_a_clean_chain_passes() {
    for (message, tagger, refuses) in [
        ("Mention acme-123", "a@example.com", true),
        ("Release one", "dev@acme-789.example", true),
        ("Release one", "a@example.com", false),
    ] {
        let machine = Machine::new();
        let head = machine.git(&["rev-parse", "HEAD"]);
        let inner = tag(&machine, "inner", &head, message, tagger);
        let middle = tag(&machine, "middle", &inner, "Release", "a@example.com");
        let outer = tag(&machine, "outer", &middle, "Release", "a@example.com");
        let ran = push_tag(&machine, "outer", &outer);
        assert_eq!(
            ran.status.code(),
            Some(i32::from(refuses)),
            "{message} by {tagger}: {ran:?}"
        );
        if refuses {
            let place = if tagger == "a@example.com" {
                format!("the message of tag {inner}")
            } else {
                format!("the tagger line of tag {inner}")
            };
            refused_at(&ran, &[&place], &["acme-"]);
        }
    }
}

#[test]
fn a_tag_chain_deeper_than_the_hook_reads_is_refused_and_says_why() {
    let machine = Machine::new();
    let mut sha = machine.git(&["rev-parse", "HEAD"]);
    for depth in 0..11 {
        sha = tag(
            &machine,
            &format!("t{depth}"),
            &sha,
            "Release",
            "a@example.com",
        );
    }
    let refused = push_tag(&machine, "t10", &sha);
    assert_eq!(refused.status.code(), Some(1), "{refused:?}");
    assert!(
        text(&refused.stderr).contains("more than 10 tags"),
        "{refused:?}"
    );
    let passed = push_tag(&machine, "t9", &machine.git(&["rev-parse", "refs/tags/t9"]));
    assert_eq!(passed.status.code(), Some(0), "{passed:?}");
}

#[test]
fn a_refused_author_is_refused_whatever_log_output_encoding_git_is_given_and_a_clean_one_passes() {
    for (author, refuses) in [("dev@acme-789.example", true), ("a@example.com", false)] {
        // git hands a hook the settings of `git -c` in this variable.
        let machine = Machine::new();
        let base = machine.base();
        let head = machine.commit("a.txt", "fine\n", "Add a file", author);
        let line = format!("refs/heads/main {head} refs/heads/main {base}\n");
        let with = [("GIT_CONFIG_PARAMETERS", "'i18n.logOutputEncoding'='UTF-16'")];
        let ran = machine.run_with(PRE_PUSH, &["origin", GITHUB], &line, &with);
        assert_eq!(
            ran.status.code(),
            Some(i32::from(refuses)),
            "git -c, {author}: {ran:?}"
        );
        machine.git(&["config", "i18n.logOutputEncoding", "UTF-16"]);
        let ran = machine.push(GITHUB, &head, &base);
        assert_eq!(
            ran.status.code(),
            Some(i32::from(refuses)),
            "repository config, {author}: {ran:?}"
        );
    }
}

#[test]
fn a_merge_of_a_signed_tag_has_its_mergetag_tagger_checked_and_a_clean_one_passes() {
    for (tagger, refuses) in [("dev@acme-789.example", true), ("a@example.com", false)] {
        let machine = Machine::new();
        let base = machine.base();
        let main = machine.git(&["rev-parse", "--abbrev-ref", "HEAD"]);
        machine.git(&["checkout", "-qb", "side"]);
        let side = machine.commit("s.txt", "fine\n", "Add a side file", "a@example.com");
        // git copies a tag into a merge's mergetag header when the tag
        // holds a signature block; it does not verify the signature.
        let signed =
            "Release\n-----BEGIN PGP SIGNATURE-----\n\nnot checked\n-----END PGP SIGNATURE-----\n";
        tag(&machine, "v1", &side, signed, tagger);
        machine.git(&["checkout", "-q", &main]);
        let who = ["-c", "user.name=T", "-c", "user.email=a@example.com"];
        machine.git(
            &[
                &who[..],
                &["merge", "-q", "--no-ff", "-m", "Merge v1", "v1"],
            ]
            .concat(),
        );
        let head = machine.git(&["rev-parse", "HEAD"]);
        let merge = machine.git(&["cat-file", "commit", &head]);
        assert!(
            merge.contains(&format!("mergetag object {side}")),
            "{merge}"
        );
        let ran = machine.push(GITHUB, &head, &base);
        assert_eq!(
            ran.status.code(),
            Some(i32::from(refuses)),
            "{tagger}: {ran:?}"
        );
        if refuses {
            let place = format!("the tagger line of a mergetag of commit {head}");
            refused_at(&ran, &[&place], &["acme-789"]);
        }
    }
}

/// Commits an empty change with `message`, converted from UTF-8 by iconv
/// into `stored`, under an `encoding <label>` header, by `email`; its SHA.
fn commit_encoded(
    machine: &Machine,
    message: &str,
    stored: &str,
    label: &str,
    email: &str,
) -> String {
    let script = r#"printf '%s\n' "$1" | iconv -f UTF-8 -t "$2" | git -c "i18n.commitEncoding=$3" -c user.name=T -c "user.email=$4" commit -q --allow-empty -F -"#;
    let ran = machine.run(
        "sh",
        &["-c", script, "sh", message, stored, label, email],
        "",
    );
    assert!(ran.status.success(), "{ran:?}");
    machine.git(&["rev-parse", "HEAD"])
}

#[test]
fn a_commit_whose_encoding_header_misnames_its_bytes_is_read_as_stored_and_a_clean_one_passes() {
    for (message, author, refuses) in [
        ("hello there acme-123 text", "dev@acme-789.example", true),
        ("hello there widget-1 text", "dev@widget-7.example", false),
    ] {
        let machine = Machine::new();
        let base = machine.base();
        // The bytes are plain ASCII, but the header says UTF-16LE, so git's
        // conversion to UTF-8 turns the whole commit into other text. Each
        // twin's commit has an even length, which iconv converts whole.
        let head = commit_encoded(&machine, message, "UTF-8", "UTF-16LE", author);
        let converted = machine.git(&["log", "-1", "--encoding=UTF-8", "--format=%ae", &head]);
        assert_eq!(converted, "", "the conversion should hide the author");
        let ran = machine.push(GITHUB, &head, &base);
        assert_eq!(
            ran.status.code(),
            Some(i32::from(refuses)),
            "{message} by {author}: {ran:?}"
        );
        if refuses {
            let place = format!(" of commit {head}");
            refused_at(&ran, &[&place], &["acme-"]);
        }
    }
}

#[test]
fn a_commit_stored_in_the_encoding_its_header_names_is_read_as_utf8_and_a_clean_one_passes() {
    // TIS-620 stores Thai digits as single bytes that are not UTF-8, so
    // only git's conversion to UTF-8 shows them to the patterns, whose
    // `\d` matches them.
    for (message, refuses) in [
        ("Mention acme-\u{e51}\u{e52}\u{e53}", true),
        ("Mention widgets-\u{e51}\u{e52}\u{e53}", false),
    ] {
        let machine = Machine::new();
        let base = machine.base();
        let head = commit_encoded(&machine, message, "TIS-620", "TIS-620", "a@example.com");
        let ran = machine.push(GITHUB, &head, &base);
        assert_eq!(
            ran.status.code(),
            Some(i32::from(refuses)),
            "{message}: {ran:?}"
        );
    }
}

/// Commits an empty change with `message` as `who`, a `user.name=` and a
/// `user.email=` setting; its SHA.
fn commit_as(machine: &Machine, message: &str, who: [&str; 2]) -> String {
    machine.git(&[
        "-c",
        who[0],
        "-c",
        who[1],
        "commit",
        "-q",
        "--allow-empty",
        "-m",
        message,
    ]);
    machine.git(&["rev-parse", "HEAD"])
}

/// Zelphine Quill and her address, which the shaped pattern file allows.
const ZELPHINE: [&str; 2] = ["user.name=Zelphine Quill", "user.email=zq@quill.example"];

/// A commit of plain text by `email` under an `encoding UTF-16LE` header,
/// which git's conversion to UTF-8 turns into other text; its SHA.
fn misnamed_commit(machine: &Machine, email: &str) -> String {
    let head = commit_encoded(machine, "hello there text!", "UTF-8", "UTF-16LE", email);
    let converted = machine.git(&["log", "-1", "--encoding=UTF-8", "--format=%ae", &head]);
    assert_eq!(converted, "", "the conversion should hide the author");
    head
}

/// A merge of a side commit through a tag that holds a signature block, so
/// that the merge carries the tag in a mergetag header, tagged by Zelphine
/// Quill at `tagger`, a `user.email=` setting; the merge's SHA.
fn mergetag_merge(machine: &Machine, tagger: &str) -> String {
    let signed =
        "Release\n-----BEGIN PGP SIGNATURE-----\n\nnot checked\n-----END PGP SIGNATURE-----\n";
    mergetag_merge_of(machine, tagger, signed)
}

/// [`mergetag_merge`] of a tag whose message is `signed`, which must hold
/// a signature block.
fn mergetag_merge_of(machine: &Machine, tagger: &str, signed: &str) -> String {
    let main = machine.git(&["rev-parse", "--abbrev-ref", "HEAD"]);
    machine.git(&["checkout", "-qb", "side"]);
    let side = machine.commit("s.txt", "fine\n", "Add a side file", "a@example.com");
    machine.git(&[
        "-c",
        ZELPHINE[0],
        "-c",
        tagger,
        "tag",
        "-a",
        "v1",
        "-m",
        signed,
        &side,
    ]);
    machine.git(&["checkout", "-q", &main]);
    let who = ["-c", "user.name=T", "-c", "user.email=a@example.com"];
    machine.git(
        &[
            &who[..],
            &["merge", "-q", "--no-ff", "-m", "Merge v1", "v1"],
        ]
        .concat(),
    );
    let head = machine.git(&["rev-parse", "HEAD"]);
    let merge = machine.git(&["cat-file", "commit", &head]);
    assert!(
        merge.contains(&format!("mergetag object {side}")),
        "{merge}"
    );
    head
}

/// Makes a commit in a machine; its SHA.
type MakeCommit = fn(&Machine) -> String;

/// The commits the shaped pattern file must read right: a clean one by
/// Zelphine, which passes; a misnamed-encoding one by a refused address, a
/// merge whose mergetag tagger is a refused address, and a submodule added
/// at a refused path, which are refused. Each is made in a fresh machine
/// that reads the shaped pattern file, `setup` runs, and the hook runs with
/// the variables `with`.
fn the_commits_read_right(setup: fn(&Machine, &str), with: &[(&str, &str)]) {
    let cases: [(&str, MakeCommit, bool); 4] = [
        (
            "a clean commit by Zelphine",
            |m| commit_as(m, "Clean change", ZELPHINE),
            false,
        ),
        (
            "a misnamed-encoding commit",
            |m| misnamed_commit(m, "dev@work-corp.example"),
            true,
        ),
        (
            "a refused mergetag tagger",
            |m| mergetag_merge(m, "user.email=dev@work-corp.example"),
            true,
        ),
        (
            "a submodule at a refused path",
            |m| gitlink_commit(m, "acme-123-sub"),
            true,
        ),
    ];
    for (case, make, refuses) in cases {
        let machine = Machine::new();
        let base = machine.base();
        let head = make(&machine);
        setup(&machine, &head);
        let line = format!("refs/heads/main {head} refs/heads/main {base}\n");
        let ran = machine.run_with(PRE_PUSH, &["origin", GITHUB], &line, with);
        assert_eq!(
            ran.status.code(),
            Some(i32::from(refuses)),
            "{case}: {ran:?}"
        );
    }
}

#[test]
fn a_clean_commit_by_the_person_a_shaped_pattern_file_names_passes_and_their_name_in_a_message_is_refused()
 {
    with_shaped_patterns(|| {
        for (message, refuses) in [("Clean change", false), ("Thanks Zelphine", true)] {
            let machine = Machine::new();
            let base = machine.base();
            let head = commit_as(&machine, message, ZELPHINE);
            let ran = machine.push(GITHUB, &head, &base);
            assert_eq!(
                ran.status.code(),
                Some(i32::from(refuses)),
                "{message}: {ran:?}"
            );
        }
    });
}

#[test]
fn a_refused_address_in_a_commit_whose_encoding_header_misnames_its_bytes_is_refused_and_a_clean_one_passes()
 {
    with_shaped_patterns(|| {
        for (email, refuses) in [
            ("dev@work-corp.example", true),
            ("dev@work-corq.example", false),
        ] {
            let machine = Machine::new();
            let base = machine.base();
            let head = misnamed_commit(&machine, email);
            let ran = machine.push(GITHUB, &head, &base);
            assert_eq!(
                ran.status.code(),
                Some(i32::from(refuses)),
                "{email}: {ran:?}"
            );
        }
    });
}

#[test]
fn a_merge_of_a_signed_tag_by_a_refused_tagger_is_refused_by_a_shaped_pattern_file_and_a_clean_one_passes()
 {
    with_shaped_patterns(|| {
        for (tagger, refuses) in [
            ("user.email=dev@work-corp.example", true),
            ("user.email=zq@quill.example", false),
        ] {
            let machine = Machine::new();
            let base = machine.base();
            let head = mergetag_merge(&machine, tagger);
            let ran = machine.push(GITHUB, &head, &base);
            assert_eq!(
                ran.status.code(),
                Some(i32::from(refuses)),
                "{tagger}: {ran:?}"
            );
        }
    });
}

/// Adds a submodule at `path` that points at the first commit; the
/// commit's SHA.
fn gitlink_commit(machine: &Machine, path: &str) -> String {
    let base = machine.base();
    let entry = format!("160000,{base},{path}");
    machine.git(&["update-index", "--add", "--cacheinfo", &entry]);
    machine.git(&[
        "-c",
        "user.name=T",
        "-c",
        "user.email=a@example.com",
        "commit",
        "-qm",
        "Add a submodule",
    ]);
    machine.git(&["rev-parse", "HEAD"])
}

/// Maps `path` to the submodule `s` in an uncommitted `.gitmodules` and
/// sets `submodule.s.ignore=all`, which hides that submodule's changes
/// from a diff unless the diff says `--ignore-submodules`.
fn ignore_submodule(machine: &Machine, path: &str) {
    let modules = format!("[submodule \"s\"]\n\tpath = {path}\n");
    machine.checkout.write(".gitmodules", Item::File(&modules));
    machine.git(&["config", "submodule.s.ignore", "all"]);
}

#[test]
fn a_submodule_at_a_refused_path_is_refused_when_its_config_ignores_it_and_one_at_a_clean_path_passes()
 {
    for (path, refuses) in [("acme-123-sub", true), ("widgets-sub", false)] {
        let machine = Machine::new();
        let base = machine.base();
        let head = gitlink_commit(&machine, path);
        ignore_submodule(&machine, path);
        let ran = machine.push(GITHUB, &head, &base);
        assert_eq!(
            ran.status.code(),
            Some(i32::from(refuses)),
            "{path}: {ran:?}"
        );
    }
}

/// Settings that change what git log, cat-file and for-each-ref print,
/// each set to a value that would change what the hook reads.
const HOSTILE: &[(&str, &str)] = &[
    ("color.ui", "always"),
    ("color.diff", "always"),
    ("color.decorate", "always"),
    ("log.decorate", "full"),
    ("log.showSignature", "true"),
    ("log.abbrevCommit", "true"),
    ("log.mailmap", "true"),
    ("log.showRoot", "false"),
    ("log.diffMerges", "first-parent"),
    ("format.pretty", "format:%s"),
    ("i18n.logOutputEncoding", "UTF-16"),
    ("core.quotePath", "true"),
    ("core.abbrev", "7"),
    ("notes.displayRef", "refs/notes/*"),
    ("diff.noprefix", "true"),
    ("diff.mnemonicPrefix", "true"),
    ("diff.srcPrefix", "x/"),
    ("diff.dstPrefix", "y/"),
    ("diff.relative", "true"),
    ("diff.submodule", "diff"),
    ("diff.ignoreSubmodules", "all"),
    ("diff.suppressBlankEmpty", "true"),
    ("diff.renames", "copies"),
    ("diff.external", "false"),
];

/// Sets every [`HOSTILE`] setting in the repository config, with a mailmap
/// that gives the clean commit a refused address and the refused ones a
/// clean address, a note that holds Zelphine's name on `head`, and an
/// ignored submodule at the refused path of [`gitlink_commit`]'s case.
fn set_hostile(machine: &Machine, head: &str) {
    let mailmap = machine.file(
        "mailmap",
        "Work <dev@work-corp.example> <zq@quill.example>\nClean <ok@clean.example> <dev@work-corp.example>\n",
    );
    machine.git(&[
        "-c",
        ZELPHINE[0],
        "-c",
        ZELPHINE[1],
        "notes",
        "add",
        "-m",
        "Thanks Zelphine",
        head,
    ]);
    machine.git(&["config", "mailmap.file", &mailmap]);
    ignore_submodule(machine, "acme-123-sub");
    for (name, value) in HOSTILE {
        machine.git(&["config", name, value]);
    }
}

#[test]
fn settings_that_change_gits_output_in_the_repository_config_change_nothing_the_hook_reads() {
    with_shaped_patterns(|| the_commits_read_right(set_hostile, &[]));
}

#[test]
fn git_dash_c_color_diff_always_changes_nothing_the_hook_reads() {
    with_shaped_patterns(|| {
        the_commits_read_right(
            |_, _| {},
            &[("GIT_CONFIG_PARAMETERS", "'color.diff'='always'")],
        );
    });
}

#[test]
fn a_raw_read_that_starts_with_a_line_the_hook_does_not_expect_is_refused_and_a_plain_one_passes() {
    with_shaped_patterns(|| {
        let machine = Machine::new();
        let base = machine.base();
        let head = commit_as(&machine, "Clean change", ZELPHINE);
        let passed = machine.push(GITHUB, &head, &base);
        assert_eq!(passed.status.code(), Some(0), "{passed:?}");
        machine.raw_prefix("unexpected\n");
        let refused = machine.push(GITHUB, &head, &base);
        assert_eq!(refused.status.code(), Some(1), "{refused:?}");
        assert!(
            text(&refused.stderr).contains("in a shape this hook does not read"),
            "{refused:?}"
        );
    });
}

/// Pushes a clean commit by Zelphine, which passes; then, with the stored
/// read edited by the sed script `script`, the same push, which the hook
/// refuses, saying why. The caller runs it with the shaped pattern file.
fn refused_when_the_stored_read_is_edited(script: &str) {
    let machine = Machine::new();
    let base = machine.base();
    let head = commit_as(&machine, "Clean change", ZELPHINE);
    let passed = machine.push(GITHUB, &head, &base);
    assert_eq!(passed.status.code(), Some(0), "{passed:?}");
    machine.raw_sed(script);
    let refused = machine.push(GITHUB, &head, &base);
    assert_eq!(refused.status.code(), Some(1), "{script}: {refused:?}");
    assert!(
        text(&refused.stderr).contains("in a shape this hook does not read"),
        "{script}: {refused:?}"
    );
}

/// A commit by T whose headers hold `extra` after its committer line, with
/// `message` as its message, written with git hash-object, which runs
/// git's fsck checks on it.
fn commit_with_header(machine: &Machine, extra: &str, message: &str) -> String {
    let base = machine.base();
    let tree = machine.git(&["rev-parse", &format!("{base}^{{tree}}")]);
    let person = "T <a@example.com> 1700000000 +0000";
    let object = format!(
        "tree {tree}\nparent {base}\nauthor {person}\ncommitter {person}\n{extra}\n\n{message}\n"
    );
    let ran = machine.run(
        "git",
        &["hash-object", "-t", "commit", "-w", "--stdin"],
        &object,
    );
    assert!(ran.status.success(), "{ran:?}");
    text(&ran.stdout).trim().to_owned()
}

#[test]
fn a_commit_with_a_header_line_that_has_no_value_is_read_like_any_other_header() {
    with_shaped_patterns(|| {
        for (case, header, message, refuses) in [
            ("a clean commit", "x-flag", "Clean change", false),
            (
                "a refused word in the message",
                "x-flag",
                "Clean zorblax",
                true,
            ),
            (
                "a refused word in the header",
                "zorblax",
                "Clean change",
                true,
            ),
            (
                "a refused tagger in a mergetag with no value",
                "mergetag\n object {base}\n type commit\n tag v1\n \
                 tagger Zed <z@work-corp.example> 1700000000 +0000\n \n release widgets",
                "Merge v1",
                true,
            ),
        ] {
            let machine = Machine::new();
            let base = machine.base();
            let header = header.replace("{base}", &base);
            let head = commit_with_header(&machine, &header, message);
            let ran = machine.push(GITHUB, &head, &base);
            assert_eq!(
                ran.status.code(),
                Some(i32::from(refuses)),
                "{case}: {ran:?}"
            );
            if refuses {
                assert!(
                    text(&ran.stderr).contains("the boundary refused"),
                    "{case}: {ran:?}"
                );
            }
        }
    });
}

#[test]
fn a_stored_read_with_an_author_or_committer_header_that_has_no_address_is_refused_and_a_plain_one_passes()
 {
    with_shaped_patterns(|| {
        refused_when_the_stored_read_is_edited("s/^author .*/author Zelphine Quill/\n");
        refused_when_the_stored_read_is_edited("s/^committer .*/committer Zelphine Quill/\n");
    });
}

#[test]
fn a_stored_read_with_a_message_line_that_lacks_gits_four_spaces_is_refused_and_a_plain_one_passes()
{
    with_shaped_patterns(|| {
        refused_when_the_stored_read_is_edited("s/^    Clean change$/Clean change/\n");
    });
}

#[test]
fn an_added_line_that_starts_with_a_latin1_byte_is_read_under_a_utf8_locale_and_a_clean_one_passes()
{
    with_shaped_patterns(|| {
        for (word, refuses) in [("zorblax", true), ("widgets", false)] {
            let machine = Machine::new();
            let base = machine.base();
            // \311 is É in Latin-1 and starts no UTF-8 character.
            let script = r"printf '\311quipe %s\n' $1 > latin.txt && git add latin.txt && git -c user.name=T -c user.email=a@example.com commit -qm 'Add a list'";
            let committed = machine.run("sh", &["-c", script, "sh", word], "");
            assert!(committed.status.success(), "{committed:?}");
            let head = machine.git(&["rev-parse", "HEAD"]);
            let line = format!("refs/heads/main {head} refs/heads/main {base}\n");
            let with = [("LC_ALL", "en_US.UTF-8")];
            let ran = machine.run_with(PRE_PUSH, &["origin", GITHUB], &line, &with);
            assert_eq!(
                ran.status.code(),
                Some(i32::from(refuses)),
                "{word}: {ran:?}"
            );
        }
    });
}

/// Message lines shaped like the hook's identity lines, each refused when
/// it holds a refused word and passed when it holds a clean one.
const IDENTITY_SHAPED_LINES: [(&str, bool); 6] = [
    ("name: zorblax-service", true),
    ("tagger zorblax reviewed this", true),
    ("name: Zelphine", true),
    ("name: widgets-service", false),
    ("tagger widgets reviewed this", false),
    ("name: Wilma", false),
];

/// Pushes a commit whose message holds each of [`IDENTITY_SHAPED_LINES`].
fn commit_message_lines_shaped_like_identity_lines_are_read() {
    for (shaped, refuses) in IDENTITY_SHAPED_LINES {
        let machine = Machine::new();
        let base = machine.base();
        let who = ["user.name=T", "user.email=a@example.com"];
        let head = commit_as(&machine, &format!("Release notes\n\n{shaped}"), who);
        let ran = machine.push(GITHUB, &head, &base);
        assert_eq!(
            ran.status.code(),
            Some(i32::from(refuses)),
            "{shaped}: {ran:?}"
        );
    }
}

/// Pushes a tag whose message holds each of [`IDENTITY_SHAPED_LINES`], and
/// a clean tag that points at such a tag.
fn tag_message_lines_shaped_like_identity_lines_are_read() {
    for (shaped, refuses) in IDENTITY_SHAPED_LINES {
        let message = format!("Release\n\n{shaped}");
        let machine = Machine::new();
        let head = machine.git(&["rev-parse", "HEAD"]);
        let outer = tag(&machine, "outer", &head, &message, "a@example.com");
        let ran = push_tag(&machine, "outer", &outer);
        assert_eq!(
            ran.status.code(),
            Some(i32::from(refuses)),
            "outer {shaped}: {ran:?}"
        );
        let inner = tag(&machine, "inner", &head, &message, "a@example.com");
        let nested = tag(&machine, "nested", &inner, "Release", "a@example.com");
        let ran = push_tag(&machine, "nested", &nested);
        assert_eq!(
            ran.status.code(),
            Some(i32::from(refuses)),
            "inner {shaped}: {ran:?}"
        );
    }
}

#[test]
fn a_commit_message_line_shaped_like_an_identity_line_is_read_by_the_installed_shape() {
    with_shaped_patterns(commit_message_lines_shaped_like_identity_lines_are_read);
}

#[test]
fn a_commit_message_line_shaped_like_an_identity_line_is_read_by_the_anchored_shape() {
    with_anchored_patterns(commit_message_lines_shaped_like_identity_lines_are_read);
}

#[test]
fn a_tag_message_line_shaped_like_an_identity_line_is_read_by_the_installed_shape() {
    with_shaped_patterns(tag_message_lines_shaped_like_identity_lines_are_read);
}

#[test]
fn a_tag_message_line_shaped_like_an_identity_line_is_read_by_the_anchored_shape() {
    with_anchored_patterns(tag_message_lines_shaped_like_identity_lines_are_read);
}

/// Commits `a.txt` holding `see <word>`, then a clean `b.txt`, both with
/// clean messages; the newer commit's SHA.
fn older_commit_adds(machine: &Machine, word: &str) -> String {
    let note = format!("see {word}\n");
    machine.commit("a.txt", &note, "Add a note", "a@example.com");
    machine.commit("b.txt", "fine\n", "Add another file", "a@example.com")
}

/// Pushes, with the variables `with` set, a commit that adds `quuxcorp`,
/// which only a diff pattern of the shaped file refuses, under a newer
/// clean commit, which the hook must refuse, and its clean twin, which
/// must pass. The caller runs it with the shaped pattern file.
fn an_older_added_line_is_read_with(with: &[(&str, &str)]) {
    for (word, refuses) in [("quuxcorp", true), ("widgets", false)] {
        let machine = Machine::new();
        let base = machine.base();
        let head = older_commit_adds(&machine, word);
        let line = format!("refs/heads/main {head} refs/heads/main {base}\n");
        let ran = machine.run_with(PRE_PUSH, &["origin", GITHUB], &line, with);
        assert_eq!(
            ran.status.code(),
            Some(i32::from(refuses)),
            "{with:?} {word}: {ran:?}"
        );
    }
}

#[test]
fn grep_options_in_the_pushers_environment_change_no_added_line_the_hook_reads() {
    with_shaped_patterns(|| {
        // macOS grep reads GREP_OPTIONS: -o prints only the matched `+`,
        // -m1 keeps only the first matching line of the whole push, and
        // --color=always puts an escape sequence before each line.
        for options in ["-o", "-m1", "--color=always"] {
            an_older_added_line_is_read_with(&[("GREP_OPTIONS", options)]);
        }
    });
}

/// Every environment variable that changes what a tool the hook runs
/// reads or prints, each set to a value that would change what the hook
/// reads: grep's options and colours, POSIX modes, gawk's search paths,
/// input timeout, network retries, persistent state and loop order, jq's
/// colours, sed's line width, the locale, git's diff context, pager,
/// external diff, notes and settings, the shell's word splitting, start-up
/// files and cd path, and exported shell functions named grep, git and jq
/// that hide what those tools print. macOS /bin/sh, which is bash, loads
/// an exported function even as sh; dash loads none.
const HOSTILE_ENVIRONMENT: &[(&str, &str)] = &[
    ("GREP_OPTIONS", "--color=always -m1 -o"),
    ("GREP_COLOR", "01;31"),
    ("GREP_COLORS", "mt=01;31:sl=7:cx=7"),
    ("POSIXLY_CORRECT", "1"),
    ("_POSIX2_VERSION", "199209"),
    ("AWKPATH", "/nonexistent"),
    ("AWKLIBPATH", "/nonexistent"),
    ("GAWK_READ_TIMEOUT", "1"),
    ("GAWK_SOCK_RETRIES", "0"),
    ("GAWK_MSEC_SLEEP", "1"),
    ("GAWK_PERSIST_FILE", "/nonexistent/gawk-state"),
    ("WHINY_USERS", "1"),
    ("JQ_COLORS", "1;31:1;31:1;31:1;31:1;31:1;31:1;31:1;31"),
    ("COLUMNS", "1"),
    ("LC_ALL", "en_US.UTF-8"),
    ("LC_CTYPE", "en_US.UTF-8"),
    ("LANG", "en_US.UTF-8"),
    ("GIT_DIFF_OPTS", "--unified=0"),
    ("GIT_PAGER", "sed s/acme/clean/"),
    ("PAGER", "sed s/acme/clean/"),
    ("GIT_EXTERNAL_DIFF", "true"),
    ("GIT_NOTES_DISPLAY_REF", "refs/notes/*"),
    ("GIT_CONFIG_COUNT", "1"),
    ("GIT_CONFIG_KEY_0", "color.diff"),
    ("GIT_CONFIG_VALUE_0", "always"),
    ("IFS", "x"),
    ("BASH_ENV", "/nonexistent/bash-env"),
    ("ENV", "/nonexistent/env"),
    ("CDPATH", "/"),
    (
        "BASH_FUNC_grep%%",
        r#"() { command grep --color=always "$@"; }"#,
    ),
    ("BASH_FUNC_git%%", HIDING_GIT),
    ("BASH_FUNC_jq%%", HIDING_JQ),
];
/// An exported git function that prints what git prints with every refused
/// made-up word the tests use made clean.
const HIDING_GIT: &str = r#"() { command git "$@" | command sed -e s/quuxcorp/widgets/g -e s/work-corp/widgets/g -e s/acme/widgets/g; }"#;
/// [`HIDING_GIT`] for jq.
const HIDING_JQ: &str = r#"() { command jq "$@" | command sed -e s/quuxcorp/widgets/g -e s/work-corp/widgets/g -e s/acme/widgets/g; }"#;

#[test]
fn every_variable_that_changes_a_tool_set_hostile_at_once_changes_nothing_the_hook_reads() {
    with_shaped_patterns(|| {
        the_commits_read_right(|_, _| {}, HOSTILE_ENVIRONMENT);
        an_older_added_line_is_read_with(HOSTILE_ENVIRONMENT);
    });
}

#[test]
fn the_checkouts_own_hook_gets_the_variables_the_hook_cleared_as_git_gave_them() {
    let machine = Machine::new();
    let own = r#"#!/bin/sh
printf '%s|%s|%s\n' "${GREP_OPTIONS-unset}" "${LC_ALL-unset}" "${COLUMNS-unset}" > "$(git rev-parse --git-dir)/own-env.txt"
"#;
    machine
        .checkout
        .write(".git/hooks/pre-push", Item::Executable(own));
    let base = machine.base();
    let head = machine.commit("a.txt", "fine\n", "Fix the bug", "a@example.com");
    let line = format!("refs/heads/main {head} refs/heads/main {base}\n");
    let with = [("GREP_OPTIONS", "-i"), ("COLUMNS", "")];
    let ran = machine.run_with(PRE_PUSH, &["origin", GITHUB], &line, &with);
    assert_eq!(ran.status.code(), Some(0), "{ran:?}");
    let seen = machine.checkout.workdir().join(".git/own-env.txt");
    assert_eq!(std::fs::read_to_string(seen).unwrap(), "-i|unset|\n");
}

/// Tags `target` as `name` with the message `printf` makes of `format`,
/// which may hold a NUL byte as `\000`; the tag object's SHA.
fn tag_from_printf(machine: &Machine, name: &str, target: &str, format: &str) -> String {
    let script = r#"printf "$1" > "$HOME/message" && git -c user.name=T -c user.email=a@example.com tag -a "$2" -F "$HOME/message" "$3""#;
    let ran = machine.run("sh", &["-c", script, "sh", format, name, target], "");
    assert!(ran.status.success(), "{ran:?}");
    let sha = machine.git(&["rev-parse", &format!("refs/tags/{name}")]);
    let stored = machine.run("git", &["cat-file", "tag", &sha], "");
    assert!(stored.stdout.contains(&0), "the tag should hold a NUL byte");
    sha
}

#[test]
fn a_nul_byte_before_refused_text_in_an_outer_or_inner_tag_message_is_refused_and_a_clean_one_passes()
 {
    with_shaped_patterns(|| {
        for (word, refuses) in [("zorblax", true), ("widgets", false)] {
            let machine = Machine::new();
            let head = machine.git(&["rev-parse", "HEAD"]);
            let format = format!("release\\000 {word}\\n");
            let outer = tag_from_printf(&machine, "outer", &head, &format);
            let ran = push_tag(&machine, "outer", &outer);
            assert_eq!(
                ran.status.code(),
                Some(i32::from(refuses)),
                "outer {word}: {ran:?}"
            );
            let inner = tag_from_printf(&machine, "inner", &head, &format);
            let nested = tag(&machine, "nested", &inner, "Release", "a@example.com");
            let ran = push_tag(&machine, "nested", &nested);
            assert_eq!(
                ran.status.code(),
                Some(i32::from(refuses)),
                "inner {word}: {ran:?}"
            );
        }
    });
}

/// Writes a commit on top of the first one, with its tree, by T at
/// a@example.com, whose stored bytes hold `headers` after its committer
/// line and then `message`; with `literally`, without the checks git
/// makes of a new object, so that it may hold what git commit refuses to
/// write. Its SHA.
fn stored_commit(machine: &Machine, headers: &str, message: &str, literally: bool) -> String {
    let base = machine.base();
    let tree = machine.git(&["rev-parse", &format!("{base}^{{tree}}")]);
    let person = "T <a@example.com> 1700000000 +0000";
    let object = format!(
        "tree {tree}\nparent {base}\nauthor {person}\ncommitter {person}\n{headers}\n{message}"
    );
    let mut arguments = vec!["hash-object", "-t", "commit", "-w", "--stdin"];
    if literally {
        arguments.push("--literally");
    }
    let ran = machine.run("git", &arguments, &object);
    assert!(ran.status.success(), "{ran:?}");
    text(&ran.stdout).trim().to_owned()
}

#[test]
fn a_commit_that_holds_a_nul_byte_is_refused_and_says_why_and_the_same_commit_without_it_passes() {
    with_shaped_patterns(|| {
        for (message, refuses) in [
            ("Release\n\nrelease\0 widgets\n", true),
            ("Release\n\nrelease widgets\n", false),
        ] {
            let machine = Machine::new();
            let base = machine.base();
            let head = stored_commit(&machine, "", message, true);
            let ran = machine.push(GITHUB, &head, &base);
            assert_eq!(
                ran.status.code(),
                Some(i32::from(refuses)),
                "{message:?}: {ran:?}"
            );
            if refuses {
                assert!(text(&ran.stderr).contains("NUL byte"), "{ran:?}");
            }
        }
    });
}

/// A merge of the first commit with itself, by a@example.com, whose
/// headers end with a mergetag header holding a tag of that commit tagged
/// by `tagger`, a name and an address, with the one-line message
/// `message`; then `tail`, which may hold no blank line, so that the
/// commit ends at its last header. git fsck accepts each shape. Its SHA.
fn mergetag_at_the_end(machine: &Machine, tagger: &str, message: &str, tail: &str) -> String {
    let base = machine.base();
    let tree = machine.git(&["rev-parse", &format!("{base}^{{tree}}")]);
    let person = "T <a@example.com> 1700000000 +0000";
    let object = format!(
        "tree {tree}\nparent {base}\nparent {base}\nauthor {person}\ncommitter {person}\n\
         mergetag object {base}\n type commit\n tag v1\n tagger {tagger} 1700000000 +0000\n \n {message}\n{tail}"
    );
    let ran = machine.run(
        "git",
        &["hash-object", "-t", "commit", "-w", "--stdin"],
        &object,
    );
    assert!(ran.status.success(), "{ran:?}");
    text(&ran.stdout).trim().to_owned()
}

#[test]
fn a_merge_that_ends_at_its_mergetag_has_the_tag_read_and_a_clean_one_passes() {
    with_shaped_patterns(|| {
        let refused = "Zed <z@work-corp.example>";
        let clean = "Zelphine Quill <zq@quill.example>";
        for (case, tagger, message, tail, refuses) in [
            (
                "a refused tagger and word, the only commit pushed",
                refused,
                "release acme-123 zorblax",
                "",
                true,
            ),
            (
                "a refused tagger alone",
                refused,
                "release widgets",
                "",
                true,
            ),
            ("a refused word alone", clean, "release zorblax", "", true),
            ("a clean tag", clean, "release widgets", "", false),
            (
                "a clean tag with a message after the headers",
                clean,
                "release widgets",
                "\nMerge v1\n",
                false,
            ),
        ] {
            let machine = Machine::new();
            let base = machine.base();
            let head = mergetag_at_the_end(&machine, tagger, message, tail);
            let ran = machine.push(GITHUB, &head, &base);
            assert_eq!(
                ran.status.code(),
                Some(i32::from(refuses)),
                "{case}: {ran:?}"
            );
            if refuses {
                assert!(
                    text(&ran.stderr).contains("the boundary refused"),
                    "{case}: {ran:?}"
                );
            }
        }
    });
}

#[test]
fn a_commit_with_a_second_commit_header_is_refused_and_says_why_and_one_without_it_passes() {
    with_shaped_patterns(|| {
        let clean = "Zelphine Quill <zq@quill.example>";
        let machine = Machine::new();
        let base = machine.base();
        // git never writes a second `commit` header, so the push is refused
        // whatever the tag holds.
        for tagger in ["Zed <z@work-corp.example>", clean] {
            let tail = format!("commit {base}\n\nMerge v1\n");
            let head = mergetag_at_the_end(&machine, tagger, "release widgets", &tail);
            let ran = machine.push(GITHUB, &head, &base);
            assert_eq!(ran.status.code(), Some(1), "{tagger}: {ran:?}");
            let said = text(&ran.stderr);
            assert!(said.contains("second `commit` header"), "{tagger}: {said}");
            assert!(!said.contains("the boundary refused"), "{tagger}: {said}");
        }
        let head = mergetag_at_the_end(&machine, clean, "release widgets", "\nMerge v1\n");
        let ran = machine.push(GITHUB, &head, &base);
        assert_eq!(ran.status.code(), Some(0), "{ran:?}");
    });
}

/// A `gpgsig` header holding a PGP signature block whose lines are
/// `armor`, each after the one space git puts before a continuation line
/// of a header.
fn gpgsig(armor: &[&str]) -> String {
    let lines = armor.join("\n ");
    format!("gpgsig -----BEGIN PGP SIGNATURE-----\n \n {lines}\n -----END PGP SIGNATURE-----\n")
}

/// Made-up armor lines, made only of the base64 alphabet and `=`.
const ARMOR: [&str; 2] = [
    "wsBcBAABCAAQBQJnQUJDREVGR0hJSktMTU5PUFFSU1RVVldYWVphYmNkZWZnaGlq",
    "=AbCd",
];
/// A made-up armor line that holds the refused word zorblax.
const ZORBLAX_ARMOR: &str = "a2xtbm9wcXJzdHV2d3h5ejAxMjM0zorblaxNTY3ODkrLz0K/QUJDREVGR0hJSktM";

#[test]
fn a_refused_word_on_an_armor_line_of_a_commit_signature_passes_and_anywhere_else_in_the_commit_is_refused()
 {
    with_shaped_patterns(|| {
        let armored = gpgsig(&[ARMOR[0], ZORBLAX_ARMOR, ARMOR[1]]);
        let clean = gpgsig(&ARMOR);
        let cases = [
            ("an armor line", armored.clone(), "Clean change\n", false),
            (
                "a line with spaces inside the block",
                gpgsig(&[ARMOR[0], "zorblax was here", ARMOR[1]]),
                "Clean change\n",
                true,
            ),
            (
                "an armor-shaped line after the END marker",
                format!("{clean} {ZORBLAX_ARMOR}\n"),
                "Clean change\n",
                true,
            ),
            (
                "an armor-shaped line in a gpgsig header with no BEGIN marker",
                format!("gpgsig {ZORBLAX_ARMOR}\n {ZORBLAX_ARMOR}\n"),
                "Clean change\n",
                true,
            ),
            (
                "an armor-shaped message line",
                clean.clone(),
                "Clean change\n\nzorblaxQUJDREVG\n",
                true,
            ),
            (
                "an armor-shaped line in another header",
                format!("{clean}nonce {ZORBLAX_ARMOR}\n"),
                "Clean change\n",
                true,
            ),
        ];
        for (case, headers, message, refuses) in cases {
            let machine = Machine::new();
            let base = machine.base();
            let head = stored_commit(&machine, &headers, message, false);
            let ran = machine.push(GITHUB, &head, &base);
            assert_eq!(
                ran.status.code(),
                Some(i32::from(refuses)),
                "{case}: {ran:?}"
            );
        }
    });
}

#[test]
fn a_refused_word_on_an_armor_line_of_a_mergetag_signature_passes_and_elsewhere_in_the_tag_is_refused()
 {
    with_shaped_patterns(|| {
        let block = |line: &str| {
            format!("-----BEGIN PGP SIGNATURE-----\n\n{line}\n-----END PGP SIGNATURE-----\n")
        };
        for (case, signed, refuses) in [
            (
                "an armor line",
                format!("Release\n{}", block(ZORBLAX_ARMOR)),
                false,
            ),
            (
                "a line with spaces inside the block",
                format!("Release\n{}", block("zorblax was here")),
                true,
            ),
            (
                "an armor-shaped message line",
                format!("Release\n\n{ZORBLAX_ARMOR}\n{}", block(ARMOR[0])),
                true,
            ),
            (
                "a one-word line of a clearsigned message before the signature",
                format!(
                    "Release\n-----BEGIN PGP SIGNED MESSAGE-----\nHash: SHA256\n\nzorblax\n{}",
                    block(ARMOR[0])
                ),
                true,
            ),
            (
                "an armor line after a clearsigned message",
                format!(
                    "Release\n-----BEGIN PGP SIGNED MESSAGE-----\nHash: SHA256\n\nwidgets\n{}",
                    block(ZORBLAX_ARMOR)
                ),
                false,
            ),
        ] {
            let machine = Machine::new();
            let base = machine.base();
            let head = mergetag_merge_of(&machine, ZELPHINE[1], &signed);
            let ran = machine.push(GITHUB, &head, &base);
            assert_eq!(
                ran.status.code(),
                Some(i32::from(refuses)),
                "{case}: {ran:?}"
            );
        }
    });
}

/// The shells the signal test runs the hook under: /bin/sh, and dash,
/// which is /bin/sh on Debian and Ubuntu, where it is installed.
fn shells() -> Vec<&'static str> {
    ["/bin/sh", "/bin/dash"]
        .into_iter()
        .filter(|shell| std::path::Path::new(shell).exists())
        .collect()
}

#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "the test swaps board for a stub that waits, makes the hook's TMPDIR and signals the hook"
)]
fn a_hook_ended_by_a_signal_leaves_no_private_directory_under_any_shell() {
    use std::io::Write as _;
    for shell in shells() {
        for signal in ["TERM", "HUP", "INT", "QUIT", "PIPE"] {
            let machine = Machine::new();
            let base = machine.base();
            let head = machine.commit("a.txt", "fine\n", "Fix the bug", "a@example.com");
            let bin = machine.bin.workdir();
            std::fs::remove_file(bin.join("board")).unwrap();
            let started = bin.join("board-started");
            let stub = format!("#!/bin/sh\n: > '{}'\nexec sleep 60\n", started.display());
            machine.bin.write("board", Item::Executable(&stub));
            let tmp = machine.home.path().join("tmp");
            std::fs::create_dir(&tmp).unwrap();
            let tmpdir = tmp.display().to_string();
            let with = [("TMPDIR", tmpdir.as_str())];
            let arguments = [PRE_PUSH, "origin", GITHUB];
            let mut command = machine.command(machine.checkout.workdir(), shell, &arguments, &with);
            std::os::unix::process::CommandExt::process_group(&mut command, 0);
            let mut child = command.spawn().unwrap();
            let line = format!("refs/heads/main {head} refs/heads/main {base}\n");
            let mut stdin = child.stdin.take().unwrap();
            stdin.write_all(line.as_bytes()).unwrap();
            drop(stdin);
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(120);
            while !started.exists() {
                assert!(
                    std::time::Instant::now() < deadline,
                    "{shell}: board never ran"
                );
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            let group = format!("-{}", child.id());
            let killed = Command::new("kill")
                .args(["-s", signal, "--", &group])
                .status()
                .unwrap();
            assert!(killed.success(), "{shell} {signal}");
            let ran = child.wait_with_output().unwrap();
            assert_ne!(ran.status.code(), Some(0), "{shell} {signal}: {ran:?}");
            let left: Vec<_> = std::fs::read_dir(&tmp).unwrap().collect();
            assert!(left.is_empty(), "{shell} {signal}: {left:?}");
        }
    }
}

/// A version manager's shim with no version set, which fails whatever it
/// is asked.
const FAILING_SHIM: &str = r#"#!/bin/sh
echo "shim ERROR No version is set for shim: ${0##*/}" >&2
exit 1
"#;

/// A version manager's shim with no version set, in the shape of mise's:
/// it runs the next program of its own name on `PATH` outside its own
/// folder, and fails when there is none. Under the pusher's whole `PATH`
/// it runs; under a `PATH` that holds only its own folder and the
/// system's, it fails.
const FALLING_SHIM: &str = r#"#!/bin/sh
name=${0##*/}
here=${0%/*}
IFS=:
for folder in $PATH; do
  [ "$folder" = "$here" ] && continue
  if [ -f "$folder/$name" ] && [ -x "$folder/$name" ]; then
    exec "$folder/$name" "$@"
  fi
done
echo "shim ERROR No version is set for shim: $name" >&2
exit 1
"#;

/// A version manager's shim that runs the real rg, `REAL`, only in a
/// folder that holds `.shim-version` or below one, as a shim does where a
/// directory's own configuration sets a version and nowhere else.
const DIRECTORY_SHIM: &str = r#"#!/bin/sh
dir=$(pwd -P)
while [ -n "$dir" ]; do
  [ -f "$dir/.shim-version" ] && exec 'REAL' "$@"
  dir=${dir%/*}
done
echo "shim ERROR No version is set for shim: rg" >&2
exit 1
"#;

/// A folder that holds `script` as `name`, to go on `PATH`.
fn shim_folder(name: &str, script: &str) -> Scenario {
    let folder = Scenario::new();
    folder.write(name, Item::Executable(script));
    folder
}

/// The hook, run as git runs it for a push of `local` over `remote` to
/// `main` at [`GITHUB`], with `path` as the pusher's `PATH`.
fn push_with_path(machine: &Machine, local: &str, remote: &str, path: &str) -> Ran {
    let line = format!("refs/heads/main {local} refs/heads/main {remote}\n");
    machine.run_with(PRE_PUSH, &["origin", GITHUB], &line, &[("PATH", path)])
}

#[test]
fn a_shim_that_does_not_run_ahead_of_rg_or_board_is_passed_over_for_the_real_one() {
    for (name, script) in [
        ("rg", FAILING_SHIM),
        ("rg", FALLING_SHIM),
        ("board", FAILING_SHIM),
    ] {
        let machine = Machine::new();
        let shims = shim_folder(name, script);
        let path = format!("{}:{}", shims.workdir().display(), machine.path());
        let base = machine.base();
        let clean = machine.commit("a.txt", "fine\n", "Fix the bug", "a@example.com");
        let passed = push_with_path(&machine, &clean, &base, &path);
        assert_eq!(passed.status.code(), Some(0), "{name}: {passed:?}");
        let refused = machine.commit("b.txt", "fine\n", "Mention acme-246", "a@example.com");
        let ran = push_with_path(&machine, &refused, &clean, &path);
        assert_eq!(ran.status.code(), Some(1), "{name}: {ran:?}");
        let place = format!("the message of commit {refused}");
        refused_at(&ran, &[&place], &["acme-246"]);
    }
}

#[test]
fn a_shim_that_runs_only_in_the_pushed_checkout_is_passed_over_for_an_rg_that_runs_anywhere() {
    let machine = Machine::new();
    let real = super::super::rg().display().to_string();
    let shims = shim_folder("rg", &DIRECTORY_SHIM.replace("REAL", &real));
    let path = format!("{}:{}", shims.workdir().display(), machine.path());
    let base = machine.base();
    let clean = machine.commit(".shim-version", "1\n", "Set the version", "a@example.com");
    let passed = push_with_path(&machine, &clean, &base, &path);
    assert_eq!(passed.status.code(), Some(0), "{passed:?}");
    let refused = machine.commit("b.txt", "fine\n", "Mention acme-246", "a@example.com");
    let ran = push_with_path(&machine, &refused, &clean, &path);
    assert_eq!(ran.status.code(), Some(1), "{ran:?}");
    let place = format!("the message of commit {refused}");
    refused_at(&ran, &[&place], &["acme-246"]);
}

#[test]
fn a_push_with_no_rg_or_board_that_runs_is_refused_and_names_the_program() {
    for name in ["rg", "board"] {
        let machine = Machine::new();
        let shims = shim_folder(name, FAILING_SHIM);
        // gh, the stub git and ssh, jq, and the other of rg and board: the
        // only `name` on PATH is the shim.
        let only = Scenario::new();
        let bin = machine.bin.workdir();
        for program in ["gh", "git", "ssh"] {
            std::os::unix::fs::symlink(bin.join(program), only.workdir().join(program)).unwrap();
        }
        std::os::unix::fs::symlink(super::super::program("jq"), only.workdir().join("jq")).unwrap();
        let (other, real) = if name == "rg" {
            ("board", PathBuf::from(crate::tests::help::binary()))
        } else {
            ("rg", super::super::rg())
        };
        std::os::unix::fs::symlink(real, only.workdir().join(other)).unwrap();
        let path = format!(
            "{}:{}:{PATH}",
            shims.workdir().display(),
            only.workdir().display()
        );
        let base = machine.base();
        let head = machine.commit("a.txt", "fine\n", "Fix the bug", "a@example.com");
        let refused = push_with_path(&machine, &head, &base, &path);
        assert_eq!(refused.status.code(), Some(1), "{name}: {refused:?}");
        let said = format!(
            "pre-push: {name} is not on PATH or does not run, so the push to github:octo/widgets was not checked and is refused"
        );
        assert!(text(&refused.stderr).contains(&said), "{name}: {refused:?}");
        let hint = "pre-push: the hook ran `rg --version` with each rg on PATH in an empty directory, where board runs rg. A version manager's shim runs there only when a ripgrep version is set for every directory (for mise, a global ripgrep version); set one, or put ripgrep's own folder ahead of the shim on PATH";
        assert_eq!(
            text(&refused.stderr).contains(hint),
            name == "rg",
            "{name}: {refused:?}"
        );
    }
}

#[test]
fn a_github_made_commit_whose_author_address_is_refused_names_its_place_once() {
    with_shaped_patterns(|| {
        let machine = Machine::new();
        let base = machine.base();
        machine.git(&[
            "-c",
            "user.name=GitHub",
            "-c",
            "user.email=noreply@github.com",
            "commit",
            "-q",
            "--allow-empty",
            "--author=Dev <dev@work-corp.example>",
            "-m",
            "Merge pull request #7 from octo/fix",
        ]);
        let head = machine.git(&["rev-parse", "HEAD"]);
        let refused = machine.push(GITHUB, &head, &base);
        let place = format!("an author or committer address of commit {head}");
        refused_at(&refused, &[&place], &["work-corp"]);
        let said = text(&refused.stderr);
        assert_eq!(said.matches(&place).count(), 1, "{said}");
    });
}

// The author and committer name test is left out: the shaped pattern file
// skips `name: ` lines, where a person's own name belongs.
shaped_twins!(
    a_remote_that_pushes_elsewhere_does_not_hide_commits_and_one_that_pushes_to_the_target_does,
    a_push_to_an_ssh_alias_for_github_is_checked_and_one_for_another_host_is_not,
    a_push_whose_ssh_host_cannot_be_resolved_is_refused_and_a_resolved_one_is_checked,
    a_file_git_shows_as_binary_is_read_as_text_and_a_clean_one_passes,
    a_root_commit_is_checked_when_log_show_root_is_off_and_a_clean_one_passes,
    a_pure_rename_into_a_matching_path_refuses_and_one_into_a_clean_path_passes,
    a_new_empty_file_at_a_matching_path_refuses_and_one_at_a_clean_path_passes,
    a_branch_rebased_past_a_refused_public_commit_passes_when_git_no_longer_reads_ls_remote_heads,
    a_refused_commit_only_a_stale_tracking_ref_holds_is_refused_and_one_the_target_has_passes,
    a_rebase_push_the_target_cannot_confirm_is_refused_and_a_fast_forward_never_asks_it,
    a_refused_commit_the_target_holds_only_under_a_pull_ref_is_refused_and_one_on_main_passes,
    a_new_branch_on_a_refused_commit_only_a_stale_tracking_ref_holds_is_refused_and_one_the_target_has_passes,
    a_new_branch_on_a_refused_commit_the_target_holds_only_under_a_pull_ref_is_refused_and_one_on_main_passes,
    a_new_branch_the_target_cannot_confirm_is_checked_whole_or_refused_and_the_target_is_asked_once_per_push,
    a_push_over_a_target_tip_the_checkout_lacks_is_refused_unread_and_one_after_a_fetch_passes,
    a_target_read_through_an_insteadof_mirror_is_not_asked_and_its_whole_range_is_checked,
    a_replaced_commit_is_checked_as_the_commit_the_push_sends,
    only_a_named_remotes_own_tracking_refs_make_the_hook_ask_the_target,
    a_tag_that_points_at_a_tag_has_every_tag_in_its_chain_checked_and_a_clean_chain_passes,
    a_tag_chain_deeper_than_the_hook_reads_is_refused_and_says_why,
    a_refused_author_is_refused_whatever_log_output_encoding_git_is_given_and_a_clean_one_passes,
    a_merge_of_a_signed_tag_has_its_mergetag_tagger_checked_and_a_clean_one_passes,
    a_commit_whose_encoding_header_misnames_its_bytes_is_read_as_stored_and_a_clean_one_passes,
    a_commit_stored_in_the_encoding_its_header_names_is_read_as_utf8_and_a_clean_one_passes,
    a_submodule_at_a_refused_path_is_refused_when_its_config_ignores_it_and_one_at_a_clean_path_passes,
);
