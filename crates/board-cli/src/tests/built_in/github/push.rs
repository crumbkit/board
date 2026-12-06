//! `github.push`: the commits a push sends go to origin's branch, which
//! becomes the branch's upstream. Board checks no boundary here.

use super::desk::{Desk, ORIGIN, executable, put_file, remove};
use super::*;

/// The refusal of a failed call: its exit code and code.
fn refused(ran: &Output, document: &Value) -> (u8, String) {
    (
        ran.code,
        document["code"].as_str().unwrap_or_default().to_owned(),
    )
}

fn code(desk: &Desk, flags: &[&str]) -> (u8, String) {
    let (ran, document) = desk.call("push", flags);
    refused(&ran, &document)
}

#[test]
fn a_push_sends_each_new_commit_and_makes_origins_branch_the_upstream() {
    let desk = Desk::new();
    let first = desk.commit("Add a gear");
    let second = desk.commit_to("Add a spring", "spring.txt", None);
    let result = desk.output("push", &[]);
    assert_eq!(
        (&result["branch"], &result["commits"]),
        (&json!("main"), &json!([first, second]))
    );
    assert_eq!(result.get("digest"), None, "{result}");
    assert_eq!(desk.remote_head("main"), Some(second.clone()));
    let sent = result["sent"].as_str().unwrap();
    assert!(
        sent.starts_with(&format!("{second}:refs/heads/main")),
        "{sent}"
    );
    let upstream = ["rev-parse", "--abbrev-ref", "main@{upstream}"];
    assert_eq!(desk.git(&desk.checkout(), &upstream), "origin/main");
}

#[test]
fn a_new_branch_sends_only_the_commits_its_remote_lacks() {
    let desk = Desk::new();
    desk.git(&desk.checkout(), &["switch", "-q", "-c", "feature"]);
    let only = desk.commit("Add a lever");
    let result = desk.output("push", &[]);
    assert_eq!(
        (&result["branch"], &result["commits"]),
        (&json!("feature"), &json!([only]))
    );
    assert_eq!(desk.remote_head("feature"), Some(only));
    let upstream = ["rev-parse", "--abbrev-ref", "feature@{upstream}"];
    assert_eq!(desk.git(&desk.checkout(), &upstream), "origin/feature");
}

#[test]
fn a_detached_head_is_refused_before_the_personal_board_is_read_and_the_same_commit_on_a_branch_is_pushed()
 {
    let desk = Desk::new();
    let sha = desk.commit("Add a gear");
    desk.git(&desk.checkout(), &["switch", "-q", "--detach", &sha]);
    desk.known(&json!({"boards": [desk.personal.path()]}));
    for flags in [&[][..], &["--title", "T", "--body", "B"]] {
        let capability = if flags.is_empty() {
            "push"
        } else {
            "pr-create"
        };
        let (ran, failure) = desk.call(capability, flags);
        assert_eq!(
            refused(&ran, &failure),
            (1, "github::checkout::detached".to_owned()),
            "{capability}"
        );
    }
    let personal = desk.personal.path();
    desk.known(&json!({"boards": [personal], "personal": personal}));
    desk.git(&desk.checkout(), &["switch", "-q", "main"]);
    assert_eq!(desk.output("push", &[])["commits"], json!([sha]));
}

#[test]
fn a_remote_that_is_not_github_is_refused_and_a_github_remote_is_checked() {
    let desk = Desk::new();
    let checkout = desk.checkout();
    desk.commit("Add a gear");
    let remote = desk.remote().display().to_string();
    desk.git(&checkout, &["remote", "set-url", "origin", &remote]);
    let (ran, failure) = desk.call("push", &[]);
    assert_eq!(
        refused(&ran, &failure),
        (1, "github::remote::not_github".to_owned())
    );
    assert!(failure["message"].as_str().unwrap().contains(&remote));
    let scp = "git@github.com:Octo/Widgets.git";
    desk.git(&checkout, &["remote", "set-url", "origin", scp]);
    desk.git(
        &checkout,
        &["config", &format!("url.{remote}.insteadOf"), scp],
    );
    assert_eq!(desk.output("push", &[])["branch"], "main");
}

#[test]
fn a_call_outside_a_git_repository_is_refused_and_one_inside_is_admitted() {
    let desk = Desk::new();
    let (ran, failure) = desk.call_at(Some(&desk.home()), true, "push", &[], &[]);
    assert_eq!(
        refused(&ran, &failure),
        (1, "github::checkout::not_found".to_owned())
    );
    let (ran, document) = desk.call_at(None, true, "push", &[], &[]);
    assert_eq!(ran.code, 0, "{document}");
    assert_eq!(document["data"]["output"]["branch"], "main");
}

#[test]
fn a_push_git_refuses_is_reported_and_after_a_rebase_it_goes() {
    let desk = Desk::new();
    let checkout = desk.checkout();
    desk.commit("Add a gear");
    desk.git(&checkout, &["push", "-q", "origin", "main"]);
    desk.git(&checkout, &["reset", "-q", "--hard", "HEAD~1"]);
    desk.commit_to("Add a spring", "spring.txt", None);
    let (ran, failure) = desk.call("push", &[]);
    assert_eq!(
        refused(&ran, &failure),
        (1, "github::push::failed".to_owned())
    );
    assert_eq!(failure["fields"]["branch"], "main");
    desk.git(&checkout, &["pull", "-q", "--rebase", "origin", "main"]);
    assert_eq!(
        desk.output("push", &[])["commits"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn git_hooks_never_see_gh_tokens_and_gh_sees_them() {
    let desk = Desk::new();
    let hook = desk.checkout().join(".git/hooks/pre-push");
    let seen = desk.home().join("hook-env.txt");
    put_file(&hook, &format!("#!/bin/sh\nenv > '{}'\n", seen.display()));
    executable(&hook);
    let keys = [
        ("GH_TOKEN", "gh-token-1"),
        ("GITHUB_TOKEN", "github-token-1"),
    ];
    desk.commit("Add a gear");
    let (ran, document) = desk.call_at(None, false, "push", &[], &keys);
    assert_eq!(ran.code, 0, "{document}");
    let url = "https://github.com/Octo/Widgets/issues/7#issuecomment-1";
    desk.gh_answers(&json!({"html_url": url}), 0, "");
    let flags = ["--number", "7", "--body", "Fine.", "--repo", "octo/widgets"];
    let (ran, document) = desk.call_at(None, false, "comment", &flags, &keys);
    assert_eq!(ran.code, 0, "{document}");
    let hooked = std::fs::read_to_string(&seen).unwrap();
    let gh = desk.gh_file("gh-env.txt");
    for (_, value) in &keys {
        assert!(!hooked.contains(value), "the hook saw {value}");
        assert!(gh.contains(value), "gh did not see {value}");
    }
    assert!(hooked.contains("HOME="), "the hook saw no environment");
}

#[test]
fn a_push_url_unlike_the_fetch_url_is_refused_and_the_same_checkout_without_it_is_pushed() {
    let desk = Desk::new();
    let checkout = desk.checkout();
    desk.commit("Add a gear");
    let secret = "https://user:secret@github.com/me/widgets.git";
    desk.git(
        &checkout,
        &["remote", "set-url", "--push", "origin", secret],
    );
    let (ran, failure) = desk.call("push", &[]);
    assert_eq!(
        refused(&ran, &failure),
        (1, "github::remote::split".to_owned())
    );
    assert!(!failure.to_string().contains("secret"));
    desk.git(&checkout, &["config", "--unset", "remote.origin.pushurl"]);
    assert_eq!(
        desk.output("push", &[])["commits"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn tags_git_would_follow_are_not_pushed_and_the_branch_is() {
    let desk = Desk::new();
    let checkout = desk.checkout();
    desk.git(&checkout, &["config", "push.followTags", "true"]);
    let sha = desk.commit("Add a gear");
    desk.git(&checkout, &["tag", "-a", "v1", "-m", "Release acme-123"]);
    desk.output("push", &[]);
    assert_eq!(desk.remote_head("main"), Some(sha));
    assert_eq!(desk.git(&desk.remote(), &["tag"]), "");
}

#[test]
fn an_origin_url_holding_a_password_is_never_quoted_and_a_plain_one_is() {
    let desk = Desk::new();
    let secret = "https://user:secret@gitlab.example/octo/widgets.git";
    desk.git(&desk.checkout(), &["remote", "set-url", "origin", secret]);
    let (ran, failure) = desk.call("push", &[]);
    assert_eq!(
        refused(&ran, &failure),
        (1, "github::remote::not_github".to_owned())
    );
    assert!(!failure.to_string().contains("secret"));
    let message = failure["message"].as_str().unwrap();
    assert!(
        message.contains("https://gitlab.example/octo/widgets.git"),
        "{message}"
    );
}

#[test]
fn a_remote_git_cannot_reach_is_refused_and_a_reachable_one_is_pushed() {
    let desk = Desk::new();
    let checkout = desk.checkout();
    desk.commit("Add a gear");
    let missing = format!(
        "url.{}.insteadOf",
        desk.home().join("missing.git").display()
    );
    let reachable = format!("url.{}.insteadOf", desk.remote().display());
    desk.git(&checkout, &["config", "--replace-all", &missing, ORIGIN]);
    desk.git(&checkout, &["config", "--unset", &reachable]);
    assert_eq!(code(&desk, &[]), (1, "github::git::failed".to_owned()));
    desk.git(&checkout, &["config", "--unset", &missing]);
    desk.git(&checkout, &["config", &reachable, ORIGIN]);
    assert_eq!(
        desk.output("push", &[])["commits"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn a_single_branch_clone_pushes_a_new_branch_and_sets_its_upstream() {
    let desk = Desk::new();
    let clone = desk.home().join("clone");
    let remote = desk.remote().display().to_string();
    let arguments = [
        "clone",
        "-q",
        "--single-branch",
        "-b",
        "main",
        &remote,
        clone.to_str().unwrap(),
    ];
    desk.git(&desk.home(), &arguments);
    desk.git(&clone, &["remote", "set-url", "origin", ORIGIN]);
    desk.git(
        &clone,
        &["config", &format!("url.{remote}.insteadOf"), ORIGIN],
    );
    desk.git(&clone, &["switch", "-q", "-c", "feature"]);
    desk.git(
        &clone,
        &["commit", "-q", "--allow-empty", "-m", "Add a lever"],
    );
    desk.gh_answers(&json!("https://github.com/Octo/Widgets/pull/12\n"), 0, "");
    let flags = ["--title", "Add a lever", "--body", "Levers."];
    let (ran, document) = desk.call_at(Some(&clone), true, "pr-create", &flags, &[]);
    assert_eq!(ran.code, 0, "{document}");
    assert_eq!(document["data"]["output"]["number"], 12);
    let head = desk.git(&clone, &["rev-parse", "HEAD"]);
    assert_eq!(desk.remote_head("feature"), Some(head));
    assert_eq!(
        desk.git(&clone, &["config", "branch.feature.merge"]),
        "refs/heads/feature"
    );
}

#[test]
fn a_push_failing_on_authentication_while_a_gh_token_is_set_is_refused_with_a_sign_in_hint_and_without_the_failure_it_goes()
 {
    let desk = Desk::new();
    let hook = desk.checkout().join(".git/hooks/pre-push");
    // git's own words when HTTPS sign-in fails.
    let failing = "#!/bin/sh\necho \"fatal: Authentication failed for 'https://github.com/Octo/Widgets.git/'\" >&2\nexit 1\n";
    put_file(&hook, failing);
    executable(&hook);
    desk.commit("Add a gear");
    let hint = |token: &[(&str, &str)]| {
        let (ran, failure) = desk.call_at(None, false, "push", &[], token);
        assert_eq!(
            refused(&ran, &failure),
            (1, "github::push::failed".to_owned())
        );
        failure["recovery"]["text"].as_str().map(str::to_owned)
    };
    let signed = hint(&[("GH_TOKEN", "gh-token-1")]).unwrap();
    assert!(signed.contains("gh auth login"), "{signed}");
    assert!(signed.contains("SSH"), "{signed}");
    assert_eq!(
        hint(&[]).filter(|text| text.contains("gh auth login")),
        None
    );
    remove(&hook);
    let pushed = desk.call_at(None, false, "push", &[], &[("GH_TOKEN", "gh-token-1")]);
    assert_eq!(pushed.0.code, 0, "{}", pushed.1);
}

#[test]
fn a_remote_listing_that_fails_to_sign_in_while_a_gh_token_is_set_carries_the_sign_in_hint_and_a_reachable_remote_is_pushed()
 {
    let desk = Desk::new();
    let checkout = desk.checkout();
    // A remote helper on PATH that fails as git does when HTTPS sign-in
    // fails, which `ls-remote` meets before anything is checked.
    let helper = desk.bin().join("git-remote-unsigned");
    put_file(
        &helper,
        "#!/bin/sh\necho \"fatal: Authentication failed for 'https://github.com/Octo/Widgets.git/'\" >&2\nexit 128\n",
    );
    executable(&helper);
    let remote = desk.remote().display().to_string();
    let reachable = format!("url.{remote}.insteadOf");
    desk.git(&checkout, &["config", "--unset", &reachable]);
    desk.git(&checkout, &["config", "url.unsigned::x.insteadOf", ORIGIN]);
    desk.commit("Add a gear");
    let hint = |token: &[(&str, &str)]| {
        let (ran, failure) = desk.call_at(None, false, "push", &[], token);
        assert_eq!(
            refused(&ran, &failure),
            (1, "github::git::failed".to_owned())
        );
        failure["recovery"]["text"].as_str().map(str::to_owned)
    };
    let signed = hint(&[("GH_TOKEN", "gh-token-1")]).unwrap();
    assert!(signed.contains("gh auth login"), "{signed}");
    assert_eq!(
        hint(&[]).filter(|text| text.contains("gh auth login")),
        None
    );
    desk.git(
        &checkout,
        &["config", "--unset", "url.unsigned::x.insteadOf"],
    );
    desk.git(&checkout, &["config", &reachable, ORIGIN]);
    let pushed = desk.call_at(None, false, "push", &[], &[("GH_TOKEN", "gh-token-1")]);
    assert_eq!(pushed.0.code, 0, "{}", pushed.1);
}
