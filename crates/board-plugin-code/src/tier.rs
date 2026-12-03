//! What plugin code may reach in each tier (docs/plugins/starlark.md,
//! Tiers). Both tiers never read or write under a `.board/` folder,
//! `/effects/` or `/orders/`, and both write only the record types the
//! plugin code may write (its plugin's own types and those its record
//! declares in `writes`), plus anything under its own `/plugins/<name>/data/`.
//! The lower tier calls only read-only capabilities; the owner tier also
//! calls capabilities that write.

/// Which tier plugin code runs in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tier {
    /// Shipped in the binary, equal to the shipped source, or approved by
    /// the owner for its exact content.
    Owner,
    /// Any other plugin code, such as a board's unreviewed remix.
    Lower,
}

impl Tier {
    /// The word reports and `board.context()` give it.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Owner => "owner",
            Self::Lower => "lower",
        }
    }
}

/// Why a tier refused a read, a write or a call.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum TierError {
    #[error(
        "plugin code may not read or write {path}: no tier reaches .board/, /effects/ or /orders/"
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
    #[error(
        "{name} runs in the lower tier, which calls only read-only capabilities; {target} may write"
    )]
    WriteCall { name: String, target: String },
}

impl TierError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Path { .. } => "board::plugin::protected",
            Self::Type { .. } => "board::plugin::undeclared_write",
            Self::WriteCall { .. } => "board::plugin::write_call",
        }
    }

    /// The next step the refusal names.
    pub fn hint(&self) -> &'static str {
        match self {
            Self::Path { .. } => "read and write records outside .board/, /effects/ and /orders/",
            Self::Type { .. } => "declare the type in the writes of the plugin's record",
            Self::WriteCall { .. } => {
                "ask the owner to approve the plugin with `board plugin review --name <name>`"
            }
        }
    }
}

/// Whether no tier reaches `path`: a path with a `.board` segment, or under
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

/// The tier's rules for one run of the plugin code `name`, which may write
/// the types `writes`: its plugin's own types and those its record declares.
#[derive(Clone, Debug)]
pub struct Reach {
    pub name: String,
    pub tier: Tier,
    pub writes: Vec<String>,
    /// The logical path of each board or repository mounted in this one,
    /// whose own `effects` and `orders` folders no tier reaches either.
    pub mounts: Vec<String>,
}

impl Reach {
    /// Whether the plugin code may read `path`.
    pub fn read(&self, path: &str) -> Result<(), TierError> {
        if protected(path, &self.mounts) {
            return Err(TierError::Path {
                path: path.to_owned(),
            });
        }
        Ok(())
    }

    /// Whether the plugin code may write a `record_type` record at `path`.
    pub fn write(&self, path: &str, record_type: &str) -> Result<(), TierError> {
        self.read(path)?;
        if self.own(path) || self.writes.iter().any(|t| t == record_type) {
            return Ok(());
        }
        Err(TierError::Type {
            name: self.name.clone(),
            path: path.to_owned(),
            record_type: record_type.to_owned(),
            declared: if self.writes.is_empty() {
                "none".to_owned()
            } else {
                self.writes.join(", ")
            },
        })
    }

    /// Whether the plugin code may call `target`, which writes unless
    /// `read_only`.
    pub fn call(&self, target: &str, read_only: bool) -> Result<(), TierError> {
        if self.tier == Tier::Owner || read_only {
            return Ok(());
        }
        Err(TierError::WriteCall {
            name: self.name.clone(),
            target: target.to_owned(),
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
