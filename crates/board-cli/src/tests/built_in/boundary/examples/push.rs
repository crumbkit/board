//! The example pre-push hook run by a real `git push`, which puts git's
//! own exec folder first on the hook's PATH, to a local bare repository
//! that a git remote helper serves under a GitHub URL; the one network
//! call the hook makes, `git ls-remote`, with the pusher's own programs,
//! ssh command and credential helper and with no prompt; a partial clone,
//! whose missing objects the hook never fetches; and the hook's inner run,
//! which never prompts.

use std::path::Path;

use super::*;

/// The URL the real pushes go to: a GitHub URL whose scheme git hands to
/// the remote helper `git-remote-git+https`, found on the pusher's PATH.
const SPELLED: &str = "git+https://github.com/octo/widgets.git";

/// A git remote helper that stands in for GitHub. Each call appends to
/// HERE/helper.txt one `<GIT_TERMINAL_PROMPT>|<GIT_SSH_COMMAND>|<GIT_ASKPASS>`
/// line, each value as the helper got it or `unset`. While HERE/needs-auth
/// exists, it asks `git credential fill` for github.com, as git does for an
/// https remote, and fails when that fails. It then serves the bare
/// repository TARGET.
const STUB_HELPER: &str = r#"#!/bin/sh
printf '%s|%s|%s\n' "${GIT_TERMINAL_PROMPT-unset}" "${GIT_SSH_COMMAND-unset}" "${GIT_ASKPASS-unset}" >> 'HERE/helper.txt'
if [ -e 'HERE/needs-auth' ]; then
  printf 'protocol=https\nhost=github.com\n\n' | git credential fill > /dev/null || exit 128
fi
exec git remote-ext "$1" 'git %s TARGET'
"#;

/// A checkout's own pre-push hook that records the PATH it was given,
/// which the hook hands on as git gave it.
const PATH_HOOK: &str = r#"#!/bin/sh
printf '%s\n' "$PATH" > "$(git rev-parse --git-dir)/own-path.txt"
cat > /dev/null
"#;

/// An askpass program that records the `GIT_TERMINAL_PROMPT` it ran under
/// in HERE/asked.txt and answers `octo`.
const ASKPASS: &str = r#"#!/bin/sh
printf '%s\n' "${GIT_TERMINAL_PROMPT-unset}" >> 'HERE/asked.txt'
echo octo
"#;

/// A credential helper named by name, as `!gh auth git-credential` names
/// gh, that answers every `get` with a made-up user and password.
const CREDENTIAL: &str = r#"#!/bin/sh
[ "$1" = get ] && printf 'username=octo\npassword=made-up-word\n'
exit 0
"#;

/// Sets `machine` up for a real push of a new branch that makes the hook
/// ask the target what it holds: core.hooksPath names a folder that holds
/// the hook, the checkout's own hook records its PATH, origin's URL is
/// [`SPELLED`], and the target and origin/main hold a public commit by
/// `public` that a clean commit, HEAD, sits on. Returns HEAD.
#[expect(
    clippy::disallowed_methods,
    reason = "the test makes the hooks folder that core.hooksPath names"
)]
fn pushing(machine: &Machine, public: &str) -> String {
    let here = machine.bin.workdir().display().to_string();
    let helper = STUB_HELPER
        .replace("HERE", &here)
        .replace("TARGET", &target(machine));
    machine
        .bin
        .write("git-remote-git+https", Item::Executable(&helper));
    let hooks = machine.home.path().join("hooks");
    std::fs::create_dir(&hooks).unwrap();
    std::os::unix::fs::symlink(PRE_PUSH, hooks.join("pre-push")).unwrap();
    std::os::unix::fs::symlink(PRE_PUSH_CHECK, hooks.join("pre-push-check")).unwrap();
    std::os::unix::fs::symlink(BOUNDARY_JSON, hooks.join("boundary-json")).unwrap();
    machine.git(&["config", "core.hooksPath", &hooks.display().to_string()]);
    machine
        .checkout
        .write(".git/hooks/pre-push", Item::Executable(PATH_HOOK));
    machine.git(&["remote", "set-url", "origin", SPELLED]);
    let merged = machine.commit("p.txt", "fine\n", "Merge a pull request", public);
    machine.git(&["update-ref", "refs/remotes/origin/main", &merged]);
    machine.serve(&[(&merged, "refs/heads/main")]);
    machine.commit("f.txt", "fine\n", "Add a feature", "a@example.com")
}

/// The bare repository the stub helper serves.
fn target(machine: &Machine) -> String {
    machine.home.path().join("target.git").display().to_string()
}

/// A real `git push` of HEAD to `branch` of origin, with the variables
/// `with` set as well.
fn push_head(machine: &Machine, branch: &str, with: &[(&str, &str)]) -> Ran {
    let refspec = format!("HEAD:refs/heads/{branch}");
    machine.run_with("git", &["push", "-q", "origin", &refspec], "", with)
}

/// The commit the target's `branch` holds, or nothing.
fn held(machine: &Machine, branch: &str) -> Option<String> {
    let reference = format!("refs/heads/{branch}");
    let target = target(machine);
    let ran = machine.run(
        "git",
        &[
            "--git-dir",
            &target,
            "rev-parse",
            "--verify",
            "-q",
            &reference,
        ],
        "",
    );
    ran.status
        .success()
        .then(|| text(&ran.stdout).trim().to_owned())
}

/// The lines a file the stubs write in the programs folder holds, or none.
fn lines(machine: &Machine, file: &str) -> Vec<String> {
    std::fs::read_to_string(machine.bin.workdir().join(file))
        .map_or_default(|read| read.lines().map(str::to_owned).collect())
}

#[test]
fn a_real_push_runs_the_hook_with_gits_exec_folder_first_and_ls_remote_finds_the_pushers_programs()
{
    let machine = Machine::new();
    let head = pushing(&machine, "dev@acme-789.example");
    let pushed = push_head(&machine, "feature", &[]);
    assert_eq!(pushed.status.code(), Some(0), "{pushed:?}");
    assert_eq!(held(&machine, "feature").as_deref(), Some(head.as_str()));
    let exec = machine.git(&["--exec-path"]);
    let given =
        std::fs::read_to_string(machine.checkout.workdir().join(".git/own-path.txt")).unwrap();
    assert_eq!(
        given.trim().split(':').next(),
        Some(exec.as_str()),
        "{given}"
    );
    assert!(Path::new(&exec).join("git").is_file(), "{exec}");
    let calls = lines(&machine, "helper.txt");
    assert!(
        calls.iter().any(|call| call == "0|ssh -o BatchMode=yes|"),
        "{calls:?}"
    );

    let refused = machine.commit("g.txt", "fine\n", "Add more", "dev@acme-790.example");
    let ran = push_head(&machine, "more", &[]);
    assert_ne!(ran.status.code(), Some(0), "{ran:?}");
    let place = format!("an author or committer address of commit {refused}");
    refused_at(&ran, &[&place], &["acme-790", "acme-789"]);
    assert!(!text(&ran.stderr).contains(&head), "{ran:?}");
    assert_eq!(held(&machine, "more"), None, "{refused}");
}

#[test]
fn ls_remote_runs_the_pushers_own_ssh_command_in_batch_mode() {
    let machine = Machine::new();
    pushing(&machine, "dev@acme-789.example");
    let configured = machine.run(
        "git",
        &[
            "-c",
            "core.sshCommand=fake-ssh -p 2222",
            "push",
            "-q",
            "origin",
            "HEAD:refs/heads/one",
        ],
        "",
    );
    assert_eq!(configured.status.code(), Some(0), "{configured:?}");
    let given = push_head(&machine, "two", &[("GIT_SSH_COMMAND", "other-ssh -i key")]);
    assert_eq!(given.status.code(), Some(0), "{given:?}");
    let program = push_head(&machine, "three", &[("GIT_SSH", "/opt/my ssh/it's")]);
    assert_eq!(program.status.code(), Some(0), "{program:?}");
    let calls = lines(&machine, "helper.txt");
    for expected in [
        "0|fake-ssh -p 2222 -o BatchMode=yes|",
        "0|other-ssh -i key -o BatchMode=yes|",
        r"0|'/opt/my ssh/it'\''s' -o BatchMode=yes|",
    ] {
        assert!(
            calls.iter().any(|call| call == expected),
            "{expected}: {calls:?}"
        );
    }
}

#[test]
fn ls_remote_that_needs_credentials_never_prompts_and_a_helper_on_the_pushers_path_answers() {
    let machine = Machine::new();
    let head = pushing(&machine, "dev@acme-789.example");
    let here = machine.bin.workdir().display().to_string();
    machine
        .bin
        .write("askpass", Item::Executable(&ASKPASS.replace("HERE", &here)));
    machine.bin.write("needs-auth", Item::File("yes\n"));
    let askpass = machine.bin.workdir().join("askpass").display().to_string();
    let with = [("GIT_ASKPASS", askpass.as_str())];
    let refused = push_head(&machine, "feature", &with);
    assert_eq!(refused.status.code(), Some(1), "{refused:?}");
    let said = text(&refused.stderr);
    assert!(said.contains("git ls-remote"), "{said}");
    assert!(said.contains("terminal prompts disabled"), "{said}");
    assert!(!said.contains("boundary::check"), "{said}");
    assert_eq!(held(&machine, "feature"), None);
    let asked = lines(&machine, "asked.txt");
    assert!(!asked.iter().any(|prompt| prompt == "0"), "{asked:?}");

    machine
        .bin
        .write("fake-credential", Item::Executable(CREDENTIAL));
    machine.git(&["config", "credential.helper", "!fake-credential"]);
    let passed = push_head(&machine, "feature", &with);
    assert_eq!(passed.status.code(), Some(0), "{passed:?}");
    assert_eq!(held(&machine, "feature").as_deref(), Some(head.as_str()));
    let asked = lines(&machine, "asked.txt");
    assert!(!asked.iter().any(|prompt| prompt == "0"), "{asked:?}");
}

#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "the test writes a file in a partial clone outside the board"
)]
fn a_hook_in_a_partial_clone_never_fetches_a_missing_object() {
    let machine = Machine::new();
    let first = machine.commit("a.txt", "one\n", "Add a", "a@example.com");
    let second = machine.commit("a.txt", "second\n", "Change a", "a@example.com");
    let upstream = machine.bare("upstream.git", &[(&second, "refs/heads/main")]);
    machine.git(&[
        "--git-dir",
        &upstream,
        "config",
        "uploadpack.allowFilter",
        "true",
    ]);
    let partial = machine.home.path().join("partial");
    let partial_at = partial.display().to_string();
    let from = format!("file://{upstream}");
    machine.git(&[
        "clone",
        "-q",
        "-b",
        "main",
        "--filter=blob:none",
        &from,
        &partial_at,
    ]);
    let here = machine.bin.workdir().display().to_string();
    let wrapper =
        format!("#!/bin/sh\necho fetched >> '{here}/fetched.txt'\nexec git upload-pack \"$@\"\n");
    machine.bin.write("upload-pack", Item::Executable(&wrapper));
    let wrapper_at = machine.bin.workdir().join("upload-pack");
    let in_partial =
        |arguments: &[&str]| machine.git(&[&["-C", partial_at.as_str()], arguments].concat());
    in_partial(&[
        "config",
        "remote.origin.uploadpack",
        &wrapper_at.display().to_string(),
    ]);
    std::fs::write(partial.join("b.txt"), "fine\n").unwrap();
    in_partial(&["add", "b.txt"]);
    let who = ["-c", "user.name=T", "-c", "user.email=a@example.com"];
    in_partial(&[&who[..], &["commit", "-qm", "Add b"]].concat());
    let third = in_partial(&["rev-parse", "HEAD"]);
    let line = format!("refs/heads/main {third} refs/heads/main {first}\n");
    let ran = machine.run_in(&partial, PRE_PUSH, &["origin", GITHUB], &line, &[]);
    assert_eq!(
        lines(&machine, "fetched.txt"),
        Vec::<String>::new(),
        "{ran:?}"
    );
    assert_eq!(ran.status.code(), Some(1), "{ran:?}");
}

/// A git that records, for each call from the hook's inner run, the
/// `<GIT_TERMINAL_PROMPT>|<GIT_ASKPASS>|<GCM_INTERACTIVE>` it got, each
/// value as given or `unset`, in HERE/inner.txt, and the `GIT_SSH_COMMAND`
/// it got, or `unset`, in HERE/inner-ssh.txt, and then runs the stub git
/// at HERE/stub-git.
const RECORDING_GIT: &str = r#"#!/bin/sh
if [ -n "${BOARD_HOOK_WORK-}" ]; then
  printf '%s|%s|%s\n' "${GIT_TERMINAL_PROMPT-unset}" "${GIT_ASKPASS-unset}" "${GCM_INTERACTIVE-unset}" >> 'HERE/inner.txt'
  printf '%s\n' "${GIT_SSH_COMMAND-unset}" >> 'HERE/inner-ssh.txt'
fi
exec 'HERE/stub-git' "$@"
"#;

/// Puts [`RECORDING_GIT`] in front of the stub git in `machine`'s programs
/// folder.
#[expect(
    clippy::disallowed_methods,
    reason = "the test moves the stub git aside for one that records its environment"
)]
fn recording(machine: &Machine) {
    let bin = machine.bin.workdir();
    std::fs::rename(bin.join("git"), bin.join("stub-git")).unwrap();
    let here = bin.display().to_string();
    machine.bin.write(
        "git",
        Item::Executable(&RECORDING_GIT.replace("HERE", &here)),
    );
}

#[test]
fn the_inner_run_never_prompts_whatever_the_pushers_prompt_variables_say() {
    // A git older than 2.45 ignores GIT_NO_LAZY_FETCH, so in a partial
    // clone a read in the inner run can fetch, and ask for a password.
    let machine = Machine::new();
    let base = machine.base();
    let head = machine.commit("a.txt", "fine\n", "Fix the bug", "a@example.com");
    recording(&machine);
    let line = format!("refs/heads/main {head} refs/heads/main {base}\n");
    let with = [
        ("GIT_TERMINAL_PROMPT", "1"),
        ("GIT_ASKPASS", "/nowhere/askpass"),
    ];
    let ran = machine.run_with(PRE_PUSH, &["origin", GITHUB], &line, &with);
    assert_eq!(ran.status.code(), Some(0), "{ran:?}");
    let calls = lines(&machine, "inner.txt");
    assert!(!calls.is_empty(), "{ran:?}");
    assert!(calls.iter().all(|call| call == "0||never"), "{calls:?}");
}

#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "the test clears the record the recording git writes between pushes"
)]
fn the_inner_runs_ssh_runs_the_pushers_own_ssh_command_in_batch_mode() {
    // A git older than 2.45 can fetch from an ssh promisor remote in the
    // inner run, and ssh would ask for a passphrase or a host key.
    let machine = Machine::new();
    let base = machine.base();
    let head = machine.commit("a.txt", "fine\n", "Fix the bug", "a@example.com");
    recording(&machine);
    let record = machine.bin.workdir().join("inner-ssh.txt");
    let line = format!("refs/heads/main {head} refs/heads/main {base}\n");
    let check = |with: &[(&str, &str)], expected: &str| {
        let ran = machine.run_with(PRE_PUSH, &["origin", GITHUB], &line, with);
        assert_eq!(ran.status.code(), Some(0), "{expected}: {ran:?}");
        let calls = lines(&machine, "inner-ssh.txt");
        assert!(!calls.is_empty(), "{expected}: {ran:?}");
        assert!(
            calls.iter().all(|call| call == expected),
            "{expected}: {calls:?}"
        );
        std::fs::remove_file(&record).unwrap();
    };
    check(&[], "ssh -o BatchMode=yes");
    check(
        &[("GIT_SSH_COMMAND", "other-ssh -i key")],
        "other-ssh -i key -o BatchMode=yes",
    );
    check(
        &[("GIT_SSH", "/opt/my ssh/it's")],
        r"'/opt/my ssh/it'\''s' -o BatchMode=yes",
    );
    machine.git(&["config", "core.sshCommand", "fake-ssh -p 2222"]);
    check(&[], "fake-ssh -p 2222 -o BatchMode=yes");
}
