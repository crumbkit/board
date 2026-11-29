//! The credential scan of what a write adds
//! (docs/architecture/writes/credentials/scan.md): an in-process prefilter
//! decides whether gitleaks runs, and a finding on an added line refuses
//! the write unless the owner approved it.

use std::borrow::Cow;
use std::collections::HashSet;

use board_model::{LogicalPath, parse_json};
use serde_json::Value;

use board_tree::Lock;

use super::{Failure, Prepared, PutError};
use crate::board::Board;
use crate::effects::Approval;
use crate::gitleaks::{Gitleaks, Unscanned};

/// What a put's credential scan needs: gitleaks, and the rules
/// `--allow-credential` names, which the owner's approval lets one write
/// store.
#[derive(Clone, Debug)]
pub struct Credentials {
    pub gitleaks: Gitleaks,
    pub allowed: Vec<String>,
}

/// A finding on a line a write adds. It holds no part of the secret.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Credential {
    /// Where the file is, by logical path.
    pub path: LogicalPath,
    /// The `/`-separated path in its repository's working tree.
    pub file: String,
    /// The gitleaks rule, such as `github-pat`.
    pub rule: String,
    /// From 1, in the file as written.
    pub line: u64,
    /// For a record, the JSON pointer of the value on that line.
    pub pointer: Option<String>,
}

/// What the scan of one write found.
#[derive(Debug, Default)]
pub(crate) struct Scan {
    /// Each finding, with the index of its prepared file.
    pub(crate) found: Vec<(usize, Credential)>,
    /// gitleaks was needed and is not on the PATH, so the write goes on.
    pub(crate) unscanned: bool,
}

/// The prefixes of tokens that gitleaks's rules name, which pass a line
/// when a word starts with one.
const PREFIXES: [&str; 21] = [
    "ghp_",
    "gho_",
    "ghu_",
    "ghs_",
    "ghr_",
    "github_pat_",
    "glpat-",
    "xoxa-",
    "xoxb-",
    "xoxp-",
    "xoxr-",
    "xoxs-",
    "sk-",
    "sk_live_",
    "rk_live_",
    "AKIA",
    "ASIA",
    "AIza",
    "npm_",
    "hf_",
    "eyJ",
];

/// The shortest run of token characters that passes a line.
const RUN: usize = 20;

/// Whether `line` could hold a secret gitleaks would find: it holds
/// `-----BEGIN`, a word that starts with a known prefix, a URL with a
/// password, or a run of [`RUN`] or more of `A-Za-z0-9+=` that holds both
/// a letter and a digit and is not a hex object id, a record id or a
/// timestamp. A run of letters alone, such as `additionalProperties`,
/// does not pass.
pub(crate) fn could_hold(line: &str) -> bool {
    line.contains("-----BEGIN") || prefixed(line) || passworded(line) || mixed_run(line)
}

fn prefixed(line: &str) -> bool {
    PREFIXES.iter().any(|prefix| {
        line.match_indices(prefix).any(|(at, _)| {
            let before = line[..at].chars().next_back();
            before.is_none_or(|before| !before.is_ascii_alphanumeric())
        })
    })
}

/// A URL such as `scheme://user:pass@host`.
fn passworded(line: &str) -> bool {
    line.match_indices("://").any(|(at, scheme)| {
        let rest = &line[at + scheme.len()..];
        let authority = rest
            .split(|c: char| c.is_whitespace() || matches!(c, '/' | '"' | '\''))
            .next()
            .unwrap_or_default();
        authority.split_once('@').is_some_and(|(user, _)| {
            user.split_once(':')
                .is_some_and(|(name, password)| !name.is_empty() && !password.is_empty())
        })
    })
}

fn mixed_run(line: &str) -> bool {
    let token = |c: char| c.is_ascii_alphanumeric() || matches!(c, '+' | '=');
    line.split(|c: char| !token(c))
        .filter(|run| run.len() >= RUN)
        .any(|run| {
            run.bytes().any(|b| b.is_ascii_alphabetic())
                && run.bytes().any(|b| b.is_ascii_digit())
                && !object_id(run)
                && !record_id(run)
                && !timestamp(run)
        })
}

/// A 40- or 64-digit lowercase hex object id.
fn object_id(run: &str) -> bool {
    matches!(run.len(), 40 | 64) && run.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// A record's id: 26 lowercase Crockford base32 characters.
fn record_id(run: &str) -> bool {
    run.len() == 26
        && run
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}

/// A time such as `20261129T031539323474Z`: eight digits, `T`, digits, and
/// an optional `Z`.
fn timestamp(run: &str) -> bool {
    let run = run.strip_suffix('Z').unwrap_or(run);
    let Some((date, time)) = run.split_once('T') else {
        return false;
    };
    date.len() == 8
        && !time.is_empty()
        && date.bytes().chain(time.bytes()).all(|b| b.is_ascii_digit())
}

/// The lines of `new`, from 1, that `old` does not hold anywhere.
pub(crate) fn added<'a>(old: Option<&[u8]>, new: &'a str) -> Vec<(u64, &'a str)> {
    let old = match old {
        Some(bytes) => String::from_utf8_lossy(bytes),
        None => Cow::Borrowed(""),
    };
    let held: HashSet<&str> = old.lines().collect();
    (1_u64..)
        .zip(new.lines())
        .filter(|(_, line)| !held.contains(line))
        .collect()
}

/// The JSON pointer of the value on each line of `value`'s canonical JSON,
/// in order: `canonical_json` writes each scalar and empty container on
/// its own line, and a container's brackets on lines of their own.
pub(crate) fn line_pointers(value: &Value) -> Vec<String> {
    fn walk(value: &Value, pointer: &str, out: &mut Vec<String>) {
        match value {
            Value::Object(members) if !members.is_empty() => {
                out.push(pointer.to_owned());
                for (key, member) in members {
                    let key = key.replace('~', "~0").replace('/', "~1");
                    walk(member, &format!("{pointer}/{key}"), out);
                }
                out.push(pointer.to_owned());
            }
            Value::Array(items) if !items.is_empty() => {
                out.push(pointer.to_owned());
                for (at, item) in items.iter().enumerate() {
                    walk(item, &format!("{pointer}/{at}"), out);
                }
                out.push(pointer.to_owned());
            }
            _ => out.push(pointer.to_owned()),
        }
    }
    let mut out = Vec::new();
    walk(value, "", &mut out);
    out
}

/// One file the scan reads: its index among the prepared files, where it
/// starts in gitleaks's input, and how many lines it has.
struct Part {
    at: usize,
    start: u64,
    lines: u64,
    added: HashSet<u64>,
}

impl Board {
    /// Scans each prepared file that `written` holds for a credential on a
    /// line it adds, when the prefilter passes one of those lines. One
    /// gitleaks process reads every such file on stdin. A board with no
    /// [`Credentials`] scans nothing.
    pub(crate) fn scan_credentials(
        &self,
        prepared: &[Prepared],
        written: &[Cow<'_, [u8]>],
    ) -> Result<Scan, PutError> {
        let Some(credentials) = &self.credentials else {
            return Ok(Scan::default());
        };
        let _timed = self.timed("put.credentials");
        let repository = self.repository();
        let (mut input, mut parts) = (Vec::new(), Vec::new());
        let mut start = 1;
        for (at, (item, bytes)) in prepared.iter().zip(written).enumerate() {
            let Ok(text) = std::str::from_utf8(bytes) else {
                continue;
            };
            let old = match repository.read_working(&item.target.path) {
                Ok(board_tree::Working::Read(contents)) => Some(contents.bytes),
                _ => None,
            };
            let added = added(old.as_deref(), text);
            if !added.iter().any(|(_, line)| could_hold(line)) {
                continue;
            }
            let lines = u64::try_from(text.lines().count()).unwrap_or(u64::MAX);
            input.extend_from_slice(text.as_bytes());
            if !text.ends_with('\n') {
                input.push(b'\n');
            }
            let added = added.into_iter().map(|(line, _)| line).collect();
            parts.push(Part {
                at,
                start,
                lines,
                added,
            });
            start += lines.max(1);
        }
        if parts.is_empty() {
            return Ok(Scan::default());
        }
        let reported = match credentials.gitleaks.stdin(&input) {
            Ok(reported) => reported,
            Err(Unscanned::Missing) => {
                return Ok(Scan {
                    found: Vec::new(),
                    unscanned: true,
                });
            }
            Err(why) => {
                return Err(PutError::Unscanned {
                    why: why.describe(),
                });
            }
        };
        let mut found = Vec::new();
        for finding in reported {
            let Some(part) = (parts.iter())
                .find(|part| (part.start..part.start + part.lines.max(1)).contains(&finding.line))
            else {
                continue;
            };
            let line = finding.line - part.start + 1;
            if !part.added.contains(&line) {
                continue;
            }
            let item = &prepared[part.at];
            let pointer = (board_model::is_json_file(&item.target.path))
                .then(|| parse_json(&written[part.at]).ok())
                .flatten()
                .and_then(|value| {
                    let pointers = line_pointers(&value);
                    pointers.get(usize::try_from(line).ok()? - 1).cloned()
                });
            found.push((
                part.at,
                Credential {
                    path: item.path.clone(),
                    file: item.target.path.clone(),
                    rule: finding.rule,
                    line,
                    pointer,
                },
            ));
        }
        Ok(Scan {
            found,
            unscanned: false,
        })
    }

    /// Refuses `scan`'s findings whose rule `--allow-credential` does not
    /// name. For the rest it needs the owner's signed approval: with none,
    /// it releases `lock`, files the pending effect and refuses as asked.
    pub(crate) fn approve_credentials(
        &self,
        lock: Lock,
        prepared: &[Prepared],
        written: &[std::borrow::Cow<'_, [u8]>],
        scan: &Scan,
    ) -> Result<Lock, Failure> {
        let allowed = self.allowed_credentials();
        let refused: Vec<(usize, PutError)> = (scan.found.iter())
            .filter(|(_, found)| !allowed.contains(&found.rule))
            .map(|(at, found)| (*at, PutError::Credential(Box::new(found.clone()))))
            .collect();
        if !refused.is_empty() {
            return Err(Failure::Lines(refused));
        }
        for (at, item) in prepared.iter().enumerate() {
            let found: Vec<&Credential> = (scan.found.iter())
                .filter(|(index, _)| *index == at)
                .map(|(_, found)| found)
                .collect();
            if found.is_empty() {
                continue;
            }
            let landing = (&item.path, item.target.path.as_str());
            let approval = self.credential_approval(landing, &written[at], &found);
            match approval.map_err(|error| Failure::Error(error.into()))? {
                Approval::Approved => {}
                Approval::Ask(effect, path) => {
                    drop(lock);
                    return Err(Failure::Error(self.ask_credential(&effect, path).into()));
                }
            }
        }
        Ok(lock)
    }

    /// The rules `--allow-credential` names for this board's writes.
    pub(crate) fn allowed_credentials(&self) -> &[String] {
        (self.credentials.as_ref()).map_or(&[], |credentials| &credentials.allowed)
    }

    /// Scans this board's writes for credentials with `credentials`.
    pub fn scan_with(&mut self, credentials: Credentials) {
        self.credentials = Some(credentials);
    }
}
