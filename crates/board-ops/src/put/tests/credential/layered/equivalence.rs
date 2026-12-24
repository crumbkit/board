//! The scan and the masker agree with the reference scan, kept in
//! `reference`, on generated records and texts: mixed escape depths,
//! escapes in property names and in values, several keys on one line,
//! texts with and without a trailing newline, and files HEAD holds in part.
//! Each key is made for this run, so no secret is written in a test file.

use std::time::Duration;

use board_model::{LogicalPath, canonical_json};
use board_scenario::credentials::aws;
use serde_json::{Map, Value};

use super::super::gitleaks;
use super::reference::{old_scan, same};
use crate::gitleaks::{Gitleaks, decoded_layers};
use crate::put::PutError;
use crate::put::credential::{Scanning, scan};

/// A small deterministic generator, so a failure repeats.
struct Draw(u64);

impl Draw {
    /// A number below `below`.
    fn below(&mut self, below: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % below
    }
}

/// `text` escaped `depth` times, as a JSON string's content is.
fn escaped(text: &str, depth: u64) -> String {
    (0..depth).fold(text.to_owned(), |text, _| {
        let quoted = serde_json::to_string(&text).unwrap();
        quoted[1..quoted.len() - 1].to_owned()
    })
}

/// A piece of text: plain words, a key, two keys on one line, a line
/// break, or a backslash written as `\u005c` again and again.
fn piece(draw: &mut Draw) -> String {
    match draw.below(6) {
        0 => "plain words".to_owned(),
        1 => format!("id {}", aws()),
        2 => format!("{} and {}", aws(), aws()),
        3 => format!("first\nsecond {}", aws()),
        4 => r"x\u005cu005cu005cu005cu005cnK".to_owned(),
        _ => "tab\tthen words".to_owned(),
    }
}

/// A text escaped from 0 to 6 times.
fn layered(draw: &mut Draw) -> String {
    let depth = draw.below(7);
    escaped(&piece(draw), depth)
}

/// A record with escapes in its property names and its values, some
/// nested, as canonical JSON with or without its trailing newline.
fn record(draw: &mut Draw) -> String {
    let mut members = Map::new();
    members.insert("$type".to_owned(), Value::from("lr/note/v1"));
    for at in 0..=draw.below(5) {
        let name = if draw.below(3) == 0 {
            layered(draw)
        } else {
            format!("field{at}")
        };
        let value = match draw.below(4) {
            0 => Value::Array((0..=draw.below(3)).map(|_| layered(draw).into()).collect()),
            1 => {
                let mut inner = Map::new();
                inner.insert(layered(draw), layered(draw).into());
                Value::Object(inner)
            }
            _ => layered(draw).into(),
        };
        members.insert(name, value);
    }
    let text = canonical_json(&Value::Object(members)).as_str().to_owned();
    trimmed(draw, text)
}

/// Lines of text escaped to mixed depths.
fn prose(draw: &mut Draw) -> String {
    let lines: Vec<String> = (0..=draw.below(6)).map(|_| layered(draw)).collect();
    trimmed(draw, lines.join("\n") + "\n")
}

/// `text` with its trailing newline taken off half the time.
fn trimmed(draw: &mut Draw, text: String) -> String {
    if draw.below(2) == 0 {
        text.trim_end_matches('\n').to_owned()
    } else {
        text
    }
}

/// What HEAD holds for `text`: nothing, the same text, or the text with
/// one line changed.
fn head(draw: &mut Draw, text: &str) -> Option<Vec<u8>> {
    match draw.below(3) {
        0 => None,
        1 => Some(text.as_bytes().to_vec()),
        _ => {
            let mut lines: Vec<&str> = text.split('\n').collect();
            let at = usize::try_from(draw.below(lines.len() as u64)).unwrap();
            lines[at] = "changed";
            Some(lines.join("\n").into_bytes())
        }
    }
}

#[test]
fn the_scan_and_the_masker_agree_with_the_reference_on_generated_records() {
    let state = tempfile::tempdir().unwrap();
    let gitleaks = Gitleaks::new(
        gitleaks(),
        Vec::new(),
        state.path().to_path_buf(),
        Duration::from_secs(30),
    );
    let paths: Vec<(LogicalPath, &str)> = [
        ("/notes/a", "notes/a.json"),
        ("/notes/b", "notes/b.json"),
        ("/notes/c.md", "notes/c.md"),
    ]
    .map(|(path, file)| (path.parse().unwrap(), file))
    .into();
    let mut draw = Draw(0x9e37_79b9_7f4a_7c15);
    let (mut findings, mut unsettled, mut starred) = (0, 0, 0);
    for _ in 0..40 {
        let texts = [record(&mut draw), record(&mut draw), prose(&mut draw)];
        let olds: Vec<Option<Vec<u8>>> = texts.iter().map(|text| head(&mut draw, text)).collect();
        let files: Vec<Scanning<'_>> = (texts.iter().zip(&olds).zip(&paths))
            .map(|((text, old), (path, file))| Scanning {
                path,
                file,
                bytes: text.as_bytes(),
                old: old.clone(),
            })
            .collect();
        let found = scan(&gitleaks, &files, "", &[]).unwrap();
        let reference = old_scan(&gitleaks, &files, "", &[]).unwrap();
        same(&files, &found, &reference);
        findings += found.0.len();
        starred += (found.0.iter().zip(&reference.0))
            .filter(|((_, found), (_, reference))| found.pointer != reference.pointer)
            .count();
        unsettled += (texts.iter())
            .filter_map(|text| decoded_layers(text))
            .map(|layers| layers.unsettled.len())
            .sum::<usize>();
        // The masker reads each text and each refusal; each withholding it
        // makes is checked against the reference in a test build.
        let mut shown: Vec<String> = texts.to_vec();
        shown.extend(
            (found.0.iter())
                .map(|(_, found)| PutError::Credential(Box::new(found.clone())).to_string()),
        );
        gitleaks.redact(&mut shown).unwrap();
        assert!(shown.iter().all(|text| !text.contains("AKIA")), "{shown:?}");
    }
    // The inputs reach every case the comparison is for.
    assert!(findings > 40, "{findings} findings");
    assert!(unsettled > 10, "{unsettled} unsettled lines");
    assert!(starred > 0, "{starred} pointers with a key shown as *");
}
