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
/// The Markdown files that instruct agents, so they count as other paths
/// in any directory and in any case.
const INSTRUCTIONS: [&str; 4] = ["AGENTS.md", "CLAUDE.md", "SKILL.md", "STANDARDS.md"];
/// The directories whose files run the gates, configure CI or instruct
/// agents, so every path under them is another path, whatever its name:
/// `bin/test` runs the test gate, `.github/workflows/test.yml` is CI, and a
/// skill package's or `.claude/`'s Markdown instructs agents.
const CONTROLLING: [&str; 11] = [
    "bin",
    "scripts",
    "ci",
    "tools",
    ".github",
    ".gitlab",
    ".circleci",
    ".buildkite",
    ".config",
    ".claude",
    "skills",
];
/// The characters a SQLite GLOB reads as a pattern. Plan paths match the
/// whole logical path, and `*` also matches `/`, so a segment holding one
/// can reach files the rules call other paths, such as `docs/**` reaching
/// `docs/skills/x/SKILL.md` or `*/tests/a.rs` reaching `bin/tests/a.rs`:
/// such a path is another path.
const GLOB: [char; 3] = ['*', '?', '['];
/// The extensions of scripts and configuration, which run or steer a gate
/// wherever they sit, so a file with one is another path.
const CONFIGURATION: [&str; 14] = [
    "sh", "bash", "zsh", "fish", "ps1", "yml", "yaml", "toml", "json", "ini", "cfg", "conf", "env",
    "lock",
];
/// The extensions of source-language files, the only files the test-name
/// rule reads.
const SOURCE: [&str; 21] = [
    "rs", "py", "ts", "tsx", "js", "jsx", "mjs", "cjs", "go", "rb", "swift", "kt", "java", "ex",
    "exs", "c", "cc", "cpp", "h", "cs", "php",
];

impl Kind {
    /// What the mounted `path` is to a change whose repository is mounted
    /// at `mount`. A path outside the mount, with a `.` or `..` segment,
    /// under a [`CONTROLLING`] directory or a directory at the root whose
    /// name starts with `.`, naming an [`INSTRUCTIONS`] file, with a
    /// [`CONFIGURATION`] extension or a `.config.` in its name, or holding
    /// a GLOB character in any segment is another path, before any test,
    /// doc or CHANGELOG rule is read.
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
        let instructs = (INSTRUCTIONS.iter()).any(|each| each.eq_ignore_ascii_case(name));
        let controlling = (directories.iter()).any(|each| CONTROLLING.contains(each))
            || directories
                .first()
                .is_some_and(|each| each.starts_with('.'));
        let globbed = segments.iter().any(|each| each.contains(GLOB));
        let extension =
            (name.rsplit_once('.')).map(|(_, extension)| extension.to_ascii_lowercase());
        let configures = (extension.as_deref()).is_some_and(|each| CONFIGURATION.contains(&each))
            || name.contains(".config.");
        if instructs || controlling || globbed || configures {
            return Self::Other;
        }
        if ["CHANGELOG.md", "CHANGELOG"].contains(name) {
            return Self::Changelog;
        }
        if (directories.iter()).any(|each| TEST_DIRECTORIES.contains(each)) {
            return Self::Test;
        }
        if (directories.iter()).any(|each| DOC_DIRECTORIES.contains(each)) {
            return Self::Doc;
        }
        let markdown = std::path::Path::new(name)
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("md"));
        if markdown {
            return Self::Doc;
        }
        let source = (extension.as_deref()).is_some_and(|each| SOURCE.contains(&each));
        if source && test_named(name) {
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

/// Whether the file name `name`, of a source-language file, names a test:
/// its stem, the part before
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
