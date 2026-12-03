//! What a host passes on of the owner's file: where it is, the root a
//! plugin call opened, and the sending effect the call runs in, carried
//! from a call to the calls it makes.

use std::path::{Path, PathBuf};

use super::{Listed, Named, Root, SENDS, SignedRoundsFile};
use crate::Plugins;

impl Plugins<'_> {
    /// These plugins for a host on the board whose root is at `root` and
    /// whose repository's common git directory is `common`, with the
    /// identities of both taken now, before the plugin reads any record.
    pub(crate) fn on_board(&self, root: &Path, common: &Path) -> Self {
        Self {
            signed_rounds: self.signed_rounds.opened_at(root, common),
            ..self.clone()
        }
    }
}

impl SignedRoundsFile {
    /// The file at `path`, or none when Board found no owner's home.
    #[must_use]
    pub fn at(path: Option<PathBuf>) -> Self {
        Self {
            named: path.map_or(Named::NoOwnerHome, Named::At),
            opened: None,
            sending: None,
        }
    }

    /// This file with the identities of the board's root at `root` and of
    /// its repository's common git directory at `common` taken now, which a
    /// host does when it is made for a plugin call, before the call reads
    /// any record. The sending effect carries over, so a call that a
    /// sending effect makes reads as that effect does.
    #[must_use]
    pub fn opened_at(&self, root: &Path, common: &Path) -> Self {
        Self {
            named: self.named.clone(),
            opened: Some(Root::opened(root, common)),
            sending: self.sending.clone(),
        }
    }

    /// This file for a call of `plugin`'s `capability`: marked with that
    /// effect when it is one of [`SENDS`] and no earlier call marked it, so
    /// that while the file lists any board the call and every call it makes
    /// read every board on.
    #[must_use]
    pub fn called(self, plugin: &str, capability: &str) -> Self {
        if self.sending.is_some() {
            return self;
        }
        match (SENDS.iter()).find(|(each, name)| *each == plugin && *name == capability) {
            Some((plugin, capability)) => Self {
                sending: Some(format!("{plugin} {capability}")),
                ..self
            },
            None => self,
        }
    }

    /// This file, untrusted when one of `names`, the variables of Board's
    /// environment, makes the dynamic loader load other code into Board:
    /// every `DYLD_` variable, and `LD_PRELOAD`, `LD_AUDIT` and
    /// `LD_LIBRARY_PATH`. Such code could answer the passwd lookup with
    /// another home, and so another file, so every board reads on. Code that
    /// removes its variable before Board reads the environment, or a Board
    /// built by someone else, is beyond what a check inside Board can see.
    #[must_use]
    pub fn loaded_by<'a>(self, names: impl IntoIterator<Item = &'a str>) -> Self {
        let loads = |name: &&str| {
            name.starts_with("DYLD_")
                || matches!(*name, "LD_PRELOAD" | "LD_AUDIT" | "LD_LIBRARY_PATH")
        };
        match names.into_iter().find(loads) {
            Some(name) => Self {
                named: Named::Loader(name.to_owned()),
                ..self
            },
            None => self,
        }
    }

    /// Why every board reads on in a sending effect: the file lists a
    /// board, or Board cannot trust it. None when there is no file or it
    /// lists no board, so the sending effects behave as every other call.
    #[must_use]
    pub fn binding(&self) -> Option<String> {
        let shown = self.shown();
        match super::file::listed(self) {
            Listed::Missing(_) => None,
            Listed::Boards(boards) if boards.is_empty() => None,
            Listed::Boards(boards) => Some(format!(
                "the owner's file {shown} lists {}",
                super::counted(boards.len())
            )),
            Listed::Doubtful(why) => Some(format!(
                "Board reads every board on because the owner's file {shown} {why}"
            )),
        }
    }

    /// The file's path as a reading names it.
    pub(super) fn shown(&self) -> String {
        match &self.named {
            Named::Unnamed => "(unnamed)".to_owned(),
            Named::NoOwnerHome => "(no owner's home)".to_owned(),
            Named::At(path) => path.display().to_string(),
            Named::Loader(_) => "in the owner's home".to_owned(),
        }
    }
}
