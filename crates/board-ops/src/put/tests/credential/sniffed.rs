//! gitleaks 8.30.1's `stdin` reads the first bytes of its input as a file
//! type and scans nothing when they start a Windows program (`MZ`), a
//! bzip2 file (`BZh`), a PDF (`%PDF`), a zip file (`PK\x03\x04`) or an ELF
//! program (`\x7fELF`). Board starts every input with a line of its own,
//! so a write that starts with one of these is scanned whole, and the
//! line numbers it reports are still those of the file as written.

use std::time::Duration;

use board_model::Code;
use board_tree::LOCK_WAIT;
use serde_json::json;

use super::{board, gitleaks, large_markdown, path, scanned, secret, shown, storing};
use crate::gitleaks::Gitleaks;
use crate::put::{Expect, PutError, Referrers, Removing, Unmatched};

/// The first bytes gitleaks reads as a file type that it does not scan.
const SNIFFED: [&str; 5] = ["MZ", "BZh", "%PDF", "PK\u{3}\u{4}", "\u{7f}ELF"];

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
