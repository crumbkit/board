//! Two readings over production source beside the line cap and the
//! `#[expect]` ratchet: the test branches inside Rust bodies, which
//! STANDARDS.md 8 forbids, and the length of each Starlark file, which the
//! cap on Rust files would otherwise miss.

/// The exact number of test branches in production Rust source. A test
/// branch is an indented `#[cfg(..)]` attribute whose predicate names
/// `test`, which puts code for a test inside a production body. Removing
/// one means lowering this in the same change.
pub(crate) const TEST_BRANCH_COUNT: usize = 0;

use crate::files::{self, FilesError, Root};
use crate::report::{Check, CheckKind, Limit, Part};

use super::is_test;

/// The test-branch count of every production Rust file against
/// `test_branches`, and the length of every production Starlark file
/// against `max_lines`.
pub(crate) fn checks(
    root: &Root,
    max_lines: usize,
    test_branches: usize,
) -> Result<[Check; 2], FilesError> {
    let mut branches = Vec::new();
    for path in root.rust_sources()? {
        if is_test(root.relative(&path)) {
            continue;
        }
        let count = self::test_branches(&files::read(&path)?);
        if count > 0 {
            branches.push(Part::new(root.display(&path), count));
        }
    }
    let mut lines = Vec::new();
    let starlark = root.sources(|relative| {
        relative.extension().is_some_and(|found| found == "star")
            && !relative.starts_with("vendor")
            && !is_test(relative)
    })?;
    for path in starlark {
        let text = files::read(&path)?;
        lines.push(Part::new(root.display(&path), text.lines().count()));
    }
    Ok([
        Check::total(
            CheckKind::TestBranch,
            Limit::Exactly(test_branches),
            branches,
        ),
        Check::largest(CheckKind::StarlarkLines, Limit::AtMost(max_lines), lines),
    ])
}

/// The number of test branches in `text`, read up to its inline test
/// module: a `#[cfg(test)]` in column 0 followed by `mod <name> {`, which
/// clippy's `items_after_test_module` keeps last in the file.
pub(crate) fn test_branches(text: &str) -> usize {
    let mut count = 0;
    let mut lines = text.lines().peekable();
    while let Some(line) = lines.next() {
        if line == "#[cfg(test)]" && lines.peek().is_some_and(|next| opens_module(next)) {
            break;
        }
        let trimmed = line.trim_start();
        if trimmed.len() < line.len() && names_test(trimmed) {
            count += 1;
        }
    }
    count
}

/// Whether `line` opens an inline module, such as `mod tests {`.
fn opens_module(line: &str) -> bool {
    let line = ["pub(crate) ", "pub(super) ", "pub "]
        .iter()
        .find_map(|visibility| line.strip_prefix(visibility))
        .unwrap_or(line);
    line.starts_with("mod ") && line.ends_with(" {")
}

/// Whether `attribute` is a `#[cfg(..)]` whose predicate names `test`.
fn names_test(attribute: &str) -> bool {
    attribute
        .strip_prefix("#[cfg(")
        .and_then(|rest| rest.strip_suffix(")]"))
        .is_some_and(|predicate| {
            predicate
                .split(|character: char| !(character.is_alphanumeric() || character == '_'))
                .any(|word| word == "test")
        })
}

#[cfg(test)]
mod tests;
