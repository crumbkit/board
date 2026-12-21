//! What every plugin's code may reach (docs/plugins/starlark.md, Reach).
//! A plugin never reads or writes under a `.board/` folder, `/effects/`
//! or `/orders/`, and writes only the record types the plugin may write
//! (its plugin's own types and those its record declares in `writes`, or,
//! for a copy of a built-in plugin, that plugin's types alone), plus
//! anything under its own `/plugins/<name>/data/`. Both checks catch a
//! plugin writing what it never meant to; neither is a security boundary.

use board_model::Code;

/// Why the reach check refused a read or a write.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ReachError {
    #[error(
        "a plugin may not read or write {path}: it never reaches .board/, /effects/ or /orders/"
    )]
    Path { path: String },
    #[error(
        "{name} writes only its plugin's own types and the types its record declares ({declared}), and its own /plugins/{name}/data/; {path} would hold a {record_type}"
    )]
    Type {
        name: String,
        path: String,
        record_type: String,
        declared: String,
    },
    /// A copy of the built-in plugin `customised` wrote a type that plugin
    /// does not write.
    #[error(
        "{name} is a copy of the built-in {customised} plugin, so it writes only that plugin's record types ({declared}) and its own /plugins/{name}/data/; {path} would hold a {record_type}"
    )]
    CopyType {
        name: String,
        customised: String,
        path: String,
        record_type: String,
        declared: String,
    },
    /// Markdown text whose frontmatter claims no `$type`, which only the
    /// plugin's own data folder holds.
    #[error(
        "{name} writes Markdown that claims no $type only under its own /plugins/{name}/data/; {path} is outside it"
    )]
    Untyped {
        name: String,
        path: String,
        /// The built-in plugin the code customises, when it is a copy.
        customised: Option<String>,
    },
}

impl ReachError {
    pub fn code(&self) -> Code {
        match self {
            Self::Path { .. } => Code::PluginProtected,
            Self::Type { .. } | Self::CopyType { .. } | Self::Untyped { .. } => {
                Code::PluginUndeclaredWrite
            }
        }
    }

    /// The next step the refusal names.
    pub fn hint(&self) -> String {
        match self {
            Self::Path { .. } => {
                "read and write records outside .board/, /effects/ and /orders/".to_owned()
            }
            Self::Type { .. } => "declare the type in the writes of the plugin's record".to_owned(),
            Self::CopyType { name, .. }
            | Self::Untyped {
                name,
                customised: Some(_),
                ..
            } => format!(
                "write under /plugins/{name}/data/, or move the code to a board's own plugin, whose name no built-in plugin has"
            ),
            Self::Untyped {
                customised: None, ..
            } => {
                "give the frontmatter a $type the plugin writes, or write under the plugin's /plugins/<name>/data/".to_owned()
            }
        }
    }
}

/// Whether a plugin never reaches `path`: a path with a `.board` segment, or under
/// `/effects` or `/orders`, or under the `effects` or `orders` folder of a
/// board mounted at one of `mounts`, such as `/repos/team/effects/a`.
/// Segments compare without case, since a case-insensitive file system
/// lands `/Effects/a` in `effects/`, and a `.` or `..` segment is refused
/// too, since it could climb into one of them.
pub fn protected(path: &str, mounts: &[String]) -> bool {
    let segments: Vec<&str> = path
        .split('/')
        .filter(|segment| !segment.is_empty())
        .collect();
    if (segments.iter())
        .any(|segment| matches!(*segment, "." | "..") || segment.eq_ignore_ascii_case(".board"))
    {
        return true;
    }
    let guarded = |at: usize| {
        (segments.get(at)).is_some_and(|segment| {
            segment.eq_ignore_ascii_case("effects") || segment.eq_ignore_ascii_case("orders")
        })
    };
    guarded(0)
        || mounts.iter().any(|mount| {
            let root: Vec<&str> = mount
                .split('/')
                .filter(|segment| !segment.is_empty())
                .collect();
            !root.is_empty()
                && segments.len() > root.len()
                && (root.iter().zip(&segments)).all(|(a, b)| a.eq_ignore_ascii_case(b))
                && guarded(root.len())
        })
}

/// The reach of one run of the plugin `name`, which may write the
/// types `writes`: its plugin's own types and those its record declares,
/// or, for a copy, the types of the built-in plugin it `customises`.
#[derive(Clone, Debug)]
pub struct Reach {
    pub name: String,
    pub writes: Vec<String>,
    /// The built-in plugin the code customises, when it is a copy.
    pub customises: Option<String>,
    /// The logical path of each board or repository mounted in this one,
    /// whose own `effects` and `orders` folders a plugin never reaches either.
    pub mounts: Vec<String>,
}

impl Reach {
    /// Whether the plugin may read `path`.
    pub fn read(&self, path: &str) -> Result<(), ReachError> {
        if protected(path, &self.mounts) {
            return Err(ReachError::Path {
                path: path.to_owned(),
            });
        }
        Ok(())
    }

    /// Whether the plugin may write a `record_type` record at `path`.
    pub fn write(&self, path: &str, record_type: &str) -> Result<(), ReachError> {
        self.read(path)?;
        if self.own(path) || self.writes.iter().any(|t| t == record_type) {
            return Ok(());
        }
        let declared = if self.writes.is_empty() {
            "none".to_owned()
        } else {
            self.writes.join(", ")
        };
        let (name, path, record_type) =
            (self.name.clone(), path.to_owned(), record_type.to_owned());
        Err(match &self.customises {
            None => ReachError::Type {
                name,
                path,
                record_type,
                declared,
            },
            Some(customised) => ReachError::CopyType {
                name,
                customised: customised.clone(),
                path,
                record_type,
                declared,
            },
        })
    }

    /// Whether the plugin may write Markdown at `path` whose frontmatter
    /// claims no `$type`: only under its own data folder.
    pub fn write_untyped(&self, path: &str) -> Result<(), ReachError> {
        self.read(path)?;
        if self.own(path) {
            return Ok(());
        }
        Err(ReachError::Untyped {
            name: self.name.clone(),
            path: path.to_owned(),
            customised: self.customises.clone(),
        })
    }

    /// Whether `path` is the plugin's data folder or under it.
    fn own(&self, path: &str) -> bool {
        let folder = format!("/plugins/{}/data", self.name);
        path == folder
            || path
                .strip_prefix(&folder)
                .is_some_and(|rest| rest.starts_with('/'))
    }
}

#[cfg(test)]
mod tests;
