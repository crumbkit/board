//! The write scan as it was before each file's lines and pointers were
//! read once, kept only here as the reference the scan must agree with.
//! Every scan a test build makes on input of up to [`REFERENCE_LINES`]
//! lines checks itself against it ([`agrees`]), so each scan test's input
//! is compared, and `equivalence` adds generated inputs.

use board_model::parse_json;

use crate::gitleaks::{Gitleaks, decoded_layers, decoded_strings};
use crate::put::PutError;
use crate::put::credential::{
    Credential, ESCAPE_DEPTH, Found, Holds, Input, Scanning, line_pointers,
};

/// The most lines a scan's files may hold for the reference to run
/// beside it; the reference takes time that grows with their square.
pub(in crate::put) const REFERENCE_LINES: usize = 5_000;

/// Checks that `found`, what the scan made of `files`, `names` and
/// `tasks`, is what the reference makes of them: the same findings, files,
/// rules and lines, in the same order, and the same pointers, except that
/// a key on a line still escaped after the last decode may show as `*`.
pub(in crate::put) fn agrees(
    gitleaks: &Gitleaks,
    files: &[Scanning<'_>],
    names: &str,
    tasks: &[String],
    found: &Result<Found, PutError>,
) {
    let lines: usize = (files.iter())
        .map(|file| file.bytes.split(|byte| *byte == b'\n').count())
        .sum();
    if lines > REFERENCE_LINES {
        return;
    }
    let reference = old_scan(gitleaks, files, names, tasks);
    match (found, &reference) {
        (Ok(found), Ok(reference)) => same(files, found, reference),
        (Err(found), Err(reference)) => assert_eq!(found.to_string(), reference.to_string()),
        (found, reference) => panic!("the scan gave {found:?}, the reference {reference:?}"),
    }
}

/// Asserts that `found` agrees with `reference`, as [`agrees`] says.
pub(in crate::put) fn same(files: &[Scanning<'_>], found: &Found, reference: &Found) {
    assert_eq!(
        found.1, reference.1,
        "the tasks whose paths hold a credential"
    );
    let shown = |found: &[(usize, Credential)]| {
        (found.iter())
            .map(|(at, found)| {
                (
                    *at,
                    found.path.clone(),
                    found.file.clone(),
                    found.rule.clone(),
                    found.line,
                )
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(shown(&found.0), shown(&reference.0));
    for ((at, found), (_, reference)) in found.0.iter().zip(&reference.0) {
        if found.pointer == reference.pointer {
            continue;
        }
        let text = String::from_utf8_lossy(files[*at].bytes);
        let unsettled = decoded_layers(&text).is_some_and(|layers| !layers.unsettled.is_empty());
        assert!(unsettled, "{found:?} against {reference:?}");
        let (Some(pointer), Some(old)) = (&found.pointer, &reference.pointer) else {
            panic!("{found:?} against {reference:?}");
        };
        let segments = |pointer: &str| pointer.split('/').map(str::to_owned).collect::<Vec<_>>();
        let (segments, old) = (segments(pointer), segments(old));
        assert_eq!(segments.len(), old.len(), "{pointer} against {old:?}");
        for (segment, old) in segments.iter().zip(&old) {
            // Only a key that is itself still escaped shows as `*`.
            assert!(
                segment == old || (segment == "*" && old.contains('\\')),
                "{pointer} against {old:?}"
            );
        }
    }
}

/// The scan before this change: each unsettled line was looked up in a
/// list of HEAD's lines, and each finding parsed its record again.
pub(in crate::put) fn old_scan(
    gitleaks: &Gitleaks,
    files: &[Scanning<'_>],
    names: &str,
    tasks: &[String],
) -> Result<Found, PutError> {
    let mut input = Input::default();
    let mut unsettled: Vec<(usize, u64)> = Vec::new();
    for (at, file) in files.iter().enumerate() {
        let lines = old_add_file(&mut input, at, file);
        unsettled.extend(lines.into_iter().map(|line| (at, line)));
    }
    input.add(Holds::Names, names, None);
    for (at, paths) in tasks.iter().enumerate() {
        input.add(Holds::Task(at), paths, None);
    }
    if input.parts.is_empty() {
        return Ok(Found::default());
    }
    let reported = (gitleaks.stdin(&input.bytes)).map_err(|why| PutError::Unscanned {
        why: why.describe(),
    })?;
    let mut counted: Vec<(usize, String, u64, u64)> = Vec::new();
    let mut reported_spans: Vec<(usize, u64, u64)> = Vec::new();
    let mut typed = Vec::new();
    for finding in reported {
        let Some(part) = input.part(finding.line) else {
            return Err(PutError::Unscanned {
                why: format!(
                    "gitleaks reported a finding on line {}, which is past what Board gave it",
                    finding.line
                ),
            });
        };
        let line = finding.line - part.start + 1;
        let last = finding.end_line.max(finding.line) - part.start + 1;
        if let Holds::File(at) = part.holds {
            reported_spans.push((at, line, last));
        }
        if part.held(line, last) {
            continue;
        }
        let at = match part.holds {
            Holds::File(at) => at,
            Holds::Names => return Err(PutError::NamedCredential { rule: finding.rule }),
            Holds::Task(at) => {
                typed.push(at);
                continue;
            }
        };
        let counting = (at, finding.rule, line, last);
        if !counted.contains(&counting) {
            counted.push(counting);
        }
    }
    for (at, line) in unsettled {
        counted.push((at, ESCAPE_DEPTH.to_owned(), line, line));
    }
    let found = (counted.iter())
        .map(|(at, rule, line, _)| {
            let file = &files[*at];
            let spanned = |number: u64| {
                (reported_spans.iter())
                    .any(|(other, first, last)| other == at && (*first..=*last).contains(&number))
            };
            let pointer = (board_model::is_json_file(file.file))
                .then(|| parse_json(file.bytes).ok())
                .flatten()
                .and_then(|value| {
                    let pointers = line_pointers(&value, &|number, _| spanned(number));
                    pointers
                        .get(usize::try_from(*line).ok()?.checked_sub(1)?)
                        .cloned()
                });
            let credential = Credential {
                path: file.path.clone(),
                file: file.file.to_owned(),
                rule: rule.clone(),
                line: *line,
                pointer,
            };
            (*at, credential)
        })
        .collect();
    Ok((found, typed))
}

/// The file at index `at` added to `input` as before this change.
fn old_add_file(input: &mut Input, at: usize, file: &Scanning<'_>) -> Vec<u64> {
    let text = String::from_utf8_lossy(file.bytes);
    let old = file.old.as_deref().map(String::from_utf8_lossy);
    input.add(Holds::File(at), &text, old.as_deref());
    if let Some((decoded, _)) = decoded_strings(&text) {
        let old = (old.as_deref())
            .map(|old| decoded_strings(old).map_or_else(|| old.to_owned(), |(old, _)| old));
        input.add(Holds::File(at), &decoded, old.as_deref());
    }
    let Some(layers) = decoded_layers(&text) else {
        return Vec::new();
    };
    let old_layers = (old.as_deref()).and_then(decoded_layers);
    for (depth, layer) in layers.layers.iter().enumerate() {
        let held = old.as_ref().map(|_| {
            (old_layers.as_ref())
                .and_then(|old| old.layers.get(depth))
                .map_or("", String::as_str)
        });
        input.add(Holds::File(at), layer, held);
    }
    let old_lines: Vec<&str> =
        (old.as_deref()).map_or_else(Vec::new, |old| old.split('\n').collect());
    let lines: Vec<&str> = text.split('\n').collect();
    (layers.unsettled.into_iter())
        .filter(|line| !old_lines.contains(&lines[*line]))
        .map(|line| u64::try_from(line + 1).unwrap_or(u64::MAX))
        .collect()
}
