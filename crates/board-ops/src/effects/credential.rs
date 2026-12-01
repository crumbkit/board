//! The owner's Touch ID approval of a put that stores a credential gitleaks
//! finds (docs/architecture/writes/credentials/approval.md). The pending
//! effect shows the SHA-256 of the bytes the put writes, the blob they
//! replace, when the approval lapses, where each finding is, and the text
//! with each credential redacted, never the credential. Its id covers all
//! of that, so the owner's signature does too. The personal board keeps the
//! last effect asked for each request at `/effects/credential/<key>` (the
//! ask record), so a re-run finds the lapse time it asked with.

use std::fmt::Write as _;
use std::time::{Duration, SystemTime};

use board_model::{
    Answer, Code, Digest, EFFECT_TYPE, Effect, LogicalPath, MAX_DECIDE_BYTES, ObjectId, PUT_OP,
    PluginName, SEEN_TYPE, canonical_json, is_json_file, moment, utc,
};
use serde_json::{Value, json};

use super::{EffectError, PENDING, SEEN, Shape, Superseded, landed, read_held, root, seen};
use crate::board::Board;
use crate::put::{Credential, Credentials, Expect, PutError, Removal};

/// The plugin a credential effect names: Board itself, for the owner's put.
const BOARD: &str = "board";
/// How long after Board asks an approval admits the put.
pub(crate) const LAPSE: Duration = Duration::from_hours(24);
/// The start of the effect's line that says when the approval lapses.
const LAPSES: &str = "lapses ";
/// The directory of ask records in the personal board.
const ASKED: &str = "effects/credential";

/// Whether the owner approved a put that stores a credential.
#[derive(Debug)]
pub(crate) enum Approval {
    /// Approved: the path of the ask record to remove once the put commits.
    Approved(LogicalPath),
    /// No answer yet: this effect waits for one.
    Ask(Box<Asked>),
}

/// An effect to ask the owner about, the path the refusal names, the key
/// of its ask record, and why an earlier approval no longer applies.
#[derive(Debug)]
pub struct Asked {
    effect: Effect,
    path: LogicalPath,
    key: String,
    superseded: Option<Superseded>,
}

impl Asked {
    /// The path the put's refusal names.
    pub(crate) const fn path(&self) -> &LogicalPath {
        &self.path
    }
}

/// The path of the ask record at `key` in the personal board.
fn ask_path(key: &str) -> LogicalPath {
    format!("/{ASKED}/{key}")
        .parse()
        .expect("a key is 64 hex digits, so the path is well formed")
}

/// What one approval is asked for: the put of `bytes` at `landed` in the
/// board at `board`, over the blob `prior`, with `found`, and `shown`, the
/// text with each credential redacted.
struct Request<'a> {
    board: String,
    landed: String,
    prior: Option<String>,
    bytes: &'a [u8],
    found: &'a [&'a Credential],
    shown: String,
}

impl Request<'_> {
    /// The SHA-256 of everything the effect's id covers except its lapse.
    fn key(&self) -> String {
        let found: Vec<Value> = (self.found.iter())
            .map(|found| json!({"rule": found.rule, "line": found.line, "pointer": found.pointer}))
            .collect();
        let request = json!({
            "board": self.board,
            "path": self.landed,
            "prior": self.prior,
            "sha256": Digest::of(self.bytes).hex(),
            "found": found,
        });
        Digest::of(canonical_json(&request).as_bytes()).hex()
    }

    /// The effect that asks for this request, lapsing at `lapses`, as
    /// [`utc`] writes it.
    fn effect(&self, lapses: &str) -> Effect {
        let mut text = format!(
            "board put of a value gitleaks flags\nwrites sha256:{} ({} bytes)\n",
            Digest::of(self.bytes).hex(),
            self.bytes.len()
        );
        match &self.prior {
            Some(prior) => {
                let _ = writeln!(text, "replaces blob {prior}");
            }
            None => text.push_str("creates the file\n"),
        }
        let _ = writeln!(text, "{LAPSES}{lapses}");
        for credential in self.found {
            let _ = write!(text, "{} on line {}", credential.rule, credential.line);
            if let Some(pointer) = &credential.pointer {
                let _ = write!(text, " at {pointer}");
            }
            text.push('\n');
        }
        text.push_str("with each credential redacted:\n");
        text.push_str(&self.shown);
        let plugin: PluginName = BOARD.parse().expect("board is a plugin name");
        let mut effect = Effect::new(
            self.board.clone(),
            plugin,
            PUT_OP.to_owned(),
            self.landed.clone(),
        );
        effect.prior.clone_from(&self.prior);
        effect.showing(None, Some(text))
    }

    /// The effect an ask record holds, and when it lapses, when it is the
    /// one Board builds for this request with its own lapse line, so its id
    /// recomputes from its content. `None` for any other record.
    fn matching(&self, value: &Value) -> Option<(Effect, SystemTime)> {
        let mut effect = Effect::from_value(value).ok()?;
        effect.asked = None;
        let text = effect.text.as_deref()?;
        let lapses = text.lines().find_map(|line| line.strip_prefix(LAPSES))?;
        let at = moment(lapses)?;
        (self.effect(lapses) == effect).then_some((effect, at))
    }

    /// Whether another ask record in `personal` names the same bytes at the
    /// same path over another blob: the content at the path changed since
    /// Board asked. A record that cannot be read counts for nothing.
    fn stale(&self, personal: &Board) -> bool {
        let writes = format!("\nwrites sha256:{} ", Digest::of(self.bytes).hex());
        let directory = personal.repository().path().join(ASKED);
        let entries = std::fs::read_dir(directory).into_iter().flatten().flatten();
        let mut asked = entries.filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let file = format!("{ASKED}/{}", name.strip_suffix(".json")?);
            let (value, _) = read_held(personal, &file, EFFECT_TYPE).ok()??;
            Effect::from_value(&value).ok()
        });
        asked.any(|effect| {
            effect.board == self.board
                && effect.path == self.landed
                && effect.prior != self.prior
                && effect.text.is_some_and(|text| text.contains(&writes))
        })
    }
}

impl Board {
    /// The owner's answer to the put of `bytes` at `file`, a working-tree
    /// path in this board that holds the blob `prior` under the write's
    /// lock, whose `found` credentials every rule `--allow-credential`
    /// names allows. Only the owner's command line allows a credential.
    pub(crate) fn credential_approval(
        &self,
        (path, file): (&LogicalPath, &str),
        (bytes, prior): (&[u8], Option<ObjectId>),
        found: &[&Credential],
    ) -> Result<Approval, EffectError> {
        if let Some(plugin) = &self.asker.plugin {
            return Err(EffectError::FromPlugin {
                plugin: plugin.clone(),
                path: Some(path.clone()),
                what: "store a credential with --allow-credential".to_owned(),
            });
        }
        let on_disk = self.repository().landing(file);
        let shape = if is_json_file(&on_disk) {
            Shape::Record
        } else {
            Shape::File
        };
        let request = Request {
            board: root(self),
            landed: landed(&on_disk, shape),
            prior: prior.map(|blob| blob.to_string()),
            bytes,
            found,
            shown: self.shown_for_approval(path, bytes, found)?,
        };
        let personal = self.asker.personal(|| {
            format!("--allow-credential at {path} needs a pending effect in the personal board")
        })?;
        let now = (self.credentials.as_ref()).map_or_else(SystemTime::now, Credentials::now);
        let latest = now + LAPSE;
        let key = request.key();
        let record = read_held(&personal, &format!("{ASKED}/{key}"), EFFECT_TYPE)?;
        // Board writes a lapse 24 hours after it asks, so one further out
        // was not written by Board, and the record counts as absent.
        let held = (record.and_then(|(value, _)| request.matching(&value)))
            .filter(|(_, lapses)| *lapses <= latest);
        let (effect, superseded) = match held {
            Some((effect, lapses)) if lapses > now => (effect, None),
            held => {
                let superseded = if held.is_some() {
                    Some(Superseded::Lapsed)
                } else {
                    request.stale(&personal).then_some(Superseded::Stale)
                };
                (request.effect(&utc(latest)), superseded)
            }
        };
        if effect.text.as_ref().map_or(0, String::len) > MAX_DECIDE_BYTES {
            return Err(EffectError::CredentialUnshown {
                path: path.clone(),
                code: Code::JsonTooLarge,
                why: format!(
                    "its text, with each credential redacted, is over the {MAX_DECIDE_BYTES} bytes an approval shows, so it is too long to approve"
                ),
            });
        }
        match seen(&personal, &effect, self.asker.signing.allowed.as_deref())? {
            Some(Answer::Approve) => Ok(Approval::Approved(ask_path(&key))),
            Some(Answer::Refuse) => Err(EffectError::CredentialRefused {
                path: path.clone(),
                id: effect.id(),
            }),
            None => Ok(Approval::Ask(Box::new(Asked {
                effect,
                path: path.clone(),
                key,
                superseded,
            }))),
        }
    }

    /// The ask records in the personal board for a put of `bytes` at `file`
    /// in this board, whatever blob they replace, when the put names a rule
    /// with `--allow-credential`. A put through a mount that finds its
    /// mounted commit already made spends them, since the bytes are stored.
    pub(crate) fn asks_naming(&self, file: &str, bytes: &[u8]) -> Vec<LogicalPath> {
        if self.allowed_credentials().is_empty() {
            return Vec::new();
        }
        let Ok(personal) = self.asker.personal(String::new) else {
            return Vec::new();
        };
        let on_disk = self.repository().landing(file);
        let shape = if is_json_file(&on_disk) {
            Shape::Record
        } else {
            Shape::File
        };
        let (board, landed) = (root(self), landed(&on_disk, shape));
        let writes = format!("\nwrites sha256:{} ", Digest::of(bytes).hex());
        let directory = personal.repository().path().join(ASKED);
        let entries = std::fs::read_dir(directory).into_iter().flatten().flatten();
        let names = entries.filter_map(|entry| entry.file_name().into_string().ok());
        let keys = names.filter_map(|name| name.strip_suffix(".json").map(str::to_owned));
        keys.filter(|key| {
            let held = read_held(&personal, &format!("{ASKED}/{key}"), EFFECT_TYPE);
            let effect = held
                .ok()
                .flatten()
                .and_then(|(value, _)| Effect::from_value(&value).ok());
            effect.is_some_and(|effect| {
                effect.board == board
                    && effect.path == landed
                    && effect.text.is_some_and(|text| text.contains(&writes))
            })
        })
        .filter_map(|key| format!("/{ASKED}/{key}").parse().ok())
        .collect()
    }

    /// `bytes` as the approval shows them: UTF-8 text with each credential
    /// gitleaks finds shown as `[redacted: <rule>, ...]` with the lines and
    /// bytes it hides. Bytes that are not UTF-8, that gitleaks skips or
    /// still flags once cut, or in which the cut misses one of `found`,
    /// which the put's scan counted, cannot be shown.
    fn shown_for_approval(
        &self,
        path: &LogicalPath,
        bytes: &[u8],
        found: &[&Credential],
    ) -> Result<String, EffectError> {
        let unshown = |code, why: &str| EffectError::CredentialUnshown {
            path: path.clone(),
            code,
            why: why.to_owned(),
        };
        let text = std::str::from_utf8(bytes)
            .map_err(|_| unshown(Code::JsonNotUtf8, "its bytes are not UTF-8"))?;
        let Some(credentials) = &self.credentials else {
            return Ok(text.to_owned());
        };
        let counted: Vec<(&str, u64, u64)> = (found.iter())
            .map(|found| (found.rule.as_str(), found.line, found.last))
            .collect();
        let shown = (credentials.gitleaks.redact_for_approval(text, &counted)).map_err(|why| {
            let source = PutError::Unscanned {
                why: why.describe(),
            };
            EffectError::Write {
                source: Box::new(source),
            }
        })?;
        shown.map_err(|why| unshown(Code::PutCredential, why))
    }

    /// Writes `asked`'s effect at its id in the personal board, with its ask
    /// record, in one commit, once the write's lock is released, and
    /// refuses the put as asked. A pending effect already there, or one the
    /// owner has answered since, is left as it is.
    pub(crate) fn ask_credential(&self, asked: Asked) -> EffectError {
        let Asked {
            effect,
            path,
            key,
            superseded,
        } = asked;
        let personal = self.asker.personal(|| {
            format!("--allow-credential at {path} needs a pending effect in the personal board")
        });
        match personal.and_then(|personal| hold_asked(&personal, &effect, &key)) {
            Ok(()) => EffectError::CredentialAsked {
                path,
                id: effect.id(),
                superseded,
            },
            Err(error) => error,
        }
    }

    /// Removes each of `asks`, ask records in the personal board, once the
    /// put they approved has committed and no lock of a board the put holds
    /// is held, so the same request asks again. Returns the path of each
    /// record that may still be there, which the put report names: while
    /// it stays, the same bytes write again whenever the path returns to
    /// its prior blob, until its signed lapse.
    pub(crate) fn forget_credentials(&self, asks: &[LogicalPath]) -> Vec<LogicalPath> {
        if asks.is_empty() {
            return Vec::new();
        }
        let Ok(personal) = self.asker.personal(String::new) else {
            return asks.to_vec();
        };
        let mut kept = Vec::new();
        let mut removals = Vec::new();
        for ask in asks {
            let file = ask.as_str().trim_start_matches('/');
            match read_held(&personal, file, EFFECT_TYPE) {
                Ok(Some((_, blob))) => removals.push(Removal {
                    path: ask.clone(),
                    file: format!("{file}.json"),
                    blob,
                }),
                Ok(None) => {}
                Err(_) => kept.push(ask.clone()),
            }
        }
        let message = "board put: an approved credential was written";
        if !removals.is_empty() && personal.write_answer(&[], &removals, message).is_err() {
            kept.extend(removals.into_iter().map(|removal| removal.path));
        }
        kept
    }
}

/// Writes `effect` at its id in `personal`, unless an effect is already
/// there or the owner has answered it, and its ask record at `key`, in one
/// commit. Nothing is written when both are already there.
fn hold_asked(personal: &Board, effect: &Effect, key: &str) -> Result<(), EffectError> {
    let id = effect.id();
    let value = serde_json::to_value(effect).expect("an effect serializes");
    let answered = read_held(personal, &format!("{SEEN}/{id}"), SEEN_TYPE)?;
    let pending = read_held(personal, &format!("{PENDING}/{id}"), EFFECT_TYPE)?;
    let asked = read_held(personal, &format!("{ASKED}/{key}"), EFFECT_TYPE)?;
    let at = |file: String| -> LogicalPath {
        file.parse()
            .expect("an effect id and a key are 64 hex digits, so the path is well formed")
    };
    let mut records = Vec::with_capacity(2);
    if answered.is_none() && pending.is_none() {
        records.push((at(format!("/{PENDING}/{id}")), value.clone(), Expect::Any));
    }
    if asked.is_none_or(|(held, _)| held != value) {
        records.push((at(format!("/{ASKED}/{key}")), value, Expect::Any));
    }
    if records.is_empty() {
        return Ok(());
    }
    let message = format!("board put --allow-credential asks {id}");
    (personal.write_answer(&records, &[], &message))
        .map(|_| ())
        .map_err(|source| EffectError::Write {
            source: Box::new(source),
        })
}
