//! Which planned paths the owner's approval of a plan still covers once
//! they are added to it: test, doc and CHANGELOG paths, by name. The owner
//! chose this line in /projects/board/answers/20261129T0312Z-a922.

/// What a path added to a plan's paths is, by its name inside the
/// change's repository.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Test,
    Doc,
    Changelog,
    /// Any other path, whose addition lapses an owner approval of an
    /// earlier revision.
    Other,
}

/// The directory names that make every path under them a test path.
const TEST_DIRECTORIES: [&str; 4] = ["tests", "test", "__tests__", "spec"];
/// The directory names that make every path under them a doc path.
const DOC_DIRECTORIES: [&str; 2] = ["docs", "doc"];
/// The Markdown files that instruct agents, so they count as other paths,
/// in any case.
const INSTRUCTIONS: [&str; 3] = ["AGENTS.md", "CLAUDE.md", "SKILL.md"];
/// The characters a SQLite GLOB reads as a pattern. Its `*` matches `/`
/// too, so a file name holding one can reach any file under its directory,
/// such as `src/*.md` reaching `src/skills/x/SKILL.md`: such a name counts
/// only through its directories.
const GLOB: [char; 3] = ['*', '?', '['];

impl Kind {
    /// What the mounted `path` is to a change whose repository is mounted
    /// at `mount`. A path outside the mount, or with a `.` or `..` segment,
    /// is another path.
    pub(crate) fn of(mount: &str, path: &str) -> Self {
        let inside = format!("{}/", mount.trim_end_matches('/'));
        let Some(relative) = path.strip_prefix(&inside) else {
            return Self::Other;
        };
        let segments: Vec<&str> = relative.split('/').collect();
        if (segments.iter()).any(|each| each.is_empty() || *each == "." || *each == "..") {
            return Self::Other;
        }
        let Some((name, directories)) = segments.split_last() else {
            return Self::Other;
        };
        if ["CHANGELOG.md", "CHANGELOG"].contains(name) {
            return Self::Changelog;
        }
        if (directories.iter()).any(|each| TEST_DIRECTORIES.contains(each)) {
            return Self::Test;
        }
        if (directories.iter()).any(|each| DOC_DIRECTORIES.contains(each)) {
            return Self::Doc;
        }
        if name.contains(GLOB) {
            return Self::Other;
        }
        let markdown = std::path::Path::new(name)
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("md"));
        let instructs = (INSTRUCTIONS.iter()).any(|each| each.eq_ignore_ascii_case(name));
        if markdown && !instructs {
            return Self::Doc;
        }
        if test_named(name) {
            return Self::Test;
        }
        Self::Other
    }

    /// Whether an owner approval of an earlier revision still covers a plan
    /// that adds a path of this kind.
    pub(crate) fn keeps_approval(self) -> bool {
        self != Self::Other
    }
}

/// Whether the file name `name` names a test: its stem, the part before
/// its first `.`, is `test` or `tests`, starts with `test_`, or ends with
/// `_test`, `_tests` or `_spec`; or the name holds `.test.` or `.spec.`.
fn test_named(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or_default();
    ["test", "tests"].contains(&stem)
        || stem.starts_with("test_")
        || ["_test", "_tests", "_spec"]
            .iter()
            .any(|end| stem.ends_with(end))
        || name.contains(".test.")
        || name.contains(".spec.")
}

/// The paths of `added` whose addition lapses an owner approval of an
/// earlier revision, in order.
pub(crate) fn lapsing<'a>(mount: &str, added: impl IntoIterator<Item = &'a str>) -> Vec<&'a str> {
    (added.into_iter())
        .filter(|path| !Kind::of(mount, path).keeps_approval())
        .collect()
}
