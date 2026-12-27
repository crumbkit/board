//! The example pre-push hook and gh wrapper the boundary plugin ships,
//! run as git and a shell run them: each calls the real `board` binary's
//! `boundary.check` in a personal board whose boundary covers
//! `github:octo/*` with a pattern file that holds `acme-\d{3}`, or, in
//! the tests under a `shaped` module, the shaped pattern file
//! [`SHAPED_PATTERNS`].

use std::path::PathBuf;
use std::process::{Command, Output as Ran};

use super::*;

/// The scripts, as the repository ships them.
const PRE_PUSH: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../plugins/boundary/examples/pre-push"
);
/// The helper `pre-push` sources from its own folder.
const PRE_PUSH_CHECK: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../plugins/boundary/examples/pre-push-check"
);
/// The program both scripts write the check's JSON with, from beside them.
const BOUNDARY_JSON: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../plugins/boundary/examples/boundary-json"
);
const GH: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../plugins/boundary/examples/gh"
);
/// A stub gh, which records its arguments and stdin in the directory
/// HERE names. It answers `repo view` as gh says which repository a
/// checkout's calls go to: the one `gh repo set-default` chose, else
/// origin's fetch URL, else its push URL, when that is a github.com URL.
/// Unlike gh, it resolves no ssh host alias.
const STUB_GH: &str = r#"#!/bin/sh
if [ "$*" = 'repo view --json nameWithOwner --jq .nameWithOwner' ]; then
  chosen=$(git config --get-regexp '^remote\..*\.gh-resolved$' | awk '$2 != "base" { print $2; exit }')
  if [ -n "$chosen" ]; then
    echo "$chosen"
    exit 0
  fi
  for url in "$(git remote get-url origin 2> /dev/null)" "$(git remote get-url --push origin 2> /dev/null)"; do
    case $url in
      https://github.com/*) url=${url#https://github.com/} ;;
      git@github.com:*) url=${url#git@github.com:} ;;
      *) continue ;;
    esac
    echo "${url%.git}"
    exit 0
  done
  echo 'none of the git remotes point to a known GitHub host' >&2
  exit 1
fi
printf '%s\n' "$@" > 'HERE/gh-argv.txt'
cat > 'HERE/gh-stdin.txt'
"#;
/// A stub ssh, which answers `ssh -G <host>` as ssh does with a config
/// whose host aliases HERE/ssh-config lists as `<alias> <host>` lines, and
/// fails as ssh does with a broken config while HERE/ssh-fails says yes.
/// It answers `ssh -V` as ssh does, which reads no config.
const STUB_SSH: &str = r#"#!/bin/sh
if [ "$*" = -V ]; then
  echo 'OpenSSH_stub' >&2
  exit 0
fi
if [ "$(cat 'HERE/ssh-fails' 2> /dev/null)" = yes ] || [ "$1" != -G ]; then
  echo 'ssh: cannot read its configuration' >&2
  exit 255
fi
shift
[ "$1" = -- ] && shift
name=$(awk -v alias="$1" '$1 == alias { print $2 }' 'HERE/ssh-config' 2> /dev/null)
printf 'host %s\nhostname %s\nport 22\n' "$1" "${name:-$1}"
"#;
/// A stub git that stands in for GitHub and runs the real git, REAL, for
/// everything else. It changes only `git ls-remote` of URL, without
/// `--get-url`, where URL may also carry a user part and port 443: it
/// records each such call in HERE/listed.txt, and when git's `insteadOf`
/// leaves the URL as it is, it answers for GitHub. It then refuses
/// `--heads` and `--branches` with exit 129, as a git that dropped them
/// would, fails while HERE/unreachable exists, naming the URL without its
/// user part as git does, and otherwise lists the bare repository TARGET.
/// When `insteadOf` rewrites the URL, the real git lists the repository
/// the rewrite names. While HERE/raw-prefix exists, it prints that file
/// ahead of the output of any call with `--pretty=raw`, and while
/// HERE/raw-sed exists, it edits that output with the sed script the file
/// holds.
const STUB_GIT: &str = r#"#!/bin/sh
if [ "${1:-}" = ls-remote ]; then
  asks=
  for each in "$@"; do
    case $each in
      --get-url) exec 'REAL' "$@" ;;
    esac
    shown=$(printf '%s' "$each" | sed 's#^\([a-z+]*://\)[^/]*@#\1#')
    if [ "$(printf '%s' "$shown" | sed 's#^https://github.com:443/#https://github.com/#')" = 'URL' ]; then
      asks=$each
    fi
  done
  if [ -n "$asks" ]; then
    echo listed >> 'HERE/listed.txt'
    shown=$(printf '%s' "$asks" | sed 's#^\([a-z+]*://\)[^/]*@#\1#')
    if [ "$('REAL' ls-remote --get-url "$asks")" = "$asks" ]; then
      for each in "$@"; do
        case $each in
          --heads | --branches)
            echo "error: unknown option \`${each#--}'" >&2
            exit 129
            ;;
        esac
      done
      if [ -e 'HERE/unreachable' ]; then
        echo "fatal: unable to access '$shown/'" >&2
        exit 128
      fi
      for each in "$@"; do
        shift
        if [ "$each" = "$asks" ]; then set -- "$@" 'TARGET'; else set -- "$@" "$each"; fi
      done
    fi
  fi
fi
if [ -e 'HERE/raw-prefix' ]; then
  for each in "$@"; do
    [ "$each" = --pretty=raw ] && { cat 'HERE/raw-prefix'; break; }
  done
fi
if [ -e 'HERE/raw-sed' ]; then
  for each in "$@"; do
    if [ "$each" = --pretty=raw ]; then
      'REAL' "$@" | sed -f 'HERE/raw-sed'
      exit 0
    fi
  done
fi
exec 'REAL' "$@"
"#;
/// A checkout's own pre-push hook, which records its arguments and stdin.
const OWN_HOOK: &str = r#"#!/bin/sh
printf '%s\n' "$@" > "$(git rev-parse --git-dir)/own-argv.txt"
cat > "$(git rev-parse --git-dir)/own-stdin.txt"
"#;
const ZERO: &str = "0000000000000000000000000000000000000000";

/// A text pattern in the shape the owner's build script gives it: it skips
/// an added diff line and a line that starts, after any spaces, with the
/// hook's `email: `, `name: ` or `tagger `, where a person's own name and
/// address belong.
macro_rules! installed_text {
    ($pattern:literal) => {
        concat!(r"^[ ]*(?:(?:[^ent +]|e(?:[^m]|m(?:[^a]|a(?:[^i]|i(?:[^l]|l(?:[^:]|:(?:[^ ]))))))|n(?:[^a]|a(?:[^m]|m(?:[^e]|e(?:[^:]|:(?:[^ ])))))|t(?:[^a]|a(?:[^g]|g(?:[^g]|g(?:[^e]|e(?:[^r]|r(?:[^ ]))))))).*|(?:email:|tagger|email|name:|tagge|emai|name|tagg|nam|tag|ema|na|em|ta|e|t|n))?(?:", $pattern, ")")
    };
}

/// A text pattern like [`installed_text`] whose skip for the hook's
/// `email: `, `name: ` and `tagger ` lines applies only at the start of
/// the line, so an indented `name: ` line is read.
macro_rules! anchored_text {
    ($pattern:literal) => {
        concat!(r"^(?:[ ]+(?:[^ +].*)?|(?:[^ent +]|e(?:[^m]|m(?:[^a]|a(?:[^i]|i(?:[^l]|l(?:[^:]|:(?:[^ ]))))))|n(?:[^a]|a(?:[^m]|m(?:[^e]|e(?:[^:]|:(?:[^ ])))))|t(?:[^a]|a(?:[^g]|g(?:[^g]|g(?:[^e]|e(?:[^r]|r(?:[^ ]))))))).*|(?:email:|tagger|email|name:|tagge|emai|name|tagg|nam|tag|ema|na|em|ta|e|t|n))?(?:", $pattern, ")")
    };
}

/// A pattern file in the shape the owner's pattern files are built in,
/// with text patterns made by `$text`, a made-up person, Zelphine, a
/// made-up word, zorblax, and made-up addresses. Each diff pattern matches
/// an added line, and one, for the made-up word quuxcorp, has no text
/// pattern beside it. The address patterns read only an `email: ` line and
/// the address of an unindented `tagger ` line.
macro_rules! shaped_file {
    ($text:ident) => {
        concat!(
            $text!("Zelphine"),
            "\n",
            $text!(r"acme-\d{3}"),
            "\n",
            $text!("zorblax"),
            "\n",
            r"^[ +]*\+.*Zelphine",
            "\n",
            r"^[ +]*\+.*acme-\d{3}",
            "\n",
            r"^[ +]*\+.*zorblax",
            "\n",
            r"^[ +]*\+.*quuxcorp",
            "\n",
            r"^email:[^@]*@(?:work-corp|acme-[0-9]{3})\.example$",
            "\n",
            r"^tagger [^<]*<(?:[^@]*@(?:work-corp|acme-[0-9]{3})\.example)> ",
            "\n",
        )
    };
}

/// The simple pattern file most tests read.
const SIMPLE_PATTERNS: &str = "acme-\\d{3}\n";
/// The shaped pattern file, with the installed shape's text patterns.
const SHAPED_PATTERNS: &str = shaped_file!(installed_text);
/// The shaped pattern file, with text patterns whose identity skip applies
/// only at the start of a line.
const ANCHORED_PATTERNS: &str = shaped_file!(anchored_text);

thread_local! {
    /// The pattern file each [`Machine`] this thread makes reads.
    static PATTERNS: std::cell::Cell<&'static str> = const { std::cell::Cell::new(SIMPLE_PATTERNS) };
}

/// Runs `test` with each [`Machine`] it makes reading [`SHAPED_PATTERNS`].
fn with_shaped_patterns(test: fn()) {
    PATTERNS.set(SHAPED_PATTERNS);
    test();
}

/// Runs `test` with each [`Machine`] it makes reading [`ANCHORED_PATTERNS`].
fn with_anchored_patterns(test: fn()) {
    PATTERNS.set(ANCHORED_PATTERNS);
    test();
}

/// Runs each named test of the module again, under the same name in a
/// module `shaped`, with the pattern file [`SHAPED_PATTERNS`].
macro_rules! shaped_twins {
    ($($test:ident),* $(,)?) => {
        mod shaped {
            $(
                #[test]
                fn $test() {
                    super::with_shaped_patterns(super::$test);
                }
            )*
        }
    };
}

/// The personal board, a checkout of octo/widgets, a directory of programs
/// that holds `board` and the stub gh, and a home.
struct Machine {
    personal: Personal,
    checkout: Scenario,
    bin: Scenario,
    home: tempfile::TempDir,
    with_board: bool,
}

impl Machine {
    #[expect(
        clippy::disallowed_methods,
        reason = "the test writes the owner's pattern file, outside the board"
    )]
    fn new() -> Self {
        let personal = Personal::enabling(&["boundary"]);
        let home = tempfile::tempdir().unwrap();
        let patterns = home.path().join("octo.txt");
        std::fs::write(&patterns, PATTERNS.get()).unwrap();
        let boundary = json!({
            "$type": "boundary/boundary/v2",
            "to": ["github:octo/*"],
            "says": "No client codes.",
            "patterns": patterns.display().to_string(),
        });
        personal.write("boundaries/octo.json", &boundary.to_string());
        let bin = Scenario::new();
        let here = bin.workdir().display().to_string();
        bin.write("gh", Item::Executable(&STUB_GH.replace("HERE", &here)));
        bin.write("ssh", Item::Executable(&STUB_SSH.replace("HERE", &here)));
        let target = home.path().join("target.git").display().to_string();
        let git = STUB_GIT
            .replace("REAL", &real_git().display().to_string())
            .replace("HERE", &here)
            .replace("URL", GITHUB)
            .replace("TARGET", &target);
        bin.write("git", Item::Executable(&git));
        std::os::unix::fs::symlink(crate::tests::help::binary(), bin.workdir().join("board"))
            .unwrap();
        let checkout = Scenario::new();
        let machine = Self {
            personal,
            checkout,
            bin,
            home,
            with_board: true,
        };
        machine.git(&[
            "remote",
            "add",
            "origin",
            "https://github.com/Octo/Widgets.git",
        ]);
        machine.commit("README", "hello\n", "Start", "a@example.com");
        machine
    }

    /// The `PATH` the scripts run with: `board`, gh and the stub git, or
    /// only gh and the stub git when the board is left out, then rg and jq, `/usr/bin` and `/bin`. rg
    /// and jq are linked into a directory of their own, so no other
    /// program beside them, such as an installed board, is found.
    #[expect(
        clippy::disallowed_methods,
        reason = "the test makes directories of the programs the scripts may find"
    )]
    fn path(&self) -> String {
        let link = |directory: &str, programs: &[(&str, PathBuf)]| {
            let directory = self.home.path().join(directory);
            if !directory.exists() {
                std::fs::create_dir(&directory).unwrap();
                for (name, program) in programs {
                    std::os::unix::fs::symlink(program, directory.join(name)).unwrap();
                }
            }
            directory.display().to_string()
        };
        let first = if self.with_board {
            self.bin.workdir().display().to_string()
        } else {
            link(
                "only-gh",
                &[
                    ("gh", self.bin.workdir().join("gh")),
                    ("git", self.bin.workdir().join("git")),
                ],
            )
        };
        let tools = link(
            "tools",
            &[("rg", super::rg()), ("jq", super::program("jq"))],
        );
        format!("{first}:{tools}:{PATH}")
    }

    /// `program` with `arguments` in the checkout, as a shell with this
    /// machine's `PATH` and the personal board's config runs it.
    fn run(&self, program: &str, arguments: &[&str], stdin: &str) -> Ran {
        self.run_with(program, arguments, stdin, &[])
    }

    /// [`Self::run`] with the variables `with` set as well.
    fn run_with(
        &self,
        program: &str,
        arguments: &[&str],
        stdin: &str,
        with: &[(&str, &str)],
    ) -> Ran {
        self.run_in(self.checkout.workdir(), program, arguments, stdin, with)
    }

    /// [`Self::run`] in the home, which is in no git checkout.
    fn run_outside(&self, program: &str, arguments: &[&str]) -> Ran {
        let ceiling = self.home.path().parent().unwrap().display().to_string();
        let with = [("GIT_CEILING_DIRECTORIES", ceiling.as_str())];
        self.run_in(self.home.path(), program, arguments, "", &with)
    }

    /// [`Self::run_with`] in `directory`.
    fn run_in(
        &self,
        directory: &std::path::Path,
        program: &str,
        arguments: &[&str],
        stdin: &str,
        with: &[(&str, &str)],
    ) -> Ran {
        use std::io::Write as _;
        let mut child = self
            .command(directory, program, arguments, with)
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(stdin.as_bytes())
            .unwrap();
        child.wait_with_output().unwrap()
    }

    /// The command [`Self::run_in`] starts, with its stdin, stdout and
    /// stderr piped.
    #[expect(
        clippy::disallowed_methods,
        reason = "git and a shell run the example scripts as child processes"
    )]
    fn command(
        &self,
        directory: &std::path::Path,
        program: &str,
        arguments: &[&str],
        with: &[(&str, &str)],
    ) -> Command {
        let mut command = Command::new(program);
        command
            .args(arguments)
            .current_dir(directory)
            .env_clear()
            .env("PATH", self.path())
            .env("HOME", self.home.path())
            .env("XDG_CONFIG_HOME", self.personal.xdg.workdir())
            .env("XDG_CACHE_HOME", self.home.path().join("cache"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .envs(with.iter().copied())
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());
        command
    }

    /// git in the checkout, which must succeed; what it printed.
    fn git(&self, arguments: &[&str]) -> String {
        let ran = self.run("git", arguments, "");
        assert!(ran.status.success(), "git {arguments:?}: {ran:?}");
        text(&ran.stdout).trim().to_owned()
    }

    /// Commits `file` holding `content` with `message` by `email`; its SHA.
    fn commit(&self, file: &str, content: &str, message: &str, email: &str) -> String {
        self.checkout.write(file, Item::File(content));
        self.git(&["add", "-A"]);
        let author = format!("user.email={email}");
        self.git(&["-c", "user.name=T", "-c", &author, "commit", "-qm", message]);
        self.git(&["rev-parse", "HEAD"])
    }

    /// The hook, run as git runs it for a push of `local` over `remote`
    /// to `main` at `url`.
    fn push(&self, url: &str, local: &str, remote: &str) -> Ran {
        self.push_as("origin", url, local, remote)
    }

    /// [`Self::push`] with `name` as the remote git names, which is the
    /// URL itself when the push names a URL rather than a remote.
    fn push_as(&self, name: &str, url: &str, local: &str, remote: &str) -> Ran {
        let line = format!("refs/heads/main {local} refs/heads/main {remote}\n");
        self.run(PRE_PUSH, &[name, url], &line)
    }

    /// The commit the remote holds: the first one.
    fn base(&self) -> String {
        self.git(&["rev-list", "--max-parents=0", "HEAD"])
    }

    /// The stub gh's recorded arguments, or none when it did not run.
    fn gh_argv(&self) -> Option<Vec<String>> {
        let argv = std::fs::read_to_string(self.bin.workdir().join("gh-argv.txt")).ok()?;
        Some(argv.lines().map(str::to_owned).collect())
    }

    fn gh_stdin(&self) -> String {
        std::fs::read_to_string(self.bin.workdir().join("gh-stdin.txt")).unwrap()
    }

    /// Makes the stub ssh resolve the host alias `alias` to `host`.
    fn ssh_maps(&self, alias: &str, host: &str) {
        let line = format!("{alias} {host}\n");
        self.bin.write("ssh-config", Item::File(&line));
    }

    /// Makes the stub ssh fail, or answer again.
    fn ssh_fails(&self, fails: bool) {
        let says = if fails { "yes\n" } else { "no\n" };
        self.bin.write("ssh-fails", Item::File(says));
    }

    /// Writes `content` to `name` in the home, outside the checkout; its
    /// absolute path.
    #[expect(
        clippy::disallowed_methods,
        reason = "the test writes the files a gh call names, outside the board"
    )]
    fn file(&self, name: &str, content: &str) -> String {
        let file = self.home.path().join(name);
        std::fs::write(&file, content).unwrap();
        file.display().to_string()
    }

    /// Makes a local bare repository stand in for the push target, holding
    /// each `(commit, ref)` of `refs` and nothing else, so that the stub
    /// git's `git ls-remote` of [`GITHUB`] reads it offline. As GitHub
    /// does, the target lists its `refs/pull/*` refs to a fetch and hides
    /// them from a push.
    fn serve(&self, refs: &[(&str, &str)]) {
        self.bare("target.git", refs);
    }

    /// Makes a local bare repository holding each `(commit, ref)` of `refs`
    /// a fetch mirror of the target: `url.<mirror>.insteadOf` rewrites
    /// [`GITHUB`] to it. origin's URL spells the repository in capitals, so
    /// the rewrite leaves origin, and the remotes the hook counts from it,
    /// alone.
    fn mirror(&self, refs: &[(&str, &str)]) {
        let mirror = self.bare("mirror.git", refs);
        self.git(&["config", &format!("url.{mirror}.insteadOf"), GITHUB]);
    }

    /// A bare repository `name` in the home, made afresh, holding each
    /// `(commit, ref)` of `refs` and hiding `refs/pull/*` from a push; its
    /// path.
    #[expect(
        clippy::disallowed_methods,
        reason = "the test replaces the bare repository that stands in for GitHub"
    )]
    fn bare(&self, name: &str, refs: &[(&str, &str)]) -> String {
        let bare = self.home.path().join(name);
        if bare.exists() {
            std::fs::remove_dir_all(&bare).unwrap();
        }
        let bare = bare.display().to_string();
        self.git(&["init", "-q", "--bare", &bare]);
        for (commit, refname) in refs {
            self.git(&["push", "-q", &bare, &format!("{commit}:{refname}")]);
        }
        self.git(&[
            "--git-dir",
            &bare,
            "config",
            "receive.hideRefs",
            "refs/pull",
        ]);
        bare
    }

    /// Makes the stub git print `lines` ahead of each `--pretty=raw` read.
    fn raw_prefix(&self, lines: &str) {
        self.bin.write("raw-prefix", Item::File(lines));
    }

    /// Makes the stub git edit each `--pretty=raw` read with the sed
    /// script `script`.
    fn raw_sed(&self, script: &str) {
        self.bin.write("raw-sed", Item::File(script));
    }

    /// Makes the stub git's `git ls-remote` of [`GITHUB`] fail, as it does
    /// when GitHub cannot be reached.
    fn unreachable(&self) {
        self.bin.write("unreachable", Item::File("yes\n"));
    }

    /// How many times the hook ran `git ls-remote` of [`GITHUB`] to list
    /// its refs.
    fn listed(&self) -> usize {
        std::fs::read_to_string(self.bin.workdir().join("listed.txt"))
            .map_or(0, |listed| listed.lines().count())
    }

    /// A branch rebased past a public commit by `public`: the target's main
    /// holds that commit on top of the first one, and its `feature` holds
    /// a clean commit on top of the first one, as do origin's tracking
    /// refs. The checkout's HEAD is `feature` rebased onto main. Returns
    /// the public commit, the target's `feature` and the rebased one.
    fn rebased_past(&self, public: &str) -> (String, String, String) {
        let main = self.git(&["rev-parse", "--abbrev-ref", "HEAD"]);
        self.git(&["checkout", "-qb", "feature"]);
        let feature = self.commit("f.txt", "fine\n", "Add a feature", "a@example.com");
        self.git(&["checkout", "-q", &main]);
        let merged = self.commit("p.txt", "fine\n", "Merge a pull request", public);
        self.git(&["checkout", "-q", "feature"]);
        let who = ["-c", "user.name=T", "-c", "user.email=a@example.com"];
        self.git(&[&who[..], &["rebase", "-q", &main]].concat());
        let rebased = self.git(&["rev-parse", "HEAD"]);
        self.git(&["update-ref", "refs/remotes/origin/main", &merged]);
        self.git(&["update-ref", "refs/remotes/origin/feature", &feature]);
        (merged, feature, rebased)
    }
}

/// Asserts that the hook refused `ran` for a match: it exits 1, and its
/// stderr names `boundary::check::failed` and holds each of `places`,
/// while neither stdout nor stderr holds any of `quotes`, the matched text.
#[track_caller]
fn refused_at(ran: &Ran, places: &[&str], quotes: &[&str]) {
    assert_eq!(ran.status.code(), Some(1), "{ran:?}");
    let said = text(&ran.stderr);
    assert!(said.contains("(boundary::check::failed)"), "{said}");
    for place in places {
        assert!(said.contains(place), "{place}: {said}");
    }
    for quote in quotes {
        assert!(!said.contains(quote), "{quote}: {said}");
        assert!(!text(&ran.stdout).contains(quote), "{quote}: {ran:?}");
    }
}

mod bytes;
mod hook;
mod parts;
mod push;
mod wrapper;

/// The git the scripts would find on `PATH` without the stub git.
fn real_git() -> PathBuf {
    std::env::split_paths(PATH)
        .map(|directory| directory.join("git"))
        .find(|git| git.is_file())
        .expect("these tests run the real git; install it in /usr/bin or /bin")
}

const GITHUB: &str = "https://github.com/octo/widgets.git";

#[test]
fn a_pushed_message_that_matches_refuses_and_its_clean_twin_passes() {
    let machine = Machine::new();
    let base = machine.base();
    let head = machine.commit("a.txt", "fine\n", "Fix acme-123's bug", "a@example.com");
    let refused = machine.push(GITHUB, &head, &base);
    let place = format!("/boundaries/octo: the message of commit {head}");
    refused_at(&refused, &[&place], &["acme-123"]);
    let clean = Machine::new();
    let base = clean.base();
    let head = clean.commit("a.txt", "fine\n", "Fix the bug", "a@example.com");
    let passed = clean.push(GITHUB, &head, &base);
    assert_eq!(passed.status.code(), Some(0), "{passed:?}");
}

#[test]
fn an_added_diff_line_that_matches_refuses_and_a_removed_one_passes() {
    let machine = Machine::new();
    let base = machine.base();
    let head = machine.commit("a.txt", "see acme-456\n", "Add a note", "a@example.com");
    let refused = machine.push(GITHUB, &head, &base);
    let place = format!("file a.txt line 1 of commit {head}");
    refused_at(&refused, &[&place], &["acme-456"]);
    let removed = machine.commit("a.txt", "see nothing\n", "Reword the note", "a@example.com");
    let passed = machine.push(GITHUB, &removed, &head);
    assert_eq!(passed.status.code(), Some(0), "{passed:?}");
}

#[test]
fn an_author_email_that_matches_refuses_and_a_clean_one_passes() {
    let machine = Machine::new();
    let base = machine.base();
    let head = machine.commit("a.txt", "fine\n", "Add a file", "dev@acme-789.example");
    let refused = machine.push(GITHUB, &head, &base);
    let place = format!("an author or committer address of commit {head}");
    refused_at(&refused, &[&place], &["acme-789"]);
    let clean = Machine::new();
    let base = clean.base();
    let head = clean.commit("a.txt", "fine\n", "Add a file", "dev@example.com");
    let passed = clean.push(GITHUB, &head, &base);
    assert_eq!(passed.status.code(), Some(0), "{passed:?}");
}

#[test]
fn a_new_branch_sends_what_no_remote_branch_has_and_a_ref_deletion_passes() {
    let machine = Machine::new();
    let head = machine.commit("a.txt", "fine\n", "Mention acme-321", "a@example.com");
    let refused = machine.push(GITHUB, &head, ZERO);
    assert_eq!(refused.status.code(), Some(1), "{refused:?}");
    let deleted = machine.push(GITHUB, ZERO, &head);
    assert_eq!(deleted.status.code(), Some(0), "{deleted:?}");
}

#[test]
fn the_checkouts_own_hook_runs_with_gits_arguments_and_refs_and_its_exit_is_the_hooks() {
    let machine = Machine::new();
    machine
        .checkout
        .write(".git/hooks/pre-push", Item::Executable(OWN_HOOK));
    let base = machine.base();
    let head = machine.commit("a.txt", "fine\n", "Fix the bug", "a@example.com");
    let passed = machine.push(GITHUB, &head, &base);
    assert_eq!(passed.status.code(), Some(0), "{passed:?}");
    let git = machine.checkout.workdir().join(".git");
    let argv = std::fs::read_to_string(git.join("own-argv.txt")).unwrap();
    assert_eq!(argv, format!("origin\n{GITHUB}\n"));
    let stdin = std::fs::read_to_string(git.join("own-stdin.txt")).unwrap();
    assert_eq!(
        stdin,
        format!("refs/heads/main {head} refs/heads/main {base}\n")
    );
    let failing = OWN_HOOK.replace("own-stdin.txt\"", "own-stdin.txt\"; exit 3");
    machine
        .checkout
        .write(".git/hooks/pre-push", Item::Executable(&failing));
    let failed = machine.push(GITHUB, &head, &base);
    assert_eq!(failed.status.code(), Some(3), "{failed:?}");
}

/// Writes a copy of the boundary plugin's code into the personal board,
/// which fails if it runs.
fn with_a_copy(machine: &Machine) {
    machine
        .personal
        .write(
            "plugins/boundary/plugin.json",
            r#"{"$type": "board/plugin/v1", "summary": "A copy.", "customises": "boundary"}"#,
        )
        .write("plugins/boundary/main.star", "fail('THE COPY RAN')\n");
}

/// The hook and the gh wrapper check text with the code built into Board
/// while the personal board holds a copy of the boundary plugin's code:
/// matching text is refused, clean text passes, and each run shows the
/// warning that the copy did not run.
#[test]
fn the_hook_and_the_gh_wrapper_run_the_built_in_check_beside_a_copy_and_show_its_warning() {
    let warned = "the board holds its own copy of the boundary plugin's code at /plugins/boundary/, and Board ran its built-in code instead";
    let machine = Machine::new();
    with_a_copy(&machine);
    let base = machine.base();
    let head = machine.commit("a.txt", "fine\n", "Fix acme-123's bug", "a@example.com");
    let refused = machine.push(GITHUB, &head, &base);
    let place = format!("the message of commit {head}");
    refused_at(&refused, &[&place, warned], &["acme-123", "THE COPY RAN"]);
    let clean = Machine::new();
    with_a_copy(&clean);
    let base = clean.base();
    let head = clean.commit("a.txt", "fine\n", "Fix the bug", "a@example.com");
    let passed = clean.push(GITHUB, &head, &base);
    assert_eq!(passed.status.code(), Some(0), "{passed:?}");
    assert!(text(&passed.stderr).contains(warned), "{passed:?}");
    let body = ["pr", "create", "--title", "Fix", "--body", "for acme-222"];
    let refused = clean.run(GH, &body, "");
    assert_eq!(refused.status.code(), Some(1), "{refused:?}");
    let said = text(&refused.stderr);
    assert!(said.contains("acme-222") && said.contains(warned), "{said}");
    assert!(!said.contains("THE COPY RAN"), "{said}");
    assert_eq!(clean.gh_argv(), None);
    let body = ["pr", "create", "--title", "Fix", "--body", "for the team"];
    let passed = clean.run(GH, &body, "");
    assert_eq!(passed.status.code(), Some(0), "{passed:?}");
    assert_eq!(clean.gh_argv().unwrap(), body);
}

#[test]
fn a_push_to_another_host_is_not_checked_and_one_to_github_is() {
    let machine = Machine::new();
    let base = machine.base();
    let head = machine.commit("a.txt", "fine\n", "Mention acme-111", "a@example.com");
    let elsewhere = machine.push("https://gitlab.example/octo/widgets.git", &head, &base);
    assert_eq!(elsewhere.status.code(), Some(0), "{elsewhere:?}");
    let github = machine.push("git@github.com:Octo/Widgets.git", &head, &base);
    assert_eq!(github.status.code(), Some(1), "{github:?}");
}

#[test]
fn without_board_on_path_the_hook_refuses_a_push_and_with_it_passes_one() {
    let mut machine = Machine::new();
    let base = machine.base();
    let head = machine.commit("a.txt", "fine\n", "Fix the bug", "a@example.com");
    machine.with_board = false;
    let refused = machine.push(GITHUB, &head, &base);
    assert_eq!(refused.status.code(), Some(1), "{refused:?}");
    assert!(
        text(&refused.stderr).contains("board is not on PATH"),
        "{refused:?}"
    );
    machine.with_board = true;
    let passed = machine.push(GITHUB, &head, &base);
    assert_eq!(passed.status.code(), Some(0), "{passed:?}");
}

#[test]
fn a_gh_body_that_matches_never_reaches_gh_and_a_clean_one_does_unchanged() {
    let machine = Machine::new();
    let refused = machine.run(
        GH,
        &["pr", "create", "--title", "Fix", "--body", "for acme-222"],
        "",
    );
    assert_eq!(refused.status.code(), Some(1), "{refused:?}");
    assert!(text(&refused.stderr).contains("acme-222"), "{refused:?}");
    assert_eq!(machine.gh_argv(), None);
    let clean = ["pr", "create", "--title", "Fix", "--body", "for the team"];
    let passed = machine.run(GH, &clean, "");
    assert_eq!(passed.status.code(), Some(0), "{passed:?}");
    assert_eq!(machine.gh_argv().unwrap(), clean);
}

#[test]
fn a_gh_body_on_stdin_is_checked_and_handed_on_and_a_matching_one_is_refused() {
    let machine = Machine::new();
    let arguments = [
        "issue",
        "create",
        "--repo",
        "Octo/Widgets",
        "--title",
        "T",
        "--body-file",
        "-",
    ];
    let refused = machine.run(GH, &arguments, "about acme-333\n");
    assert_eq!(refused.status.code(), Some(1), "{refused:?}");
    assert_eq!(machine.gh_argv(), None);
    let passed = machine.run(GH, &arguments, "about the team\n");
    assert_eq!(passed.status.code(), Some(0), "{passed:?}");
    assert_eq!(machine.gh_argv().unwrap(), arguments);
    assert_eq!(machine.gh_stdin(), "about the team\n");
}

#[test]
fn a_gh_api_write_is_checked_and_a_read_passes_through_unchecked() {
    let machine = Machine::new();
    let write = [
        "api",
        "repos/octo/widgets/issues/7/comments",
        "-f",
        "body=acme-444",
    ];
    let refused = machine.run(GH, &write, "");
    assert_eq!(refused.status.code(), Some(1), "{refused:?}");
    assert_eq!(machine.gh_argv(), None);
    let read = ["api", "repos/octo/widgets/issues?q=acme-444"];
    let passed = machine.run(GH, &read, "");
    assert_eq!(passed.status.code(), Some(0), "{passed:?}");
    assert_eq!(machine.gh_argv().unwrap(), read);
}

#[test]
fn gh_pr_view_passes_through_without_board_and_a_write_without_board_is_refused() {
    let mut machine = Machine::new();
    machine.with_board = false;
    let refused = machine.run(GH, &["pr", "comment", "7", "--body", "fine"], "");
    assert_eq!(refused.status.code(), Some(1), "{refused:?}");
    assert_eq!(machine.gh_argv(), None);
    let view = ["pr", "view", "7"];
    let passed = machine.run(GH, &view, "");
    assert_eq!(passed.status.code(), Some(0), "{passed:?}");
    assert_eq!(machine.gh_argv().unwrap(), view);
}

#[test]
fn a_github_url_the_hook_cannot_read_refuses_a_push_and_a_url_with_a_user_name_is_checked() {
    let machine = Machine::new();
    let base = machine.base();
    let head = machine.commit("a.txt", "fine\n", "Fix the bug", "a@example.com");
    for alias in [
        "git@github-work:octo/widgets.git",
        "https://github.com/octo/widgets/extra.git",
    ] {
        let refused = machine.push(alias, &head, &base);
        assert_eq!(refused.status.code(), Some(1), "{alias}: {refused:?}");
        assert!(
            text(&refused.stderr).contains("cannot tell which GitHub repository"),
            "{alias}: {refused:?}"
        );
    }
    let user = "https://someone@github.com/Octo/Widgets.git";
    let passed = machine.push(user, &head, &base);
    assert_eq!(passed.status.code(), Some(0), "{passed:?}");
    let matching = machine.commit("b.txt", "fine\n", "Mention acme-654", "a@example.com");
    let refused = machine.push(user, &matching, &head);
    let place = format!("the message of commit {matching}");
    refused_at(&refused, &[&place], &["acme-654"]);
}

#[test]
fn a_new_branch_pushed_to_a_url_sends_only_what_no_remote_branch_has_and_new_text_is_checked() {
    let machine = Machine::new();
    let known = machine.commit("a.txt", "fine\n", "Mention acme-555", "a@example.com");
    machine.git(&["update-ref", "refs/remotes/origin/main", &known]);
    machine.serve(&[(&known, "refs/heads/main")]);
    let clean = machine.commit("b.txt", "fine\n", "Fix the bug", "a@example.com");
    let passed = machine.push_as(GITHUB, GITHUB, &clean, ZERO);
    assert_eq!(passed.status.code(), Some(0), "{passed:?}");
    let matching = machine.commit("c.txt", "fine\n", "Mention acme-556", "a@example.com");
    let refused = machine.push_as(GITHUB, GITHUB, &matching, ZERO);
    let place = format!("the message of commit {matching}");
    refused_at(&refused, &[&place], &["acme-556", "acme-555"]);
    assert!(!text(&refused.stderr).contains(&known), "{refused:?}");
}

/// The personal checkout's origin, which no boundary covers.
const PERSONAL: &str = "https://github.com/someone/personal.git";

#[test]
fn a_gh_comment_on_a_covered_url_is_checked_from_another_checkout_and_a_clean_one_passes() {
    let machine = Machine::new();
    machine.git(&["remote", "set-url", "origin", PERSONAL]);
    for arguments in [
        &[
            "pr",
            "comment",
            "https://github.com/Octo/Widgets/pull/7",
            "--body",
            "acme-123",
        ][..],
        &[
            "issue",
            "comment",
            "--body",
            "acme-123",
            "https://github.com/octo/widgets/issues/9",
        ],
        &[
            "pr",
            "review",
            "http://github.com/octo/widgets/pull/7/files",
            "-c",
            "-b",
            "acme-123",
        ],
    ] {
        let refused = machine.run(GH, arguments, "");
        assert_eq!(refused.status.code(), Some(1), "{arguments:?}: {refused:?}");
        let said = text(&refused.stderr);
        assert!(
            said.contains("github:octo/widgets"),
            "{arguments:?}: {said}"
        );
        assert_eq!(machine.gh_argv(), None, "{arguments:?}");
    }
    let clean = [
        "pr",
        "comment",
        "https://github.com/Octo/Widgets/pull/7",
        "--body",
        "fine",
    ];
    let passed = machine.run(GH, &clean, "");
    assert_eq!(passed.status.code(), Some(0), "{passed:?}");
    assert_eq!(machine.gh_argv().unwrap(), clean);
}

#[test]
fn a_url_and_a_repo_that_disagree_are_refused_and_ones_that_agree_pass() {
    let machine = Machine::new();
    let url = "https://github.com/octo/widgets/pull/7";
    let refused = machine.run(
        GH,
        &[
            "pr",
            "comment",
            url,
            "--repo",
            "someone/personal",
            "--body",
            "fine",
        ],
        "",
    );
    assert_eq!(refused.status.code(), Some(1), "{refused:?}");
    assert!(text(&refused.stderr).contains("disagree"), "{refused:?}");
    assert_eq!(machine.gh_argv(), None);
    let refused = machine.run_with(
        GH,
        &["pr", "comment", url, "--body", "fine"],
        "",
        &[("GH_REPO", "someone/personal")],
    );
    assert_eq!(refused.status.code(), Some(1), "{refused:?}");
    assert_eq!(machine.gh_argv(), None);
    let agreeing = [
        "pr",
        "comment",
        url,
        "--repo",
        "Octo/Widgets",
        "--body",
        "fine",
    ];
    let passed = machine.run(GH, &agreeing, "");
    assert_eq!(passed.status.code(), Some(0), "{passed:?}");
    assert_eq!(machine.gh_argv().unwrap(), agreeing);
}

#[test]
fn a_gh_write_is_checked_for_every_github_remote_and_one_with_only_an_uncovered_remote_passes() {
    let machine = Machine::new();
    machine.git(&["remote", "set-url", "origin", PERSONAL]);
    machine.git(&[
        "remote",
        "add",
        "upstream",
        "https://github.com/octo/widgets.git",
    ]);
    let arguments = ["pr", "comment", "7", "--body", "acme-123"];
    let refused = machine.run(GH, &arguments, "");
    assert_eq!(refused.status.code(), Some(1), "{refused:?}");
    assert!(
        text(&refused.stderr).contains("github:octo/widgets"),
        "{refused:?}"
    );
    assert_eq!(machine.gh_argv(), None);
    machine.git(&["remote", "remove", "upstream"]);
    let passed = machine.run(GH, &arguments, "");
    assert_eq!(passed.status.code(), Some(0), "{passed:?}");
    assert_eq!(machine.gh_argv().unwrap(), arguments);
}

#[test]
fn a_gh_write_from_a_remote_it_cannot_read_is_refused_and_a_readable_one_passes() {
    let machine = Machine::new();
    machine.git(&[
        "remote",
        "set-url",
        "origin",
        "git@github-work:octo/widgets.git",
    ]);
    let arguments = ["pr", "comment", "7", "--body", "fine"];
    let refused = machine.run(GH, &arguments, "");
    assert_eq!(refused.status.code(), Some(1), "{refused:?}");
    assert!(
        text(&refused.stderr).contains("cannot tell which GitHub repository"),
        "{refused:?}"
    );
    assert_eq!(machine.gh_argv(), None);
    machine.git(&[
        "remote",
        "set-url",
        "origin",
        "git@github.com:octo/widgets.git",
    ]);
    let passed = machine.run(GH, &arguments, "");
    assert_eq!(passed.status.code(), Some(0), "{passed:?}");
    assert_eq!(machine.gh_argv().unwrap(), arguments);
}

#[test]
fn a_graphql_write_without_gh_repo_is_refused_and_one_with_gh_repo_is_checked_against_it() {
    let machine = Machine::new();
    let arguments = ["api", "graphql", "-f", "query=mutation { note }"];
    let refused = machine.run(GH, &arguments, "");
    assert_eq!(refused.status.code(), Some(1), "{refused:?}");
    assert!(text(&refused.stderr).contains("GH_REPO"), "{refused:?}");
    assert_eq!(machine.gh_argv(), None);
    let matching = ["api", "graphql", "-f", "query=mutation { acme-123 }"];
    let refused = machine.run_with(GH, &matching, "", &[("GH_REPO", "octo/widgets")]);
    assert_eq!(refused.status.code(), Some(1), "{refused:?}");
    assert!(text(&refused.stderr).contains("acme-123"), "{refused:?}");
    assert_eq!(machine.gh_argv(), None);
    let passed = machine.run_with(GH, &arguments, "", &[("GH_REPO", "octo/widgets")]);
    assert_eq!(passed.status.code(), Some(0), "{passed:?}");
    assert_eq!(machine.gh_argv().unwrap(), arguments);
}

/// Runs each of `refused` through the wrapper, which must refuse it for
/// `github:octo/widgets` before gh runs, then `passed`, which must reach
/// gh unchanged.
fn refuses_each_for_octo_and_passes(machine: &Machine, refused: &[&[&str]], passed: &[&str]) {
    for arguments in refused {
        let ran = machine.run(GH, arguments, "");
        assert_eq!(ran.status.code(), Some(1), "{arguments:?}: {ran:?}");
        let said = text(&ran.stderr);
        assert!(
            said.contains("github:octo/widgets"),
            "{arguments:?}: {said}"
        );
        assert_eq!(machine.gh_argv(), None, "{arguments:?}");
    }
    let ran = machine.run(GH, passed, "");
    assert_eq!(ran.status.code(), Some(0), "{passed:?}: {ran:?}");
    assert_eq!(machine.gh_argv().unwrap(), passed);
}

#[test]
fn a_flag_before_the_subcommand_or_a_new_alias_is_a_checked_write_and_a_clean_one_passes() {
    let machine = Machine::new();
    machine.git(&["remote", "set-url", "origin", PERSONAL]);
    refuses_each_for_octo_and_passes(
        &machine,
        &[
            &[
                "pr",
                "-R",
                "octo/widgets",
                "comment",
                "7",
                "--body",
                "acme-123",
            ],
            &[
                "pr",
                "new",
                "--repo",
                "octo/widgets",
                "-t",
                "t",
                "--body",
                "acme-123",
            ],
            &[
                "issue",
                "new",
                "-Rocto/widgets",
                "-t",
                "t",
                "-b",
                "acme-123",
            ],
            &["release", "new", "v1", "-R=octo/widgets", "-n", "acme-123"],
            &["pr", "review", "7", "-cR", "octo/widgets", "-b", "acme-123"],
        ],
        &["pr", "-R", "octo/widgets", "comment", "7", "--body", "fine"],
    );
}

#[test]
fn a_command_off_the_read_list_is_a_checked_write_and_a_listed_read_runs_unchecked() {
    let machine = Machine::new();
    machine.git(&["remote", "set-url", "origin", PERSONAL]);
    refuses_each_for_octo_and_passes(
        &machine,
        &[
            &[
                "repo",
                "create",
                "octo/widgets",
                "--description",
                "acme-123",
            ],
            &[
                "label",
                "create",
                "x",
                "-R",
                "octo/widgets",
                "-d",
                "acme-123",
            ],
            &["pr", "frobnicate", "--repo", "octo/widgets", "acme-123"],
        ],
        &["repo", "create", "octo/widgets", "--description", "fine"],
    );
    let read = [
        "pr",
        "list",
        "--repo",
        "octo/widgets",
        "--search",
        "acme-123",
    ];
    let ran = machine.run(GH, &read, "");
    assert_eq!(ran.status.code(), Some(0), "{ran:?}");
    assert_eq!(machine.gh_argv().unwrap(), read);
}

#[test]
fn outside_a_checkout_a_write_naming_no_repository_is_refused_and_one_naming_one_runs() {
    let machine = Machine::new();
    let refused = machine.run_outside(GH, &["label", "create", "x"]);
    assert_eq!(refused.status.code(), Some(1), "{refused:?}");
    assert!(
        text(&refused.stderr).contains("cannot tell which GitHub repository"),
        "{refused:?}"
    );
    assert_eq!(machine.gh_argv(), None);
    for arguments in [
        &["pr", "list"][..],
        &["label", "create", "x", "--repo", "octo/widgets"],
    ] {
        let ran = machine.run_outside(GH, arguments);
        assert_eq!(ran.status.code(), Some(0), "{arguments:?}: {ran:?}");
        assert_eq!(machine.gh_argv().unwrap(), arguments);
    }
}

#[test]
fn an_api_write_is_checked_against_its_endpoint_after_any_flag_and_as_an_absolute_url() {
    let machine = Machine::new();
    machine.git(&["remote", "set-url", "origin", PERSONAL]);
    let comments = "repos/octo/widgets/issues/7/comments";
    let absolute = "https://api.github.com/repos/Octo/Widgets/issues/7/comments";
    refuses_each_for_octo_and_passes(
        &machine,
        &[
            &["api", "--method=POST", comments, "-f", "body=acme-123"],
            &["api", "--paginate", comments, "-f", "body=acme-123"],
            &["api", "-i", comments, "-f", "body=acme-123"],
            &[
                "api",
                "-H",
                "Accept: x",
                "--silent",
                comments,
                "-fbody=acme-123",
            ],
            &["api", absolute, "-f", "body=acme-123"],
        ],
        &["api", "--method=POST", comments, "-f", "body=fine"],
    );
}

#[test]
fn an_api_write_to_an_endpoint_naming_no_repository_is_refused_and_a_graphql_one_needs_gh_repo() {
    let machine = Machine::new();
    for arguments in [
        &["api", "-X", "POST", "user/repos", "-f", "name=x"][..],
        &["api", "repos/{owner}/widgets/labels", "-f", "name=x"],
    ] {
        let refused = machine.run(GH, arguments, "");
        assert_eq!(refused.status.code(), Some(1), "{arguments:?}: {refused:?}");
        assert!(
            text(&refused.stderr).contains("cannot tell which GitHub repository"),
            "{arguments:?}: {refused:?}"
        );
        assert_eq!(machine.gh_argv(), None, "{arguments:?}");
    }
    let graphql = [
        "api",
        "--silent",
        "graphql",
        "-f",
        "query=mutation { note }",
    ];
    let refused = machine.run(GH, &graphql, "");
    assert_eq!(refused.status.code(), Some(1), "{refused:?}");
    assert!(text(&refused.stderr).contains("GH_REPO"), "{refused:?}");
    assert_eq!(machine.gh_argv(), None);
    for arguments in [
        &[
            "api",
            "-X",
            "POST",
            "repos/octo/widgets/labels",
            "-f",
            "name=x",
        ][..],
        &["api", "repos/{owner}/{repo}/labels", "-f", "name=x"],
    ] {
        let passed = machine.run(GH, arguments, "");
        assert_eq!(passed.status.code(), Some(0), "{arguments:?}: {passed:?}");
        assert_eq!(machine.gh_argv().unwrap(), arguments);
    }
    let passed = machine.run_with(GH, &graphql, "", &[("GH_REPO", "octo/widgets")]);
    assert_eq!(passed.status.code(), Some(0), "{passed:?}");
    assert_eq!(machine.gh_argv().unwrap(), graphql);
}

#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "the test writes the body files a gh call names, outside the board"
)]
fn a_body_file_attached_to_its_flag_is_read_and_checked_and_a_clean_one_passes() {
    let machine = Machine::new();
    let matching = machine.home.path().join("matching.md");
    std::fs::write(&matching, "about acme-123\n").unwrap();
    let clean = machine.home.path().join("clean.md");
    std::fs::write(&clean, "about the team\n").unwrap();
    let (matching, clean) = (matching.display(), clean.display());
    for arguments in [
        vec![
            "pr".to_owned(),
            "comment".into(),
            "7".into(),
            format!("-F{matching}"),
        ],
        vec![
            "pr".into(),
            "comment".into(),
            "7".into(),
            format!("-F={matching}"),
        ],
        vec![
            "pr".into(),
            "review".into(),
            "7".into(),
            "-cF".into(),
            matching.to_string(),
        ],
        vec![
            "api".into(),
            "repos/octo/widgets/issues/7/comments".into(),
            format!("-Fbody=@{matching}"),
        ],
    ] {
        let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
        let refused = machine.run(GH, &arguments, "");
        assert_eq!(refused.status.code(), Some(1), "{arguments:?}: {refused:?}");
        assert!(
            text(&refused.stderr).contains("acme-123"),
            "{arguments:?}: {refused:?}"
        );
        assert_eq!(machine.gh_argv(), None, "{arguments:?}");
    }
    let missing = machine.run(GH, &["pr", "comment", "7", "-F/no/such/file"], "");
    assert_eq!(missing.status.code(), Some(1), "{missing:?}");
    assert!(text(&missing.stderr).contains("cannot read"), "{missing:?}");
    assert_eq!(machine.gh_argv(), None);
    let attached = format!("-F{clean}");
    let passed_arguments = ["pr", "comment", "7", attached.as_str()];
    let passed = machine.run(GH, &passed_arguments, "");
    assert_eq!(passed.status.code(), Some(0), "{passed:?}");
    assert_eq!(machine.gh_argv().unwrap(), passed_arguments);
}

#[test]
fn a_write_naming_another_repository_is_also_checked_for_the_checkouts_remotes() {
    let machine = Machine::new();
    let arguments = [
        "pr",
        "comment",
        "7",
        "--repo",
        "someone/personal",
        "--body",
        "acme-123",
    ];
    let refused = machine.run(GH, &arguments, "");
    assert_eq!(refused.status.code(), Some(1), "{refused:?}");
    assert!(
        text(&refused.stderr).contains("github:octo/widgets"),
        "{refused:?}"
    );
    assert_eq!(machine.gh_argv(), None);
    machine.git(&[
        "remote",
        "set-url",
        "origin",
        "git@github-work:octo/widgets.git",
    ]);
    let clean = [
        "pr",
        "comment",
        "7",
        "--repo",
        "someone/personal",
        "--body",
        "fine",
    ];
    let unread = machine.run(GH, &clean, "");
    assert_eq!(unread.status.code(), Some(1), "{unread:?}");
    assert!(
        text(&unread.stderr).contains("cannot tell which GitHub repository"),
        "{unread:?}"
    );
    assert_eq!(machine.gh_argv(), None);
    machine.git(&["remote", "set-url", "origin", PERSONAL]);
    let passed = machine.run(GH, &clean, "");
    assert_eq!(passed.status.code(), Some(0), "{passed:?}");
    assert_eq!(machine.gh_argv().unwrap(), clean);
}

#[test]
fn a_push_to_a_url_checks_what_only_another_repositorys_remote_holds_and_skips_the_targets_own() {
    let machine = Machine::new();
    machine.git(&["remote", "set-url", "origin", PERSONAL]);
    let known = machine.commit("a.txt", "fine\n", "Mention acme-555", "a@example.com");
    machine.git(&["update-ref", "refs/remotes/origin/main", &known]);
    let clean = machine.commit("b.txt", "fine\n", "Fix the bug", "a@example.com");
    let refused = machine.push_as(GITHUB, GITHUB, &clean, ZERO);
    let place = format!("the message of commit {known}");
    refused_at(&refused, &[&place], &["acme-555"]);
    machine.git(&[
        "remote",
        "add",
        "widgets",
        "git@github.com:Octo/Widgets.git",
    ]);
    machine.git(&["update-ref", "refs/remotes/widgets/main", &known]);
    machine.serve(&[(&known, "refs/heads/main")]);
    let passed = machine.push_as(GITHUB, GITHUB, &clean, ZERO);
    assert_eq!(passed.status.code(), Some(0), "{passed:?}");
}

#[test]
fn a_line_a_merge_adds_is_checked_and_a_clean_merge_passes() {
    for (added, refuses) in [("see acme-777\n", true), ("see nothing\n", false)] {
        let machine = Machine::new();
        let base = machine.base();
        let main = machine.git(&["rev-parse", "--abbrev-ref", "HEAD"]);
        machine.git(&["checkout", "-qb", "side"]);
        machine.commit("side.txt", "side\n", "Add a side file", "a@example.com");
        machine.git(&["checkout", "-q", &main]);
        machine.commit("main.txt", "main\n", "Add a main file", "a@example.com");
        let who = ["-c", "user.name=T", "-c", "user.email=a@example.com"];
        machine.git(&[&who[..], &["merge", "-q", "--no-ff", "--no-commit", "side"]].concat());
        machine.checkout.write("merged.txt", Item::File(added));
        machine.git(&["add", "merged.txt"]);
        machine.git(&[&who[..], &["commit", "-qm", "Merge side"]].concat());
        let head = machine.git(&["rev-parse", "HEAD"]);
        let ran = machine.push(GITHUB, &head, &base);
        assert_eq!(
            ran.status.code(),
            Some(i32::from(refuses)),
            "{added}: {ran:?}"
        );
        if refuses {
            let place = format!("file merged.txt line 1 of commit {head}");
            refused_at(&ran, &[&place], &["acme-777"]);
        }
    }
}

shaped_twins!(
    a_pushed_message_that_matches_refuses_and_its_clean_twin_passes,
    an_added_diff_line_that_matches_refuses_and_a_removed_one_passes,
    an_author_email_that_matches_refuses_and_a_clean_one_passes,
    a_new_branch_sends_what_no_remote_branch_has_and_a_ref_deletion_passes,
    a_push_to_another_host_is_not_checked_and_one_to_github_is,
    a_github_url_the_hook_cannot_read_refuses_a_push_and_a_url_with_a_user_name_is_checked,
    a_new_branch_pushed_to_a_url_sends_only_what_no_remote_branch_has_and_new_text_is_checked,
    a_push_to_a_url_checks_what_only_another_repositorys_remote_holds_and_skips_the_targets_own,
    a_line_a_merge_adds_is_checked_and_a_clean_merge_passes,
);

/// A pattern file of four lines whose third matches `fake-id-` and five
/// digits.
const NUMBERED_PATTERNS: &str = "zorblax\nquux-[0-9]{3}\nfake-id-\\d{5}\nnever-seen\n";

#[test]
fn a_file_line_that_matches_names_its_file_line_and_pattern_line_and_quotes_none_of_it() {
    let machine = Machine::new();
    machine.file("octo.txt", NUMBERED_PATTERNS);
    let base = machine.base();
    let listed = "one\ntwo\nthree\nsee fake-id-12345 here\n";
    let list = machine.commit("notes/list.txt", listed, "Add a list", "a@example.com");
    let ten = (1..=10)
        .map(|n| format!("line {n}\n"))
        .collect::<Vec<_>>()
        .concat();
    machine.commit("b.txt", &ten, "Add b", "a@example.com");
    let edited = ten.replace("line 7\n", "line 7 fake-id-67890\n");
    let edit = machine.commit(
        "b.txt",
        &format!("top\n{edited}"),
        "Edit b",
        "a@example.com",
    );
    let refused = machine.push(GITHUB, &edit, &base);
    let first =
        format!("/boundaries/octo: file notes/list.txt line 4 of commit {list}; pattern line 3\n");
    let second = format!("/boundaries/octo: file b.txt line 8 of commit {edit}; pattern line 3\n");
    refused_at(&refused, &[&first, &second], &["fake-id-"]);

    let clean = Machine::new();
    clean.file("octo.txt", NUMBERED_PATTERNS);
    let base = clean.base();
    let listed = "one\ntwo\nthree\nsee nothing here\n";
    let head = clean.commit("notes/list.txt", listed, "Add a list", "a@example.com");
    let passed = clean.push(GITHUB, &head, &base);
    assert_eq!(passed.status.code(), Some(0), "{passed:?}");
}

#[test]
fn a_match_in_a_message_and_an_author_address_names_each_kind_and_commit_and_quotes_neither() {
    let machine = Machine::new();
    let base = machine.base();
    let head = machine.commit(
        "a.txt",
        "fine\n",
        "Mention acme-321",
        "dev@acme-654.example",
    );
    let refused = machine.push(GITHUB, &head, &base);
    let message = format!("/boundaries/octo: the message of commit {head}; pattern line 1\n");
    let address = format!(
        "/boundaries/octo: an author or committer address of commit {head}; pattern line 1\n"
    );
    refused_at(&refused, &[&message, &address], &["acme-321", "acme-654"]);

    let clean = Machine::new();
    let base = clean.base();
    let head = clean.commit("a.txt", "fine\n", "Mention the team", "dev@example.com");
    let passed = clean.push(GITHUB, &head, &base);
    assert_eq!(passed.status.code(), Some(0), "{passed:?}");
}

#[test]
fn a_match_in_a_path_or_a_branch_name_names_its_kind_and_commit_and_never_the_name() {
    let machine = Machine::new();
    let base = machine.base();
    let head = machine.commit(
        "acme-123/notes.txt",
        "see acme-456\n",
        "Add notes",
        "a@example.com",
    );
    let refused = machine.push(GITHUB, &head, &base);
    let path = format!("/boundaries/octo: the path of a file in commit {head}; pattern line 1\n");
    let line = format!(
        "/boundaries/octo: line 1 of a file in commit {head}, whose path matches a pattern too; pattern line 1\n"
    );
    refused_at(
        &refused,
        &[&path, &line],
        &["acme-123", "acme-456", "notes.txt"],
    );

    // A new branch sends every commit, so the branch name is checked in a
    // checkout whose commits are all clean.
    let branched = Machine::new();
    let clean = branched.commit("b.txt", "fine\n", "Add b", "a@example.com");
    let line = format!("refs/heads/acme-999-new {clean} refs/heads/acme-999-new {ZERO}\n");
    let named = branched.run(PRE_PUSH, &["origin", GITHUB], &line);
    let place = format!("/boundaries/octo: the branch name pushed at {clean}; pattern line 1\n");
    refused_at(&named, &[&place], &["acme-999"]);
    let line = format!("refs/heads/topic {clean} refs/heads/topic {ZERO}\n");
    let passed = branched.run(PRE_PUSH, &["origin", GITHUB], &line);
    assert_eq!(passed.status.code(), Some(0), "{passed:?}");

    let clean = Machine::new();
    let base = clean.base();
    let head = clean.commit(
        "plain/notes.txt",
        "see nothing\n",
        "Add notes",
        "a@example.com",
    );
    let passed = clean.push(GITHUB, &head, &base);
    assert_eq!(passed.status.code(), Some(0), "{passed:?}");
}

#[test]
fn a_refusal_names_the_first_20_matches_and_counts_the_rest() {
    for (count, more) in [(25, Some("pre-push:   and 5 more\n")), (20, None)] {
        let machine = Machine::new();
        let base = machine.base();
        let lines = (100..100 + count)
            .map(|n| format!("acme-{n}\n"))
            .collect::<Vec<_>>()
            .concat();
        let head = machine.commit("a.txt", &lines, "Add codes", "a@example.com");
        let refused = machine.push(GITHUB, &head, &base);
        let total = format!("Each of the {count} match(es)");
        refused_at(&refused, &[&total], &["acme-1"]);
        let said = text(&refused.stderr);
        assert_eq!(
            said.matches("pre-push:   /boundaries/octo: ").count(),
            20,
            "{said}"
        );
        assert!(said.contains("file a.txt line 20 of commit"), "{said}");
        assert!(!said.contains("file a.txt line 21 of commit"), "{said}");
        assert_eq!(said.contains(" more\n"), more.is_some(), "{said}");
        if let Some(more) = more {
            assert!(said.contains(more), "{said}");
        }
    }
    let clean = Machine::new();
    let base = clean.base();
    let lines = (100..125)
        .map(|n| format!("item-{n}\n"))
        .collect::<Vec<_>>()
        .concat();
    let head = clean.commit("a.txt", &lines, "Add items", "a@example.com");
    let passed = clean.push(GITHUB, &head, &base);
    assert_eq!(passed.status.code(), Some(0), "{passed:?}");
}

#[test]
fn a_pattern_that_does_not_compile_refuses_as_cannot_run_and_prints_no_pattern() {
    let machine = Machine::new();
    let file = machine.file("octo.txt", "acme-\\d{3}\nsecret-word-(\n");
    let base = machine.base();
    let head = machine.commit("a.txt", "fine\n", "Fix the bug", "a@example.com");
    let refused = machine.push(GITHUB, &head, &base);
    assert_eq!(refused.status.code(), Some(1), "{refused:?}");
    let said = text(&refused.stderr);
    assert!(said.contains("(boundary::check::cannot_run)"), "{said}");
    let command = format!("rg --no-config --text --file '{file}' - < /dev/null");
    assert!(said.contains(&command), "{said}");
    assert!(!said.contains("secret-word"), "{said}");
    machine.file("octo.txt", SIMPLE_PATTERNS);
    let passed = machine.push(GITHUB, &head, &base);
    assert_eq!(passed.status.code(), Some(0), "{passed:?}");
}

#[test]
fn a_check_that_answers_another_code_prints_the_command_that_leaves_out_matches() {
    let machine = Machine::new();
    let base = machine.base();
    let head = machine.commit("a.txt", "fine\n", "Fix the bug", "a@example.com");
    let config = machine.personal.xdg.workdir().join("board/config.json");
    let known = std::fs::read_to_string(&config).unwrap();
    let missing = machine
        .home
        .path()
        .join("no-such-board")
        .display()
        .to_string();
    machine.personal.xdg.write(
        "board/config.json",
        Item::File(&json!({"personal": missing}).to_string()),
    );
    let refused = machine.push(GITHUB, &head, &base);
    assert_eq!(refused.status.code(), Some(1), "{refused:?}");
    let said = text(&refused.stderr);
    assert!(
        said.contains("the boundary check exited 1 with code board::"),
        "{said}"
    );
    let command = "| board --personal --json call boundary.check --stdin 2> /dev/null | jq -c '{code, found: [.fields.findings[]? | {boundary, line}], checked: .data.output.boundaries}'";
    assert!(said.contains(command), "{said}");
    assert!(
        !said.contains("board --personal call boundary.check"),
        "{said}"
    );
    machine
        .personal
        .xdg
        .write("board/config.json", Item::File(&known));
    let passed = machine.push(GITHUB, &head, &base);
    assert_eq!(passed.status.code(), Some(0), "{passed:?}");
}

#[test]
fn a_refusal_with_200_pattern_lines_names_the_last_one_in_bounded_time() {
    let mut patterns = (1..200)
        .map(|n| format!("never-{n}-[0-9]{{3}}\n"))
        .collect::<Vec<_>>()
        .concat();
    patterns.push_str("acme-\\d{3}\n");
    let machine = Machine::new();
    machine.file("octo.txt", &patterns);
    let base = machine.base();
    let head = machine.commit("a.txt", "see acme-135\n", "Add a note", "a@example.com");
    let started = std::time::Instant::now();
    let refused = machine.push(GITHUB, &head, &base);
    let took = started.elapsed();
    let place = format!("/boundaries/octo: file a.txt line 1 of commit {head}; pattern line 200\n");
    refused_at(&refused, &[&place], &["acme-135"]);
    assert!(took < std::time::Duration::from_secs(60), "{took:?}");
    let clean = machine.commit("a.txt", "see nothing\n", "Reword the note", "a@example.com");
    let passed = machine.push(GITHUB, &clean, &head);
    assert_eq!(passed.status.code(), Some(0), "{passed:?}");
}
