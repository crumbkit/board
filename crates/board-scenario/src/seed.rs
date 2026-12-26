//! The degraded seed board: one board with an entry for every degraded code
//! `board check` reports, described once below. Each exhibit is written and
//! recorded with the code `check` must give it, so a test that compares the
//! two keeps the fixture from rotting. It is meant as the shared starting
//! point for tests of hints, transcripts and errors.

use board_model::{Code, ObjectId};

use crate::{Item, Scenario};

mod not_checked;
mod not_reproduced;

pub use not_checked::NOT_CHECKED;
pub use not_reproduced::NOT_REPRODUCED;

/// One entry of the seed board and what `check` says of it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Exhibit {
    /// Its logical path from the root board, or `None` when it has none.
    pub logical: Option<String>,
    /// Its path in the board that stores it: the root, or the mounted board.
    pub path: String,
    /// The code `check` gives it, or `None` when it is ok.
    pub code: Option<Code>,
}

/// The seed board, and the board it mounts at `/mount/m`, which must outlive it.
#[derive(Debug)]
pub struct Seed {
    pub board: Scenario,
    pub mounted: Scenario,
    /// Every entry but those in `SUPPORT`, each with the code `check` gives it.
    pub exhibits: Vec<Exhibit>,
}

impl Default for Seed {
    fn default() -> Self {
        Self::new()
    }
}

/// What exhibits rely on: the configuration, two types and one project.
const SUPPORT: [(&str, &str); 5] = [
    (".board/board.json", r#"{"$type": "board/config/v1"}"#),
    (".board/types/lr/task/v1.schema.json", TASK_SCHEMA),
    (
        ".board/types/lr/project/v1.schema.json",
        r#"{"type": "object"}"#,
    ),
    ("projects/p.json", r#"{"$type": "lr/project/v1"}"#),
    (".board/types/lr/local/v1.schema.json", LOCAL_SCHEMA),
];

/// A type whose `see` must name a file in the record's own board.
const LOCAL_SCHEMA: &str = r#"{
  "type": "object",
  "properties": {
    "see": {"type": "string", "format": "board-ref", "x-board-local": true}
  }
}"#;

const TASK_SCHEMA: &str = r#"{
  "type": "object",
  "required": ["title"],
  "properties": {
    "title": {"type": "string"},
    "project": {"type": "string", "format": "board-ref", "x-board-type": "lr/project/v1"}
  }
}"#;

/// Exhibits in the root board that are text: path, text and code.
#[rustfmt::skip]
const TEXT: [(&str, &str, Option<Code>); 38] = [
    ("json/parse.json", "{", Some(Code::JsonParse)),
    ("json/conflict.json", "{\n<<<<<<< HEAD\n}\n", Some(Code::JsonMergeConflict)),
    ("json/duplicate.json", r#"{"a": 1, "a": 2}"#, Some(Code::JsonDuplicateKey)),
    ("json/lossy.json", r#"{"a": 18446744073709551616}"#, Some(Code::JsonLossyNumber)),
    ("frontmatter/parse.md", "---\n$type: lr/task/v1\na: 1\na: 2\n---\n", Some(Code::FrontmatterParse)),
    ("frontmatter/unsupported.md", "---\n$type: lr/task/v1\na: .inf\n---\n", Some(Code::FrontmatterUnsupported)),
    ("markdown/conflict.md", "# c\n<<<<<<< HEAD\n", Some(Code::MarkdownMergeConflict)),
    // Markdown whose frontmatter names a `$type` is a record.
    ("record/ok.md", "---\n$type: lr/task/v1\ntitle: t\nproject: /projects/p\n---\n# t\n", None),
    // A file with no `$type` is plain JSON, which `check` accepts.
    ("record/untyped.json", r#"{"title": "t"}"#, None),
    ("record/ok.json", r#"{"$type": "lr/task/v1", "title": "t", "project": "/projects/p"}"#, None),
    ("record/bad-type.json", r#"{"$type": "task"}"#, Some(Code::RecordBadType)),
    ("record/unknown.json", r#"{"$type": "lr/note/v1"}"#, Some(Code::RecordUnknownType)),
    ("record/invalid.json", r#"{"$type": "lr/task/v1", "title": 1}"#, Some(Code::RecordInvalid)),
    (".board/types/lr/broken/v1.schema.json", r#"{"type": 5}"#, Some(Code::SchemaInvalid)),
    ("record/broken.json", r#"{"$type": "lr/broken/v1"}"#, Some(Code::SchemaInvalid)),
    ("ref/malformed.json", r#"{"$type": "lr/task/v1", "title": "t", "project": "projects/p"}"#, Some(Code::RefMalformed)),
    ("ref/dangling.json", r#"{"$type": "lr/task/v1", "title": "t", "project": "/projects/q"}"#, Some(Code::RefDangling)),
    // `/mount/commit` mounts a commit its repository does not hold.
    ("ref/unreadable.json", r#"{"$type": "lr/task/v1", "title": "t", "project": "/mount/commit/p"}"#, Some(Code::RefUnreadable)),
    ("ref/wrong.json", r#"{"$type": "lr/task/v1", "title": "t", "project": "/ref/dangling"}"#, Some(Code::RefWrongType)),
    ("ref/local.json", r#"{"$type": "lr/local/v1", "see": "/projects/p"}"#, None),
    ("ref/through.json", r#"{"$type": "lr/local/v1", "see": "/mount/m"}"#, Some(Code::RefThroughMount)),
    ("path/.json", "{}", Some(Code::PathMalformed)),
    ("path/x", "", Some(Code::PathShadowed)),
    ("path/x.json", "{}", Some(Code::PathShadowed)),
    ("link/broken.json", r#"{"$type": "board/mount/v1", "path": "/nowhere"}"#, Some(Code::RefDangling)),
    ("cycle/a.json", r#"{"$type": "board/mount/v1", "path": "/cycle/b"}"#, Some(Code::ResolveCycle)),
    ("cycle/b.json", r#"{"$type": "board/mount/v1", "path": "/cycle/a"}"#, Some(Code::ResolveCycle)),
    ("mount/invalid.json", r#"{"$type": "board/mount/v1", "path": "/x", "extra": 1}"#, Some(Code::MountInvalid)),
    ("mount/escape.json", r#"{"$type": "board/mount/v1", "path": "/../outside"}"#, Some(Code::MountInvalid)),
    (
        "mount/remote.json",
        r#"{"$type": "board/mount/v1", "repo": "https://example.com/b.git", "follow": "main", "commit": "0101010101010101010101010101010101010101"}"#,
        Some(Code::MountRemoteUnsupported),
    ),
    // Two repo records of one repository, and one of another.
    ("repos/a.json", r#"{"$type": "board/repo/v1", "remote": "example-org/a"}"#, Some(Code::RepoDuplicateRemote)),
    ("repos/again.json", r#"{"$type": "board/repo/v1", "remote": "example-org/a"}"#, Some(Code::RepoDuplicateRemote)),
    ("repos/b.json", r#"{"$type": "board/repo/v1", "remote": "example-org/b"}"#, None),
    ("repositories/example-org/c.json", r#"{"$type": "board/repo/v2", "remote": "example-org/c"}"#, None),
    ("repositories/example-org/elsewhere.json", r#"{"$type": "board/repo/v2", "remote": "example-org/c"}"#, Some(Code::RepoPathMismatch)),
    ("repositories/example-org/d.json", r#"{"$type": "board/repo/v2", "remote": "Example-Org/D"}"#, Some(Code::RepoInvalid)),
    // Only `.board/board.json` configures the board, but any file of its type must read as one.
    ("config/stray.json", r#"{"$type": "board/config/v1", "colour": "red"}"#, Some(Code::ConfigInvalid)),
    ("plugins/broken/plugin.json", r#"{"$type": "board/plugin-manifest/v1"}"#, Some(Code::PluginBadManifest)),
];

/// Exhibits in the root board that are symlinks: path, text and code. A
/// symlink to a file reads as that file.
#[rustfmt::skip]
const SYMLINKS: [(&str, &str, Option<Code>); 4] = [
    ("symlink/outside.json", "../../outside.json", Some(Code::SymlinkOutside)),
    ("symlink/loop.json", "loop.json", Some(Code::SymlinkLoop)),
    ("symlink/dangling.json", "nowhere.json", Some(Code::SymlinkDangling)),
    ("symlink/ok.json", "../record/untyped.json", None),
];

/// A mount of `repo` at `commit`, following `main`.
pub fn mount_of(repo: &str, commit: ObjectId) -> String {
    format!(
        r#"{{"$type": "board/mount/v1", "repo": "{repo}", "follow": "main", "commit": "{commit}"}}"#
    )
}

impl Seed {
    pub fn new() -> Self {
        let mounted = Scenario::new();
        // A mount of the mounted board's own repository, at an earlier
        // commit, repeats a board above it.
        let earlier = mounted.commit(&[("earlier.json", "{}")]);
        let again = mount_of(&mounted.path(), earlier);
        // Names a case-insensitive file system cannot hold, and a blob the
        // commit names but does not store, can only be in a commit.
        let in_mount: [(&str, Item<'_>, Code); 4] = [
            ("A.json", Item::File("{}"), Code::PathCaseCollision),
            ("a.json", Item::File("{}"), Code::PathCaseCollision),
            ("gone.json", Item::MissingBlob, Code::RepoUnreadable),
            ("again.json", Item::File(&again), Code::MountCycle),
        ];
        let items: Vec<(&[u8], Item<'_>)> = in_mount
            .iter()
            .map(|(path, item, _)| (path.as_bytes(), *item))
            .collect();
        let commit = mounted.commit_items(&items);
        let mut exhibits: Vec<Exhibit> = in_mount
            .into_iter()
            .map(|(path, _, code)| Exhibit {
                logical: Some(format!("/mount/m/{}", path.trim_end_matches(".json"))),
                path: path.to_owned(),
                code: Some(code),
            })
            .collect();

        let repo = mounted.path();
        let large = " ".repeat(16 * 1024 * 1024 + 1);
        let (no_repo, no_commit, mount) = (
            mount_of(&format!("{repo}/nowhere"), commit),
            mount_of(&repo, ObjectId::Sha1([9; 20])),
            mount_of(&repo, commit),
        );
        let mut root: Vec<(&str, Item<'_>, Option<Code>)> = TEXT
            .iter()
            .map(|(path, text, code)| (*path, Item::File(text), *code))
            .collect();
        root.extend([
            (
                "json/large.json",
                Item::File(&large),
                Some(Code::JsonTooLarge),
            ),
            (
                "json/latin1.json",
                Item::Bytes(b"\"\xe9\""),
                Some(Code::JsonNotUtf8),
            ),
            ("repo/nested", Item::Submodule, Some(Code::RepoSubmodule)),
            (
                "mount/repo.json",
                Item::File(&no_repo),
                Some(Code::MountRepoMissing),
            ),
            (
                "mount/commit.json",
                Item::File(&no_commit),
                Some(Code::MountCommitMissing),
            ),
            ("mount/m.json", Item::File(&mount), None),
        ]);
        root.extend(SYMLINKS.map(|(path, text, code)| (path, Item::Symlink(text), code)));
        // Resolving /hops/h0 follows 41 pointers, one more than the limit.
        let hops: Vec<(String, String)> = (0..=41)
            .map(|hop| {
                let text = if hop == 41 {
                    "{}".to_owned()
                } else {
                    format!(
                        r#"{{"$type": "board/mount/v1", "path": "/hops/h{}"}}"#,
                        hop + 1
                    )
                };
                (format!("hops/h{hop}.json"), text)
            })
            .collect();
        for (at, (path, text)) in hops.iter().enumerate() {
            let code = (at == 0).then_some(Code::ResolveTooManyHops);
            root.push((path, Item::File(text), code));
        }
        let board = Scenario::new();
        for (path, text) in SUPPORT {
            board.write(path, Item::File(text));
        }
        for (path, item, code) in root {
            board.write(path, item);
            let logical = match path.trim_end_matches(".json") {
                "path/" => None,
                name => Some(format!("/{name}")),
            };
            exhibits.push(Exhibit {
                logical,
                path: path.to_owned(),
                code,
            });
        }
        exhibits.extend(sealed(&board));
        Self {
            board,
            mounted,
            exhibits,
        }
    }
}

/// Writes a schema the walk's user cannot read and a record of its type, and
/// returns both as exhibits. Check reports both unreadable; a superuser reads
/// any file, so there both are ok.
fn sealed(board: &Scenario) -> [Exhibit; 2] {
    let (schema, record) = (
        ".board/types/lr/sealed/v1.schema.json",
        "record/sealed.json",
    );
    board
        .write(schema, Item::Unreadable(r#"{"type": "object"}"#))
        .write(record, Item::File(r#"{"$type": "lr/sealed/v1"}"#));
    let code = std::fs::File::open(board.workdir().join(schema))
        .is_err()
        .then_some(Code::RepoUnreadable);
    [schema, record].map(|path| Exhibit {
        logical: Some(format!("/{}", path.trim_end_matches(".json"))),
        path: path.to_owned(),
        code,
    })
}
