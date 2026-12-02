//! What plugin code may reach in each tier (docs/plugins/plugin-code.md,
//! Tiers). Both tiers never read or write under a `.board/` folder,
//! `/effects/` or `/orders/`. The lower tier writes only the record types its
//! plugin code declares, plus anything under its own `/plugins/<name>/code`,
//! and calls only read-only capabilities. The owner tier also writes other
//! types and calls capabilities that write.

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
    #[error("plugin code may not read or write {path}: no tier reaches .board/, /effects/ or /orders/")]
    Path { path: String },
    #[error(
        "{name} runs in the lower tier, which writes only the types its record declares ({declared}) and its own /plugins/{name}/code; {path} would hold a {record_type}"
    )]
    Type {
        name: String,
        path: String,
        record_type: String,
        declared: String,
    },
    #[error("{name} runs in the lower tier, which calls only read-only capabilities; {target} may write")]
    WriteCall { name: String, target: String },
}

impl TierError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Path { .. } => "plugin-code::tier::path",
            Self::Type { .. } => "plugin-code::tier::type",
            Self::WriteCall { .. } => "plugin-code::tier::write_call",
        }
    }

    /// The next step the refusal names.
    pub fn hint(&self) -> &'static str {
        match self {
            Self::Path { .. } => "read and write records outside .board/, /effects/ and /orders/",
            Self::Type { .. } | Self::WriteCall { .. } => {
                "declare the type in the record's writes, or ask the owner to approve the plugin code with `board plugin-code review --name <name>`"
            }
        }
    }
}

/// Whether no tier reaches `path`: a path with a `.board` segment, or under
/// `/effects` or `/orders`. Segments compare without case, since a
/// case-insensitive file system lands `/Effects/a` in `effects/`, and a `.`
/// or `..` segment is refused too, since it could climb into one of them.
pub fn protected(path: &str) -> bool {
    let mut segments = path.split('/').filter(|segment| !segment.is_empty());
    let first = segments.clone().next().map(str::to_ascii_lowercase);
    if matches!(first.as_deref(), Some("effects" | "orders")) {
        return true;
    }
    segments.any(|segment| {
        matches!(segment, "." | "..") || segment.eq_ignore_ascii_case(".board")
    })
}

/// The tier's rules for one run of the plugin code `name`, which declares
/// the types `writes`.
#[derive(Clone, Debug)]
pub struct Reach {
    pub name: String,
    pub tier: Tier,
    pub writes: Vec<String>,
}

impl Reach {
    /// Whether the plugin code may read `path`.
    pub fn read(&self, path: &str) -> Result<(), TierError> {
        if protected(path) {
            return Err(TierError::Path {
                path: path.to_owned(),
            });
        }
        Ok(())
    }

    /// Whether the plugin code may write a `record_type` record at `path`.
    pub fn write(&self, path: &str, record_type: &str) -> Result<(), TierError> {
        self.read(path)?;
        if self.tier == Tier::Owner || self.own(path) || self.writes.iter().any(|t| t == record_type)
        {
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

    /// Whether `path` is the plugin code's own record or under it.
    fn own(&self, path: &str) -> bool {
        let folder = format!("/plugins/{}/code", self.name);
        path == folder || path.strip_prefix(&folder).is_some_and(|rest| rest.starts_with('/'))
    }
}

#[cfg(test)]
mod tests;
