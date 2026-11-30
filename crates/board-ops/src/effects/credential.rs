//! The owner's Touch ID approval of a put that stores a credential gitleaks
//! finds (docs/architecture/writes/credentials/approval.md). The pending
//! effect shows the SHA-256 of the bytes the put writes and where each
//! finding is, and never the credential.

use std::fmt::Write as _;

use board_model::{Answer, Digest, Effect, LogicalPath, PUT_OP, PluginName, is_json_file};

use super::{EffectError, Shape, hold, landed, root, seen};
use crate::board::Board;
use crate::put::Credential;

/// The plugin a credential effect names: Board itself, for the owner's put.
const BOARD: &str = "board";

/// Whether the owner approved a put that stores a credential.
#[derive(Debug)]
pub(crate) enum Approval {
    Approved,
    /// No answer yet: this effect waits for one.
    Ask(Box<Effect>, LogicalPath),
}

impl Board {
    /// The owner's answer to the put of `bytes` at `file`, a working-tree
    /// path in this board, whose `found` credentials every rule
    /// `--allow-credential` names allows. Only the owner's command line
    /// allows a credential.
    pub(crate) fn credential_approval(
        &self,
        (path, file): (&LogicalPath, &str),
        bytes: &[u8],
        found: &[&Credential],
    ) -> Result<Approval, EffectError> {
        if let Some(plugin) = &self.asker.plugin {
            return Err(EffectError::FromPlugin {
                plugin: plugin.clone(),
                path: Some(path.clone()),
                what: "store a credential with --allow-credential".to_owned(),
            });
        }
        let effect = self.credential_effect(file, bytes, found);
        let personal = self.asker.personal(|| {
            format!("--allow-credential at {path} needs a pending effect in the personal board")
        })?;
        match seen(&personal, &effect, self.asker.signing.allowed.as_deref())? {
            Some(Answer::Approve) => Ok(Approval::Approved),
            Some(Answer::Refuse) => Err(EffectError::CredentialRefused {
                path: path.clone(),
                id: effect.id(),
            }),
            None => Ok(Approval::Ask(Box::new(effect), path.clone())),
        }
    }

    /// Writes `effect` in the personal board, once the write's lock is
    /// released, and refuses the put as asked.
    pub(crate) fn ask_credential(&self, effect: &Effect, path: LogicalPath) -> EffectError {
        let personal = self.asker.personal(|| {
            format!("--allow-credential at {path} needs a pending effect in the personal board")
        });
        match personal.and_then(|personal| hold(&personal, effect)) {
            Ok(id) => EffectError::CredentialAsked { path, id },
            Err(error) => error,
        }
    }

    /// The pending effect for the put of `bytes` at `file`: Board's own
    /// `put` at the landed path, showing the bytes' SHA-256 and each
    /// finding's rule, line and pointer, so an approval admits only those
    /// bytes.
    fn credential_effect(&self, file: &str, bytes: &[u8], found: &[&Credential]) -> Effect {
        let on_disk = self.repository().landing(file);
        let shape = if is_json_file(&on_disk) {
            Shape::Record
        } else {
            Shape::File
        };
        let mut text = format!(
            "board put of a value gitleaks flags\nwrites sha256:{} ({} bytes)\n",
            Digest::of(bytes).hex(),
            bytes.len()
        );
        for credential in found {
            let _ = write!(text, "{} on line {}", credential.rule, credential.line);
            if let Some(pointer) = &credential.pointer {
                let _ = write!(text, " at {pointer}");
            }
            text.push('\n');
        }
        let plugin: PluginName = BOARD.parse().expect("board is a plugin name");
        Effect::new(
            root(self),
            plugin,
            PUT_OP.to_owned(),
            landed(&on_disk, shape),
        )
        .showing(None, Some(text))
    }
}
