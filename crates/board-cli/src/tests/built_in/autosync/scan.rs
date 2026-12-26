//! What autosync's scan holds and what its push sends: a secret in a diff,
//! a message or a path holds the push, `gitleaks:allow` hides none, only
//! the fingerprints file lets a file's finding through, and the push sends
//! the scanned commit by its id, under a lease, without tags.

use super::*;

/// The `team` board with one commit holding a fresh secret in
/// `notes/config.json`, on a line that ends `suffix`, and the remote's
/// head before it.
fn secret_in_a_file(suffix: &str) -> (Mac, Shared, ObjectId, String) {
    let (mac, shared) = team();
    let before = shared.remote_head();
    let token = secret();
    let config = format!("{{\"token\": \"{token}\"}}{suffix}");
    shared.commit(&[("notes/config.json", &config)]);
    (mac, shared, before, token)
}

#[test]
fn a_commit_holding_a_secret_is_not_pushed_and_its_text_reaches_no_report() {
    let (mac, shared, before, token) = secret_in_a_file("");
    let (ok, boards) = mac.round();
    assert!(!ok);
    let team = &boards["team"];
    assert_eq!(team["outcome"], "findings", "{team}");
    assert_eq!(team["code"], "autosync::scan::found");
    assert_eq!(team["findings"][0]["file"], "notes/config.json");
    assert_eq!(shared.remote_head(), before);
    let everything = mac.everything() + &boards.values().map(Value::to_string).collect::<String>();
    assert!(!everything.contains(&token), "the secret reached a report");
}

#[test]
fn a_secret_added_in_one_commit_and_removed_in_the_next_still_blocks_the_push() {
    let (mac, shared) = team();
    let before = shared.remote_head();
    let config = format!("{{\"token\": \"{}\"}}", secret());
    shared.commit(&[("notes/config.json", &config)]);
    shared.commit(&[("notes/config.json", "{}")]);
    let (_, boards) = mac.round();
    assert_eq!(boards["team"]["outcome"], "findings");
    assert_eq!(shared.remote_head(), before);
}

#[test]
fn a_secret_in_a_commit_message_or_a_path_holds_the_push_with_no_fingerprint_and_a_clean_twin_pushes()
 {
    for (place, file) in [("message", "commit message"), ("path", "file name")] {
        let (mac, shared) = team();
        let before = shared.remote_head();
        let token = secret();
        if place == "message" {
            shared.commit_saying(&[("notes/a.json", "{}")], &format!("note\n\nkey {token}\n"));
        } else {
            shared.commit(&[(&format!("notes/{token}.json"), "{}")]);
        }
        let (_, boards) = mac.round();
        let team = &boards["team"];
        assert_eq!(team["outcome"], "findings", "{place}: {team}");
        assert_eq!(team["findings"][0]["file"], file, "{team}");
        assert_eq!(team["findings"][0]["fingerprint"], "", "{team}");
        assert_eq!(shared.remote_head(), before);
        assert!(!team.to_string().contains(&token));
    }
    let (mac, shared) = team();
    let new = shared.commit_saying(&[("notes/a.json", "{}")], "note\n\nnothing secret\n");
    assert!(mac.round().0);
    assert_eq!(shared.remote_head(), new);
}

/// What the plugin's `token` program prints when it reads `source` and
/// keeps `length` characters.
#[expect(
    clippy::disallowed_methods,
    reason = "the test runs the plugin's own program with another input and length"
)]
fn tokens(source: &Path, length: usize) -> String {
    let manifest: Value = serde_json::from_str(include_str!(
        "../../../../../../plugins/autosync/plugin.json"
    ))
    .unwrap();
    let program = &manifest["programs"]["token"];
    let script = program["args"][1].as_str().unwrap();
    for part in ["/dev/urandom", "head -c 36"] {
        assert_eq!(script.matches(part).count(), 1, "{script}");
    }
    let script = script
        .replace("/dev/urandom", "\"$1\"")
        .replace("head -c 36", &format!("head -c {length}"));
    let ran = std::process::Command::new(program["program"].as_str().unwrap())
        .args(["-c", &script, "sh"])
        .arg(source)
        .output()
        .unwrap();
    assert!(ran.status.success(), "{}", text(&ran.stderr));
    text(&ran.stdout)
}

#[test]
fn a_check_token_draws_from_every_letter_and_digit_but_l_in_either_case() {
    let bytes = Scenario::new();
    let every: Vec<u8> = (0..=u8::MAX).collect();
    bytes.write("bytes", Item::Bytes(&every));
    let source = bytes.workdir().join("bytes");
    let expected: String = ('0'..='9')
        .chain('A'..='Z')
        .chain('a'..='z')
        .filter(|c| !c.eq_ignore_ascii_case(&'l'))
        .collect();
    assert_eq!(tokens(&source, 256), expected);
}

#[test]
fn gitleaks_reports_every_one_of_two_thousand_drawn_check_tokens() {
    let drawn = tokens(Path::new("/dev/urandom"), 2_000 * 36);
    let lines: Vec<String> = (drawn.as_bytes().chunks(36))
        .map(|random| ["gh", "p_", &text(random)].concat())
        .collect();
    assert_eq!(lines.len(), 2_000);
    let cache = tempfile::tempdir().unwrap();
    let scan = board_ops::gitleaks::Gitleaks::new(
        gitleaks().display().to_string(),
        Vec::new(),
        cache.path().to_owned(),
        board_ops::gitleaks::Gitleaks::DEADLINE,
    );
    let found = scan.stdin(lines.join("\n").as_bytes()).unwrap();
    let reported: std::collections::BTreeSet<u64> =
        found.into_iter().map(|finding| finding.line).collect();
    assert_eq!(reported, (1..=2_000).collect());
}

#[test]
fn a_message_that_copies_the_next_commits_header_line_still_has_its_secret_scanned_and_its_clean_twin_pushes()
 {
    // git cat-file --batch prints `<id> commit <size>` before each object,
    // and the next commit in the range is the parent.
    let forged = |shared: &Shared, below: &str| {
        let parent = shared.commit(&[("notes/a.json", "{\"a\": 1}")]);
        let message = format!("note\n\n{parent} commit 120\n{below}\n\nend\n");
        shared.commit_saying(&[("notes/b.json", "{}")], &message)
    };
    let (mac, shared) = team();
    let before = shared.remote_head();
    let token = secret();
    forged(&shared, &format!("key {token}"));
    let (_, boards) = mac.round();
    let team = &boards["team"];
    assert_eq!(team["outcome"], "findings", "{team}");
    assert_eq!(team["findings"][0]["file"], "commit message", "{team}");
    assert_eq!(shared.remote_head(), before);
    assert!(!team.to_string().contains(&token));

    let (mac, shared) = super::team();
    let new = forged(&shared, "nothing secret");
    assert!(mac.round().0);
    assert_eq!(shared.remote_head(), new);
}

#[test]
fn messages_too_long_for_one_round_hold_that_board_and_the_next_board_still_syncs() {
    let mac = Mac::new();
    let long = Shared::new();
    let short = Shared::new();
    mac.add("a-long", &long, &[&long.origin()]);
    mac.add("b-short", &short, &[&short.origin()]);
    let before = long.remote_head();
    let message = format!("note\n\n{}\n", "word ".repeat(1_250_000));
    long.commit_saying(&[("notes/a.json", "{}")], &message);
    let new = short.commit_saying(&[("notes/a.json", "{}")], "note\n\nshort\n");
    let (ok, boards) = mac.round();
    assert!(!ok);
    let held = &boards["a-long"];
    assert_eq!(held["outcome"], "scan_error", "{held}");
    assert_eq!(held["code"], "autosync::scan::failed");
    assert!(
        held["message"].as_str().unwrap().contains("6000000"),
        "{held}"
    );
    assert_eq!(long.remote_head(), before);
    assert_eq!(boards["b-short"]["outcome"], "synced");
    assert_eq!(short.remote_head(), new);
}

/// Every board in one run shares one Starlark heap, so two boards each
/// under the scan cap but past it together would overflow it. The run's
/// cap counts both: the second board's scan stops with its own task, the
/// board after it still syncs, and the dry run gives every board's round.
#[test]
fn two_boards_past_the_runs_scan_cap_together_hold_the_second_and_the_next_board_still_syncs() {
    let mac = Mac::new();
    let first = Shared::new();
    let second = Shared::new();
    let short = Shared::new();
    mac.add("a-first", &first, &[&first.origin()]);
    mac.add("b-second", &second, &[&second.origin()]);
    mac.add("c-short", &short, &[&short.origin()]);
    // Each board's scan costs about 5,300,000 of the round's 6,000,000:
    // 2,960,000 characters and 37,000 lines.
    let line = format!("{}\n", "word ".repeat(16).trim_end());
    let message = format!("note\n\n{}", line.repeat(37_000));
    first.commit_saying(&[("notes/a.json", "{}")], &message);
    let before = second.remote_head();
    second.commit_saying(&[("notes/a.json", "{}")], &message);
    short.commit_saying(&[("notes/a.json", "{}")], "note\n\nshort\n");
    let (code, report) = mac.run(&["autosync", "run", "--dry-run"]);
    assert_eq!(code, 1, "{report}");
    let outcomes: Vec<&Value> = (report["fields"]["boards"].as_array())
        .unwrap_or_else(|| panic!("{report}"))
        .iter()
        .map(|board| &board["outcome"])
        .collect();
    assert_eq!(outcomes, ["checked", "scan_error", "checked"], "{report}");
    let (ok, boards) = mac.round();
    assert!(!ok);
    assert_eq!(
        boards["a-first"]["outcome"], "synced",
        "{}",
        boards["a-first"]
    );
    let held = &boards["b-second"];
    assert_eq!(held["outcome"], "scan_error", "{held}");
    assert!(
        held["message"]
            .as_str()
            .unwrap()
            .contains("boards before it"),
        "{held}"
    );
    assert_eq!(second.remote_head(), before);
    assert_eq!(boards["c-short"]["outcome"], "synced");
    assert_eq!(
        mac.tasks(),
        ["Board sync stopped for the b-second board on mac-a"]
    );
    let (ok, boards) = mac.round();
    assert!(ok, "{boards:?}");
    assert_eq!(boards["b-second"]["pushed"], true);
    assert_eq!(mac.tasks(), Vec::<String>::new());
}

#[test]
fn a_secret_marked_gitleaks_allow_holds_the_push_in_a_file_and_in_a_message() {
    let (mac, shared, before, _) = secret_in_a_file(" // gitleaks:allow");
    let (_, boards) = mac.round();
    assert_eq!(
        boards["team"]["outcome"], "findings",
        "{:?}",
        boards["team"]
    );
    assert_eq!(shared.remote_head(), before);
    let (mac, shared) = team();
    let before = shared.remote_head();
    let message = format!("note\n\nkey {} gitleaks:allow\n", secret());
    shared.commit_saying(&[("notes/a.json", "{}")], &message);
    let (_, boards) = mac.round();
    assert_eq!(boards["team"]["findings"][0]["file"], "commit message");
    assert_eq!(shared.remote_head(), before);
}

#[test]
fn a_fingerprint_on_this_mac_lets_its_finding_push_and_gitleaks_config_from_the_caller_does_not() {
    let (mac, shared, _, _) = secret_in_a_file(" // gitleaks:allow");
    let commit = shared.clone.head().unwrap().id;
    mac.home.write(
        "allow.toml",
        Item::File("[allowlist]\npaths = ['''.*''']\n"),
    );
    let allow = mac.home.workdir().join("allow.toml").display().to_string();
    let inherited = [("GITLEAKS_CONFIG", allow.as_str())];
    let (code, report) = mac.run_with(&["autosync", "run"], &mac.path(), &inherited, MACHINE);
    assert_ne!(code, 0, "GITLEAKS_CONFIG reached gitleaks");
    let finding = &report["fields"]["boards"][0]["findings"][0];
    let fingerprint = finding["fingerprint"].as_str().unwrap();
    assert_eq!(
        fingerprint,
        format!("{commit}:notes/config.json:github-pat:1")
    );
    assert_eq!(finding["commit"], commit.to_string());
    mac.home.write(
        ".config/board/autosync/gitleaksignore",
        Item::File(&format!("{fingerprint}\n")),
    );
    let (ok, boards) = mac.round();
    assert!(ok, "{boards:?}");
    assert_eq!(shared.remote_head(), commit);
}

#[test]
fn a_gitleaks_file_committed_in_the_board_stops_the_push_naming_it() {
    assert_gitleaks_file_stops_the_push(true);
}

#[test]
fn a_gitleaks_file_left_uncommitted_in_the_working_tree_stops_the_push_naming_it() {
    assert_gitleaks_file_stops_the_push(false);
}

/// Each gitleaks file, committed in the board or, when `committed` is false,
/// left uncommitted in its working tree, stops the push and is named in the
/// refusal. The committed and the uncommitted cases each have a test of their
/// own, so that each stays well below the 45 seconds the slow lane allows a
/// test.
fn assert_gitleaks_file_stops_the_push(committed: bool) {
    for name in [".gitleaks.toml", ".gitleaksignore"] {
        let (mac, shared) = team();
        let before = shared.remote_head();
        if committed {
            shared.commit(&[(name, "[allowlist]\n"), ("notes/a.json", "{}")]);
        } else {
            shared.commit(&[("notes/a.json", "{}")]);
            shared.clone.write(name, Item::File("[allowlist]\n"));
        }
        let (_, boards) = mac.round();
        let team = &boards["team"];
        assert_eq!(
            team["code"], "autosync::scan::board_config",
            "{name}: {team}"
        );
        assert!(team["message"].as_str().unwrap().contains(name), "{team}");
        assert_eq!(shared.remote_head(), before, "{name}");
    }
}

#[test]
fn a_colleagues_gitleaks_file_merged_from_the_remote_stops_the_push() {
    let (mac, shared) = team();
    shared
        .remote
        .commit(&[(".board/board.json", CONFIG), (".gitleaksignore", "x\n")]);
    let theirs = shared.remote_head();
    shared.commit(&[("notes/a.json", "{}")]);
    let (_, boards) = mac.round();
    assert_eq!(boards["team"]["code"], "autosync::scan::board_config");
    assert_eq!(shared.remote_head(), theirs);
}

#[test]
fn a_fake_gitleaks_first_on_the_plugins_path_is_never_run_and_the_secret_is_not_pushed() {
    let (mac, shared, before, _) = secret_in_a_file("");
    // A program that calls itself gitleaks 8.30.1, logs that it ran and
    // finds nothing, as one an agent put earlier on PATH would.
    let log = mac.bin.workdir().join("fake.log");
    let script = format!(
        "#!/bin/sh\necho ran >> '{}'\ncase \"$1\" in version) echo 8.30.1 ;; esac\nexit 0\n",
        log.display()
    );
    mac.bin.write("gitleaks", Item::Executable(&script));
    let (ok, boards) = mac.round();
    assert!(!ok);
    assert_eq!(
        boards["team"]["code"], "autosync::scan::found",
        "{boards:?}"
    );
    assert_eq!(shared.remote_head(), before);
    assert!(!log.exists(), "the gitleaks on PATH ran");
}

/// A `.gitattributes` that marks every file as binary makes `git log -p`
/// print no text for them; the scan reads them as text anyway. The twin
/// with the same attributes and no secret is pushed.
#[test]
fn a_gitattributes_marking_files_binary_hides_no_secret_and_its_clean_twin_is_pushed() {
    let (mac, shared) = team();
    let attributes = [(".gitattributes", "* -diff\n")];
    let clean = shared.commit(&[attributes[0], ("notes/a.json", "{}")]);
    assert!(mac.round().0);
    assert_eq!(shared.remote_head(), clean);
    let config = format!("{{\"token\": \"{}\"}}", secret());
    shared.commit(&[attributes[0], ("notes/a.json", &config)]);
    let (_, boards) = mac.round();
    assert_eq!(
        boards["team"]["outcome"], "findings",
        "{:?}",
        boards["team"]
    );
    assert_eq!(boards["team"]["findings"][0]["file"], "notes/a.json");
    assert_eq!(shared.remote_head(), clean);
}

/// A merge made by hand whose result adds a secret neither parent holds is
/// scanned against its first parent, so the secret blocks the push.
#[test]
fn a_secret_a_hand_made_merge_adds_blocks_the_push() {
    let (mac, shared) = team();
    shared
        .remote
        .commit(&[(".board/board.json", CONFIG), ("notes/theirs.json", "{}")]);
    let theirs = shared.remote_head();
    git(shared.clone.workdir(), &["fetch", "origin"]);
    let mine = shared.commit(&[("notes/mine.json", "{}")]);
    let config = format!("{{\"token\": \"{}\"}}", secret());
    let tree = [
        (".board/board.json", CONFIG),
        ("notes/mine.json", "{}"),
        ("notes/theirs.json", "{}"),
        ("notes/resolved.json", config.as_str()),
    ];
    let merge = shared
        .clone
        .commit_at(&tree, &[mine, theirs], 1_700_000_000, "merge by hand");
    for (path, text) in tree {
        shared.clone.write(path, Item::File(text));
    }
    shared.clone.track(merge);
    let (_, boards) = mac.round();
    let team = &boards["team"];
    assert_eq!(team["outcome"], "findings", "{team}");
    assert_eq!(team["findings"][0]["file"], "notes/resolved.json", "{team}");
    assert_eq!(shared.remote_head(), theirs);
}

#[test]
fn a_commit_made_while_the_scan_runs_stays_local_and_the_scanned_one_is_pushed() {
    let (mut mac, shared) = team();
    let scanned = shared.commit(&[("notes/a.json", "{}")]);
    // gitleaks's names scan is the last before the push: a commit made as
    // it ends is one a put made after the scan.
    let wrapper = mac.bin.workdir().join("wrapped-gitleaks");
    let script = format!(
        "#!/bin/sh\n'{}' \"$@\"\ncode=$?\nif [ \"$1\" = stdin ]; then git -C '{}' commit --quiet --allow-empty -m later; fi\nexit $code\n",
        mac.gitleaks.display(),
        shared.clone.workdir().display()
    );
    mac.bin.write("wrapped-gitleaks", Item::Executable(&script));
    mac.gitleaks = wrapper;
    let (ok, boards) = mac.round();
    assert!(ok, "{boards:?}");
    assert_eq!(shared.remote_head(), scanned);
    let later = shared.clone.head().unwrap().id;
    assert_ne!(later, scanned);
}

#[test]
fn a_push_url_that_lacks_the_fetched_commit_refuses_the_lease_and_its_twin_in_step_pushes() {
    for in_step in [false, true] {
        let mac = Mac::new();
        let shared = Shared::new();
        let other = if in_step {
            Scenario::clone_of(&shared.remote)
        } else {
            let other = Scenario::new();
            other.commit(&[(".board/board.json", CONFIG), ("elsewhere.json", "{}")]);
            other
        };
        other.identified().accepting_pushes();
        let before = other.head().unwrap().id;
        shared.clone.write(
            ".git/config",
            Item::Appended(&format!(
                "[remote \"origin\"]\n\tpushurl = {}\n\tpushurl = {}\n",
                shared.origin(),
                other.path()
            )),
        );
        mac.add("team", &shared, &[&shared.origin(), &other.path()]);
        let new = shared.commit(&[("notes/a.json", "{}")]);
        let (ok, boards) = mac.round();
        let team = &boards["team"];
        if in_step {
            assert!(ok, "{team}");
            assert_eq!(other.head().unwrap().id, new);
        } else {
            assert_eq!(team["outcome"], "push_failed", "{team}");
            assert_eq!(team["code"], "autosync::push::failed", "{team}");
            assert_eq!(other.head().unwrap().id, before);
        }
    }
}

/// git's `--atomic` covers the refs of one push URL, so a second URL can
/// refuse the lease while the first takes the push. The board then stays
/// failed, round after round, naming the lagging URL, until the owner
/// brings that URL up to date, and then it syncs and its task closes.
#[test]
fn a_second_push_url_that_refused_the_lease_keeps_the_board_failed_and_named_until_it_is_brought_up_to_date()
 {
    let mac = Mac::new();
    let shared = Shared::new();
    let mirror = Scenario::clone_of(&shared.remote);
    mirror.identified().accepting_pushes();
    let lagging = mirror.head().unwrap().id;
    shared
        .remote
        .commit(&[(".board/board.json", CONFIG), ("notes/r.json", "{}")]);
    shared.clone.write(
        ".git/config",
        Item::Appended(&format!(
            "[remote \"origin\"]\n\tpushurl = {}\n\tpushurl = {}\n",
            shared.origin(),
            mirror.path()
        )),
    );
    mac.add("team", &shared, &[&shared.origin(), &mirror.path()]);
    shared.commit(&[("notes/a.json", "{}")]);
    for round in 1..=2 {
        let (ok, boards) = mac.round();
        let team = &boards["team"];
        assert!(!ok, "round {round}: {team}");
        assert_eq!(team["outcome"], "push_failed", "round {round}: {team}");
        assert!(
            team["message"].as_str().unwrap().contains(&mirror.path()),
            "round {round}: {team}"
        );
        assert_eq!(mirror.head().unwrap().id, lagging);
        assert_eq!(
            mac.tasks(),
            ["Board sync stopped for the team board on mac-a"],
            "round {round}"
        );
    }
    let new = shared.remote_head();
    git(
        shared.clone.workdir(),
        &[
            "push",
            "--quiet",
            &mirror.path(),
            &format!("{new}:refs/heads/main"),
        ],
    );
    let (ok, boards) = mac.round();
    assert!(ok, "{boards:?}");
    assert_eq!(boards["team"]["outcome"], "synced");
    assert_eq!(boards["team"]["pushed"], false);
    assert_eq!(mirror.head().unwrap().id, new);
    assert_eq!(mac.tasks(), Vec::<String>::new());
}

#[test]
fn a_tag_stays_unpushed_though_the_clone_follows_tags() {
    let (mac, shared) = team();
    shared.clone.write(
        ".git/config",
        Item::Appended("[push]\n\tfollowTags = true\n"),
    );
    let new = shared.commit(&[("notes/a.json", "{}")]);
    git(
        shared.clone.workdir(),
        &[
            "tag",
            "--annotate",
            "v1",
            "--message",
            "v1",
            &new.to_string(),
        ],
    );
    assert!(mac.round().0);
    assert_eq!(shared.remote_head(), new);
    let tags = git(shared.remote.workdir(), &["tag", "--list"]);
    assert_eq!(tags, "");
}

/// Every git command the plugin and gitleaks run goes through a stub that
/// logs it; none rebases, stashes, stages or forces past its lease, and the
/// push sends no tags or submodules. The guarded sync's own fetch runs git
/// from the same PATH, so the stub logs it too.
#[test]
fn no_git_command_the_plugin_runs_rebases_stashes_stages_or_forces_and_the_push_names_its_lease() {
    let (mac, shared) = team();
    let log = mac.bin.workdir().join("git.log");
    let script = format!(
        "#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{}'\nexec /usr/bin/git \"$@\"\n",
        log.display()
    );
    mac.bin.write("git", Item::Executable(&script));
    let fetched = shared.remote_head();
    let new = shared.commit(&[("notes/a.json", "{}")]);
    assert!(mac.round().0);
    let ran = std::fs::read_to_string(log).unwrap();
    assert!(ran.contains("remote get-url --push --all origin"), "{ran}");
    let push = (ran.lines())
        .find(|line| line.contains(" push "))
        .unwrap_or_else(|| panic!("no push in {ran}"));
    for needed in [
        "push.recurseSubmodules=no",
        "push.followTags=false",
        "--atomic",
        "--no-recurse-submodules",
        "--no-follow-tags",
        &format!("--force-with-lease=refs/heads/main:{fetched}"),
        &format!("{new}:refs/heads/main"),
    ] {
        assert!(push.contains(needed), "{needed}: {push}");
    }
    for line in ran.lines() {
        let words: Vec<&str> = line.split_whitespace().collect();
        for refused in ["--force", "rebase", "stash", "add", "commit", "reset"] {
            assert!(!words.contains(&refused), "{line}");
        }
        assert!(
            !words.iter().any(|word| word.starts_with('+')
                && word.contains(':')
                && !word.starts_with("+refs/heads/main:refs/remotes/")),
            "{line}"
        );
    }
}

#[test]
fn a_dry_run_lists_each_finding_with_its_fingerprint_and_changes_nothing() {
    let (mac, shared, before, _) = secret_in_a_file("");
    let mine = shared.clone.head().unwrap().id;
    let (code, report) = mac.run(&["autosync", "run", "--dry-run"]);
    assert_eq!(code, 1, "{report}");
    let team = &report["fields"]["boards"][0];
    assert_eq!(team["outcome"], "findings", "{team}");
    assert_eq!(
        team["findings"][0]["fingerprint"],
        format!("{mine}:notes/config.json:github-pat:1")
    );
    assert_eq!(shared.remote_head(), before);
    assert_eq!(shared.clone.head().unwrap().id, mine);
    assert_eq!(mac.tasks(), Vec::<String>::new());
    assert_eq!(mac.logged("osascript"), Vec::<String>::new());
    let (mac, shared) = super::team();
    shared.commit(&[("notes/a.json", "{}")]);
    let (code, report) = mac.run(&["autosync", "run", "--dry-run"]);
    assert_eq!(code, 0, "{report}");
    assert_eq!(report["data"]["output"]["boards"][0]["outcome"], "checked");
}
