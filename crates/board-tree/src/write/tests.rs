use std::io::Write;

use super::replace::write_temporary;
use super::*;

fn failure() -> io::Error {
    io::Error::other("the disk is full")
}

#[test]
fn a_write_that_fails_is_put_failed_and_a_read_that_fails_is_unreadable() {
    let path = PathBuf::from("/board/tasks/a.json");
    let write = WriteError::Io {
        path: path.clone(),
        source: failure(),
    };
    let unsynced = WriteError::Unsynced {
        path: path.clone(),
        source: failure(),
    };
    let read = WriteError::from(GitError::File {
        path,
        source: failure(),
    });
    assert_eq!(write.code(), Code::PutFailed);
    assert_eq!(unsynced.code(), Code::PutFailed);
    assert!(
        unsynced.to_string().contains("may already be in place"),
        "nobody may read it as nothing written"
    );
    assert_eq!(read.code(), Code::RepoUnreadable);
}

#[test]
fn a_refused_write_names_its_path_and_a_failed_one_names_nothing() {
    let path: LogicalPath = "/vendor/x".parse().unwrap();
    let mount: LogicalPath = "/vendor".parse().unwrap();
    let refused = WriteError::ThroughMount {
        path,
        mount: mount.clone(),
        why: Box::new(crate::Through::Mounted),
        inside: None,
    };
    assert_eq!(refused.code(), Code::PutThroughMount);
    assert_eq!(
        refused.to_string(),
        "/vendor/x cannot be written: it is in the board mounted at /vendor"
    );
    assert_eq!(refused.fields(), Fields::at(&mount));
    let failed = WriteError::Io {
        path: PathBuf::from("/board/vendor/x.json"),
        source: failure(),
    };
    assert_eq!(failed.fields(), Fields::default());
}

#[test]
fn a_write_refused_over_a_symlink_names_its_path_and_the_symlink() {
    let path: LogicalPath = "/x/y".parse().unwrap();
    let refused = WriteError::Symlink {
        path: path.clone(),
        symlink: "x".to_owned(),
    };
    assert_eq!(refused.code(), Code::PutSymlink);
    assert_eq!(refused.fields(), Fields::at(&path));
    assert_eq!(
        refused.to_string(),
        "/x/y cannot be written: x is a symlink"
    );
}

#[test]
fn a_write_that_reaches_a_file_that_is_not_a_record_names_that_file() {
    let path: LogicalPath = "/plain.md/a".parse().unwrap();
    let file: LogicalPath = "/plain.md".parse().unwrap();
    let refused = WriteError::NotARecord {
        path,
        file: file.clone(),
    };
    assert_eq!(refused.code(), Code::RecordNotARecord);
    assert_eq!(
        refused.to_string(),
        "/plain.md/a cannot be written: /plain.md is not a record"
    );
    assert_eq!(refused.fields(), Fields::at(&file));
}

#[test]
fn a_file_refused_at_a_json_name_names_the_file_and_at_a_directory_says_so() {
    let path: LogicalPath = "/tasks/a".parse().unwrap();
    let record = WriteError::NotAFile {
        path: path.clone(),
        file: Some("tasks/a.json".to_owned()),
    };
    assert_eq!(record.code(), Code::PutNotAFile);
    assert_eq!(
        record.to_string(),
        "/tasks/a cannot hold a file: tasks/a.json is read as a record"
    );
    assert_eq!(record.fields(), Fields::at(&path));
    let directory = WriteError::NotAFile {
        path: path.clone(),
        file: None,
    };
    assert_eq!(
        directory.to_string(),
        "/tasks/a cannot hold a file: it is a directory"
    );
    assert_eq!(directory.fields(), Fields::at(&path));
}

#[test]
fn a_write_into_git_names_the_file_it_would_write() {
    let path: LogicalPath = "/sub/GIT~1/y".parse().unwrap();
    let refused = WriteError::InGit {
        path: path.clone(),
        file: "sub/GIT~1/y.json".to_owned(),
    };
    assert_eq!(refused.code(), Code::PathMalformed);
    assert_eq!(
        refused.to_string(),
        "/sub/GIT~1/y cannot be written: sub/GIT~1/y.json would be in git's own directory"
    );
    assert_eq!(refused.fields(), Fields::at(&path));
}

#[test]
fn a_write_the_walk_would_degrade_gives_a_reason_for_each_code_instead_of_the_code() {
    let path: LogicalPath = "/x".parse().unwrap();
    let cases = [
        (
            Code::PathShadowed,
            "it would share its name with another entry beside it",
        ),
        (
            Code::PathCaseCollision,
            "it would differ only in case from another entry beside it",
        ),
        (Code::PathMalformed, "it would have no valid logical path"),
        (
            Code::RepoUnreadable,
            "it would be beside an entry that may share its name and cannot be read",
        ),
    ];
    for (code, reason) in cases {
        let refused = WriteError::Degraded {
            path: path.clone(),
            code,
        };
        assert_eq!(refused.code(), code);
        assert_eq!(
            refused.to_string(),
            format!("/x cannot be written: {reason}")
        );
        assert_eq!(refused.fields(), Fields::at(&path));
    }
}

#[test]
fn a_write_that_cannot_be_resolved_names_the_resolver_s_path_unless_git_failed() {
    let path: LogicalPath = "/l/x".parse().unwrap();
    let link: LogicalPath = "/l".parse().unwrap();
    let dangling = WriteError::Unresolved {
        path: path.clone(),
        source: ResolveError::Dangling {
            path: path.clone(),
            link: link.clone(),
            target: "/y".parse().unwrap(),
        },
    };
    assert_eq!(dangling.code(), Code::RefDangling);
    assert_eq!(
        dangling.to_string(),
        "/l/x cannot be written: the link at /l points to /y, which is missing"
    );
    assert_eq!(dangling.fields(), Fields::at(&link).with("target", "/y"));
    let git = WriteError::Unresolved {
        path: path.clone(),
        source: ResolveError::Git(GitError::File {
            path: PathBuf::from("/board/l.json"),
            source: failure(),
        }),
    };
    assert_eq!(git.code(), Code::RepoUnreadable);
    assert_eq!(git.fields(), Fields::at(&path));
}

#[test]
fn a_write_refused_for_its_own_path_says_it_and_names_any_other_path() {
    let at = |path: &str| path.parse::<LogicalPath>().unwrap();
    let commit = ObjectId::Sha1([0xab; 20]);
    let errors = |path: LogicalPath| {
        [
            (
                ResolveError::Submodule { path: path.clone() },
                "reaches a submodule, which is not descended".to_owned(),
            ),
            (
                ResolveError::Unreadable { path: path.clone() },
                "reaches a file that cannot be read".to_owned(),
            ),
            (
                ResolveError::InvalidPointer {
                    path: path.clone(),
                    pointer: "l.json".to_owned(),
                    source: std::sync::Arc::new(board_model::PointerError::Target),
                },
                r#"reaches the invalid pointer "l.json": pointer must hold either path, or repo, follow and commit"#.to_owned(),
            ),
            (
                ResolveError::RepoMissing {
                    path: path.clone(),
                    repo: "../gone".to_owned(),
                },
                r#"mounts the repository "../gone", which cannot be opened"#.to_owned(),
            ),
            (
                ResolveError::CommitMissing {
                    path: path.clone(),
                    commit,
                },
                format!("mounts commit {commit}, which its repository does not hold"),
            ),
            (
                ResolveError::Cycle { path: path.clone() },
                "returns to a board and path it already resolved through a pointer".to_owned(),
            ),
            (
                ResolveError::TooManyHops { path },
                "follows more than 40 pointers".to_owned(),
            ),
        ]
    };
    for (source, predicate) in errors(at("/l/x")) {
        assert_eq!(source.to_string(), format!("/l/x {predicate}"));
        let refused = WriteError::Unresolved {
            path: at("/l/x"),
            source,
        };
        assert_eq!(
            refused.to_string(),
            format!("/l/x cannot be written: it {predicate}")
        );
    }
    for (source, predicate) in errors(at("/l")) {
        let refused = WriteError::Unresolved {
            path: at("/l/x"),
            source,
        };
        assert_eq!(
            refused.to_string(),
            format!("/l/x cannot be written: /l {predicate}")
        );
    }
}

#[test]
fn a_write_refused_by_an_error_that_does_not_start_with_its_path_keeps_the_message() {
    let path: LogicalPath = "/l/x".parse().unwrap();
    let git = GitError::File {
        path: PathBuf::from("/board/l.json"),
        source: failure(),
    };
    let git_message = git.to_string();
    for (source, message) in [
        (
            ResolveError::not_found(&path, LogicalPath::root()),
            "nothing is at /l/x".to_owned(),
        ),
        (
            ResolveError::Shadowed {
                path: path.clone(),
                segment: "x".to_owned(),
            },
            r#""x" in /l/x names more than one entry"#.to_owned(),
        ),
        (ResolveError::Git(git), git_message),
    ] {
        assert_eq!(source.to_string(), message);
        let refused = WriteError::Unresolved {
            path: path.clone(),
            source,
        };
        assert_eq!(
            refused.to_string(),
            format!("/l/x cannot be written: {message}")
        );
    }
}

/// Counts the writes that reach it, as each one is a system call on a file.
struct Counting {
    calls: usize,
    bytes: Vec<u8>,
}

impl Write for Counting {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.calls += 1;
        self.bytes.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn an_index_of_thousands_of_entries_reaches_the_file_in_a_few_writes() {
    let scenario = board_scenario::Scenario::new();
    let files: Vec<(String, &str)> = (0..2000)
        .map(|at| (format!("tasks/t{at}.json"), "{}"))
        .collect();
    let borrowed: Vec<(&str, &str)> = files.iter().map(|(p, c)| (p.as_str(), *c)).collect();
    let commit = scenario.commit(&borrowed);
    let git = gix::open(scenario.workdir()).unwrap();
    let commit = gix::ObjectId::try_from(commit.as_bytes()).unwrap();
    let tree = git.find_commit(commit).unwrap().tree_id().unwrap();
    let index = git.index_from_tree(&tree).unwrap();
    let mut out = Counting {
        calls: 0,
        bytes: Vec::new(),
    };
    entries::write_index(&index, &mut out).unwrap();
    assert!(
        out.calls <= 4,
        "{} writes for {} entries; each is a system call on a file",
        out.calls,
        index.entries().len()
    );
    assert!(out.bytes.len() > 2000 * 60, "the whole index is written");
}

/// Tests hold a write at its temporary file by making that file a FIFO. A
/// FIFO cannot be flushed: Linux refuses `fsync` on one with `EINVAL`,
/// where macOS accepts it, so the write must not ask.
#[test]
fn a_temporary_file_that_is_a_fifo_is_written_without_asking_to_flush_it() {
    let scenario = board_scenario::Scenario::new();
    scenario.write(".t.board-tmp", board_scenario::Item::Fifo);
    let directory = scenario.workdir().to_path_buf();
    let reading = std::thread::spawn({
        let fifo = directory.join(".t.board-tmp");
        move || fs::read(fifo).unwrap()
    });
    write_temporary(
        &directory.join(".t.board-tmp"),
        &directory.join("t.json"),
        b"bytes",
        Executable::KEPT,
    )
    .unwrap();
    assert_eq!(reading.join().unwrap(), b"bytes");
}

#[test]
fn a_replaced_file_holds_the_new_bytes_keeps_its_permissions_and_leaves_no_temporary_file() {
    use std::os::unix::fs::PermissionsExt;
    let scenario = board_scenario::Scenario::new();
    scenario.write("t.json", board_scenario::Item::File("old"));
    let target = scenario.workdir().join("t.json");
    fs::set_permissions(&target, fs::Permissions::from_mode(0o600)).unwrap();
    replace(&target, b"new").unwrap();
    assert_eq!(fs::read(&target).unwrap(), b"new");
    let mode = fs::metadata(&target).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);
    assert!(!scenario.workdir().join(".t.json.board-tmp").exists());
}

/// A file made executable gains the bit for each of the owner, the group
/// and others that may read it, and keeps a bit one of them already has.
#[test]
fn a_file_made_executable_keeps_an_executable_bit_it_already_had() {
    use std::os::unix::fs::PermissionsExt;
    let scenario = board_scenario::Scenario::new();
    scenario.write("t.json", board_scenario::Item::File("old"));
    let target = scenario.workdir().join("t.json");
    fs::set_permissions(&target, fs::Permissions::from_mode(0o654)).unwrap();
    let temporary = scenario.workdir().join(".t.json.board-tmp");
    let executable = Executable {
        bit: true,
        replaces: true,
    };
    write_temporary(&temporary, &target, b"new", executable).unwrap();
    let mode = fs::metadata(&temporary).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o755, "the group's bit stays");
}

#[test]
fn a_replace_that_cannot_rename_leaves_the_target_and_removes_its_temporary_file() {
    let scenario = board_scenario::Scenario::new();
    scenario.write("d/kept.json", board_scenario::Item::File("{}"));
    let target = scenario.workdir().join("d");
    replace(&target, b"new").unwrap_err();
    assert!(scenario.workdir().join("d/kept.json").exists());
    assert!(!scenario.workdir().join(".d.board-tmp").exists());
}

/// The temporary files `store_outside` or `replace` could leave beside
/// the file `name` in `directory`.
fn temporary_files(directory: &Path, name: &str) -> Vec<String> {
    let prefix = format!(".{name}.");
    fs::read_dir(directory)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|entry| entry.starts_with(&prefix))
        .collect()
}

/// Five mebibytes, so that a write takes long enough to overlap others.
fn five_mebibytes() -> Vec<u8> {
    (0..5u32 * 1024 * 1024)
        .map(|i| u8::try_from(i % 251).unwrap_or_default())
        .collect()
}

#[test]
fn concurrent_stores_of_one_name_leave_it_whole_and_no_temporary_file() {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Barrier};
    let store = tempfile::tempdir().unwrap();
    let directory = store.path().join("objects");
    let bytes = Arc::new(five_mebibytes());
    let writers = 8;
    let barrier = Arc::new(Barrier::new(writers + 1));
    let done = Arc::new(AtomicBool::new(false));
    let reader = std::thread::spawn({
        let (target, bytes, barrier, done) = (
            directory.join("digest"),
            Arc::clone(&bytes),
            Arc::clone(&barrier),
            Arc::clone(&done),
        );
        move || {
            barrier.wait();
            let mut seen = 0;
            while !done.load(Ordering::Acquire) {
                match fs::read(&target) {
                    Ok(read) => {
                        assert!(read == *bytes, "a reader saw part of the stored file");
                        seen += 1;
                    }
                    Err(error) => assert_eq!(error.kind(), io::ErrorKind::NotFound),
                }
            }
            seen
        }
    });
    let handles: Vec<_> = (0..writers)
        .map(|_| {
            let (directory, bytes, barrier) =
                (directory.clone(), Arc::clone(&bytes), Arc::clone(&barrier));
            std::thread::spawn(move || {
                barrier.wait();
                for _ in 0..20 {
                    outside::store_outside(&directory, "digest", &bytes).unwrap();
                }
            })
        })
        .collect();
    for handle in handles {
        handle.join().unwrap();
    }
    done.store(true, Ordering::Release);
    reader.join().unwrap();
    assert!(fs::read(directory.join("digest")).unwrap() == *bytes);
    assert_eq!(temporary_files(&directory, "digest"), Vec::<String>::new());
}

/// A file another writer is filling, or one a killed writer left, sits at
/// a temporary name; a store opens, truncates, renames and removes neither.
#[test]
fn a_store_never_touches_a_temporary_file_another_writer_is_filling() {
    use std::os::unix::fs::MetadataExt;
    let store = tempfile::tempdir().unwrap();
    let directory = store.path();
    let bytes = five_mebibytes();
    let half = &bytes[..bytes.len() / 2];
    let planted = [
        directory.join(format!(".digest.{}.0.tmp", std::process::id())),
        directory.join(".digest.board-tmp"),
    ];
    let inodes: Vec<u64> = planted
        .iter()
        .map(|path| {
            fs::write(path, half).unwrap();
            fs::metadata(path).unwrap().ino()
        })
        .collect();
    let target = outside::store_outside(directory, "digest", &bytes).unwrap();
    assert_eq!(target, directory.join("digest"));
    assert!(fs::read(&target).unwrap() == bytes);
    for (path, inode) in planted.iter().zip(inodes) {
        assert_eq!(
            fs::metadata(path).unwrap().ino(),
            inode,
            "{}",
            path.display()
        );
        assert!(fs::read(path).unwrap() == half, "{}", path.display());
    }
    assert_eq!(temporary_files(directory, "digest").len(), 2);
}

#[test]
fn a_store_that_cannot_rename_leaves_the_target_and_removes_only_its_own_temporary_file() {
    let store = tempfile::tempdir().unwrap();
    let directory = store.path();
    fs::create_dir(directory.join("digest")).unwrap();
    fs::write(directory.join("digest/kept"), b"kept").unwrap();
    let other = directory.join(".digest.board-tmp");
    fs::write(&other, b"another writer's").unwrap();
    let error = outside::store_outside(directory, "digest", b"new").unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::IsADirectory);
    assert!(
        error
            .to_string()
            .starts_with("cannot rename the temporary file over "),
        "{error}"
    );
    // The operating system's reason follows the step, as a full disk's
    // "No space left on device" would.
    assert!(error.to_string().contains("Is a directory"), "{error}");
    assert_eq!(fs::read(directory.join("digest/kept")).unwrap(), b"kept");
    assert_eq!(fs::read(&other).unwrap(), b"another writer's");
    assert_eq!(
        temporary_files(directory, "digest"),
        vec![".digest.board-tmp".to_owned()]
    );
}
