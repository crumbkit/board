//! gitleaks 8.30.1's `stdin` reads the first bytes of its input as a file
//! type and scans nothing when they start a Windows program (`MZ`), a
//! bzip2 file (`BZh`), a PDF (`%PDF`), a zip file (`PK\x03\x04`) or an ELF
//! program (`\x7fELF`). Board starts every input with a line of its own,
//! so a write that starts with one of these is scanned whole, and the
//! line numbers it reports are still those of the file as written.
//!
//! It also skips input with a signature at a fixed offset: `DICM` at byte
//! 128 (DICOM), `ustar` at byte 257 (tar) and `CD001` at byte 32769 (an
//! ISO image). No lead line covers every such offset, so every input ends
//! with a check token gitleaks must report, and a scan whose report lacks
//! it refuses as unscanned.

use std::time::Duration;

use board_model::Code;
use board_tree::LOCK_WAIT;
use serde_json::json;

use super::{board, gitleaks, large_markdown, path, scanned, secret, shown, storing};
use crate::gitleaks::{Gitleaks, LEAD, Unscanned};
use crate::put::{Expect, PutError, Referrers, Removing, Unmatched};

/// The first bytes gitleaks reads as a file type that it does not scan.
const SNIFFED: [&str; 5] = ["MZ", "BZh", "%PDF", "PK\u{3}\u{4}", "\u{7f}ELF"];

/// Signatures gitleaks reads at a fixed byte of its input, and that byte,
/// counted from the start of what gitleaks reads, [`LEAD`] included.
const AT_OFFSET: [(&str, usize); 2] = [("DICM", 128), ("ustar", 257)];

/// A line that puts `signature` at byte `at` of gitleaks's input when it
/// is the first thing Board sends after [`LEAD`].
fn padded(signature: &str, at: usize) -> String {
    format!("{}{signature}", "x".repeat(at - LEAD.len()))
}

fn scan() -> (tempfile::TempDir, Gitleaks) {
    let state = tempfile::tempdir().unwrap();
    let scan = Gitleaks::new(
        gitleaks(),
        Vec::new(),
        state.path().to_path_buf(),
        Duration::from_secs(30),
    );
    (state, scan)
}

#[test]
fn a_scan_that_gitleaks_skips_for_a_signature_at_an_offset_is_unscanned_and_one_without_it_reports_its_token()
 {
    let (_state, scan) = scan();
    for (signature, at) in AT_OFFSET {
        let token = secret();
        let skipped =
            scan.stdin(format!("{}\nexport GH={token}\n", padded(signature, at)).as_bytes());
        assert_eq!(skipped, Err(Unscanned::Skipped), "{signature}");
        let plain = scan.stdin(format!("{}\nexport GH={token}\n", padded("none", at)).as_bytes());
        let found = plain.unwrap();
        assert_eq!(found.len(), 1, "{signature}: {found:?}");
        assert_eq!(found[0].line, 2, "{signature}: {found:?}");
        assert_eq!(scan.stdin(b"plain\n"), Ok(Vec::new()));
    }
}

#[test]
fn a_file_with_a_signature_at_an_offset_and_a_token_is_refused_as_unscanned_and_a_plain_twin_is_written()
 {
    for (signature, at) in AT_OFFSET {
        let (scenario, token) = (board(), secret());
        let board = scanned(&scenario);
        let held = format!("{}\nexport GH={token}\n", padded(signature, at));
        let error =
            (board.put_file(&path("/notes/x.md"), Expect::Any, held.as_bytes())).unwrap_err();
        assert_eq!(error.code(), Code::PutUnscanned, "{signature}: {error}");
        assert!(!shown(&error).contains(&token), "{}", shown(&error));
        assert!(!scenario.workdir().join("notes/x.md").exists());
        let plain = format!("{}\nexport GH=none\n", padded("none", at));
        (board.put_file(&path("/notes/x.md"), Expect::Any, plain.as_bytes())).unwrap();
    }
}

#[test]
fn a_large_file_with_an_iso_signature_at_its_offset_and_a_token_is_refused_and_a_plain_twin_is_written()
 {
    let (scenario, token) = (board(), secret());
    let board = scanned(&scenario);
    let tail = "plain line\n".repeat(2000);
    let held = format!("{}\nexport GH={token}\n{tail}", padded("CD001", 32769));
    let error = (board.put_file(&path("/notes/iso.md"), Expect::Any, held.as_bytes())).unwrap_err();
    // gitleaks sniffs this signature only when its first read of the pipe
    // takes 32774 bytes or more, so it either skips the input, which the
    // check token turns into an unscanned refusal, or scans it and finds
    // the token. Either way nothing is written.
    assert!(
        matches!(error.code(), Code::PutUnscanned | Code::PutCredential),
        "{error}"
    );
    assert!(!shown(&error).contains(&token), "{}", shown(&error));
    assert!(!scenario.workdir().join("notes/iso.md").exists());
    let plain = format!("{}\nexport GH=none\n{tail}", padded("none", 32769));
    (board.put_file(&path("/notes/iso.md"), Expect::Any, plain.as_bytes())).unwrap();
}

#[test]
fn a_batch_whose_first_text_has_a_signature_at_an_offset_is_refused_as_unscanned_and_a_plain_twin_is_written()
 {
    let (scenario, token) = (board(), secret());
    let line = |at: &str, text: &str| json!({"path": at, "text": text}).to_string() + "\n";
    let first = format!("{}\n", padded("DICM", 128));
    let held = line("/notes/a.md", &first) + &line("/notes/b.md", &format!("one\n{token}\n"));
    let error = (scanned(&scenario).put_batch(&mut held.as_bytes())).unwrap_err();
    assert_eq!(error.code(), Code::PutUnscanned, "{error}");
    assert!(!shown(&error).contains(&token), "{}", shown(&error));
    assert!(!scenario.workdir().join("notes").exists());
    let plain_first = format!("{}\n", padded("none", 128));
    let plain = line("/notes/a.md", &plain_first) + &line("/notes/b.md", "one\ntwo\n");
    (scanned(&scenario).put_batch(&mut plain.as_bytes())).unwrap();
    assert!(scenario.workdir().join("notes/b.md").exists());
}

#[test]
fn a_removal_whose_message_has_a_signature_at_an_offset_is_refused_as_unscanned_and_a_plain_twin_removes()
 {
    let (scenario, token) = (board(), secret());
    let board = scanned(&scenario);
    (board.put_file(&path("/notes/a.md"), Expect::Any, b"# A\n")).unwrap();
    let remove = |message: &str| {
        board.remove_waiting(
            &path("/notes/a.md"),
            Removing::File(Expect::Any),
            Unmatched::Refuse,
            Referrers::Check(None),
            Some(message),
            LOCK_WAIT,
        )
    };
    let error = remove(&format!("{} {token}", padded("DICM", 128))).unwrap_err();
    assert_eq!(error.code(), Code::PutUnscanned, "{error}");
    assert!(!shown(&error).contains(&token), "{}", shown(&error));
    assert!(scenario.workdir().join("notes/a.md").exists());
    remove(&format!("{} plain removal", padded("none", 128))).unwrap();
    assert!(!scenario.workdir().join("notes/a.md").exists());
}

#[test]
fn redaction_shows_a_text_gitleaks_skips_as_a_star_and_cuts_only_the_token_from_its_twin() {
    let (_state, scan) = scan();
    let token = secret();
    let mut texts = vec![
        format!("{} {token} end", padded("DICM", 128)),
        "plain".to_owned(),
    ];
    assert!(scan.redact(&mut texts).unwrap());
    assert_eq!(texts, ["*".to_owned(), "plain".to_owned()]);
    let mut twin = vec![format!("{} {token} end", padded("none", 128))];
    assert!(scan.redact(&mut twin).unwrap());
    assert_eq!(twin, [format!("{} *end", padded("none", 128))]);
}

#[test]
fn a_scan_with_no_cache_folder_is_unscanned_and_one_with_a_folder_scans() {
    let scan = Gitleaks::without_cache(gitleaks(), Vec::new(), Duration::from_secs(30));
    assert_eq!(scan.stdin(b"plain\n"), Err(Unscanned::NoCache));
    let (_state, scan) = self::scan();
    assert_eq!(scan.stdin(b"plain\n"), Ok(Vec::new()));
}

#[test]
fn a_scan_whose_cache_folder_cannot_be_made_names_the_folder_and_one_that_can_scans() {
    // /dev/null is a file, so no folder can be made under it.
    let folder = std::path::PathBuf::from("/dev/null/gitleaks");
    let scan = Gitleaks::new(
        gitleaks(),
        Vec::new(),
        folder.clone(),
        Duration::from_secs(30),
    );
    let why = scan.stdin(b"plain\n").unwrap_err();
    let shown = folder.display().to_string();
    assert_eq!(
        why,
        Unscanned::NoScratch {
            folder: shown.clone()
        }
    );
    let described = why.describe();
    assert!(described.contains(&shown), "{described}");
    assert!(!described.contains("report"), "{described}");
    let (_state, scan) = self::scan();
    assert_eq!(scan.stdin(b"plain\n"), Ok(Vec::new()));
}

/// The finding a refusal holds, or a panic naming the refusal.
fn found(error: &PutError) -> &crate::put::Credential {
    match error {
        PutError::Credential(found) => found,
        other => panic!("not a credential refusal: {other}"),
    }
}

#[test]
fn a_scan_of_input_that_starts_with_a_sniffed_prefix_reports_its_line_and_redaction_cuts_only_the_token()
 {
    let state = tempfile::tempdir().unwrap();
    let scan = Gitleaks::new(
        gitleaks(),
        Vec::new(),
        state.path().to_path_buf(),
        Duration::from_secs(30),
    );
    for prefix in SNIFFED {
        let token = secret();
        let found = scan
            .stdin(format!("{prefix}\nplain\nexport GH={token}\n").as_bytes())
            .unwrap();
        assert_eq!(found.len(), 1, "{prefix:?}: {found:?}");
        assert_eq!((found[0].line, found[0].end_line), (3, 3), "{prefix:?}");
        let plain = scan.stdin(format!("{prefix}\nplain\n").as_bytes()).unwrap();
        assert!(plain.is_empty(), "{prefix:?}: {plain:?}");
        let mut texts = vec![format!("{prefix} {token} end"), "plain".to_owned()];
        assert!(scan.redact(&mut texts).unwrap(), "{prefix:?}");
        assert_eq!(texts, [format!("{prefix} *end"), "plain".to_owned()]);
    }
}

#[test]
fn a_file_that_starts_with_a_sniffed_prefix_and_holds_a_token_is_refused_on_its_line_and_a_plain_one_is_written()
 {
    for prefix in SNIFFED {
        let (scenario, token) = (board(), secret());
        let board = scanned(&scenario);
        let held = format!("{prefix} is a header\n\nplain\nexport GH={token}\n");
        let error =
            (board.put_file(&path("/notes/mz.md"), Expect::Any, held.as_bytes())).unwrap_err();
        assert_eq!(error.code(), Code::PutCredential, "{prefix:?}: {error}");
        assert_eq!(found(&error).line, 4, "{prefix:?}");
        assert!(!shown(&error).contains(&token), "{}", shown(&error));
        assert!(!scenario.workdir().join("notes/mz.md").exists());
        let plain = format!("{prefix} is a header\n\nplain\nexport GH=none\n");
        (board.put_file(&path("/notes/mz.md"), Expect::Any, plain.as_bytes())).unwrap();
    }
}

#[test]
fn a_large_file_that_starts_with_mz_and_holds_a_token_is_refused_before_the_store_and_a_plain_one_is_stored()
 {
    let (scenario, token) = (storing(), secret());
    let board = scanned(&scenario);
    let held = format!("MZ\n{}", large_markdown(&format!("export GH={token}")));
    assert!(held.len() > crate::attachment::MAX_INLINE_BYTES);
    let error = (board.put_file(&path("/notes/big.md"), Expect::Any, held.as_bytes())).unwrap_err();
    assert_eq!(error.code(), Code::PutCredential, "{error}");
    assert!(!shown(&error).contains(&token), "{}", shown(&error));
    assert!(!scenario.workdir().join("objects").exists());
    let plain = format!("MZ\n{}", large_markdown("export GH=none"));
    (board.put_file(&path("/notes/big.md"), Expect::Any, plain.as_bytes())).unwrap();
    assert!(scenario.workdir().join("objects").exists());
}

#[test]
fn a_batch_whose_first_text_starts_with_mz_and_whose_second_file_holds_a_token_is_refused_and_a_plain_one_is_written()
 {
    let (scenario, token) = (board(), secret());
    let line = |at: &str, text: &str| json!({"path": at, "text": text}).to_string() + "\n";
    let held = line("/notes/a.md", "MZ first\n") + &line("/notes/b.md", &format!("one\n{token}\n"));
    let error = (scanned(&scenario).put_batch(&mut held.as_bytes())).unwrap_err();
    assert!(!shown(&error).contains(&token), "{}", shown(&error));
    let refusals = error.fields().refusals;
    assert_eq!(refusals.len(), 1, "{refusals:?}");
    assert_eq!(refusals[0].line, 2, "{refusals:?}");
    assert_eq!(refusals[0].code, Code::PutCredential, "{refusals:?}");
    assert!(refusals[0].message.contains("on line 2"), "{refusals:?}");
    assert!(!scenario.workdir().join("notes").exists());
    let plain = line("/notes/a.md", "MZ first\n") + &line("/notes/b.md", "one\ntwo\n");
    (scanned(&scenario).put_batch(&mut plain.as_bytes())).unwrap();
    assert!(scenario.workdir().join("notes/b.md").exists());
}

#[test]
fn a_bulk_reason_after_a_file_that_starts_with_mz_is_refused_when_it_holds_a_token_and_a_plain_one_writes()
 {
    let (scenario, token) = (board(), secret());
    let mut bulk = scanned(&scenario);
    bulk.mark_bulk(crate::Bulk::new(&format!("MZ {token}")).unwrap());
    let error = (bulk.put_file(&path("/notes/mz.md"), Expect::Any, b"MZ header\n")).unwrap_err();
    assert_eq!(error.code(), Code::PutCredential, "{error}");
    assert!(!shown(&error).contains(&token), "{}", shown(&error));
    assert!(!scenario.workdir().join("notes").exists());
    let mut plain = scanned(&scenario);
    plain.mark_bulk(crate::Bulk::new("MZ is a plain reason").unwrap());
    (plain.put_file(&path("/notes/mz.md"), Expect::Any, b"MZ header\n")).unwrap();
}

#[test]
fn a_removal_whose_message_starts_with_mz_and_holds_a_token_is_refused_and_a_plain_one_removes() {
    let (scenario, token) = (board(), secret());
    let board = scanned(&scenario);
    (board.put_file(&path("/notes/a.md"), Expect::Any, b"# A\n")).unwrap();
    let remove = |message: &str| {
        board.remove_waiting(
            &path("/notes/a.md"),
            Removing::File(Expect::Any),
            Unmatched::Refuse,
            Referrers::Check(None),
            Some(message),
            LOCK_WAIT,
        )
    };
    let error = remove(&format!("MZ {token}")).unwrap_err();
    assert_eq!(error.code(), Code::PutCredential, "{error}");
    assert!(!shown(&error).contains(&token), "{}", shown(&error));
    assert!(scenario.workdir().join("notes/a.md").exists());
    remove("MZ plain removal").unwrap();
    assert!(!scenario.workdir().join("notes/a.md").exists());
}
