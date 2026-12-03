//! The manifest parses, the committed schema is what its struct generates
//! and admits a record while refusing its malformed twins, and the pure
//! parts of each capability: matching, refinement, the block's budgets and
//! cut, ranking, rendering and the migration of one file. The tests
//! through the binary, in `board-cli`, cover the capabilities.

use std::path::Path;

use board_model::canonical_json;
use serde_json::json;

use super::*;
use crate::find::{rank, tokens};
use crate::load::{Applied, Found, Gaps, Unread, block, cut, resolve};
use crate::migrate::migrated;
use crate::records::{Values, When};
use crate::session::{Facets, board_name};

/// Three board ids, as `when.board` names boards.
const HOME: &str = "01h8xgjwbwbkphmq0aqfj1kzy6";
const STUDIO: &str = "02h8xgjwbwbkphmq0aqfj1kzy6";
const GARDEN: &str = "03h8xgjwbwbkphmq0aqfj1kzy6";
use crate::store::Held;
use crate::write::{holds_secret, render};

#[test]
fn the_manifest_parses_names_the_type_and_capabilities() {
    let manifest = Preferences.manifest();
    assert_eq!(manifest.name.as_str(), "preferences");
    let types: Vec<&str> = manifest.types.iter().map(RecordType::as_str).collect();
    assert_eq!(types, ["preferences/preference/v1"]);
    let names: Vec<&str> = (manifest.capabilities.iter())
        .map(|capability| capability.name.as_str())
        .collect();
    assert_eq!(names, ["load", "find", "write", "migrate"]);
    assert_eq!(manifest.description, DESCRIPTION);
}

/// The committed schema file is the schema the struct generates.
/// `SNAPSHOTS=overwrite` rewrites it.
#[expect(
    clippy::disallowed_methods,
    reason = "the schema files are goldens, selected and written as crumbkit-test's are"
)]
#[test]
fn the_committed_schema_is_what_its_struct_generates() {
    let types = Path::new(env!("CARGO_MANIFEST_DIR")).join("types");
    let overwrite = std::env::var("SNAPSHOTS").as_deref() == Ok("overwrite");
    for (record_type, schema) in Preferences.schemas() {
        let file = types.join(format!("{}.schema.json", record_type.as_str()));
        let generated = canonical_json(&schema);
        if overwrite {
            std::fs::write(&file, generated.as_bytes()).unwrap();
        }
        let committed = std::fs::read(&file).unwrap();
        assert!(
            committed == generated.as_bytes(),
            "{} differs from what its struct generates; run this test with SNAPSHOTS=overwrite:\n{}",
            file.display(),
            String::from_utf8_lossy(generated.as_bytes())
        );
    }
}

fn record() -> Value {
    json!({
        "$type": "preferences/preference/v1",
        "name": "no-drafts",
        "description": "Never hand the owner a draft pull request.",
        "date": "2026-11-29",
    })
}

#[test]
fn the_schema_admits_a_preference_and_refuses_each_malformed_twin() {
    let compiled = board_validate::Schema::compile(Preferences.schemas().remove(0).1).unwrap();
    compiled.validate(&record()).unwrap();
    let mut full = record();
    full["when"] = json!({"board": [HOME, STUDIO], "repo": "crumbkit/board", "org": ["crumbkit"], "path": ["/repos/board"]});
    full["refines"] = json!("/preferences/all-prs.md");
    full["priority"] = json!("high");
    full["roles"] = json!(["lead", "orchestrator"]);
    compiled.validate(&full).unwrap();
    for (key, value) in [
        ("name", json!("No Drafts")),
        ("description", json!("")),
        ("description", json!("x".repeat(501))),
        ("date", json!("29 November")),
        ("when", json!({"board": ["personal"]})),
        ("when", json!({"board": [HOME.to_uppercase()]})),
        ("when", json!({"board": ["81h8xgjwbwbkphmq0aqfj1kzy6"]})),
        ("when", json!({"board": []})),
        ("when", json!({"repo": "board"})),
        ("when", json!({"path": "repos/board"})),
        ("when", json!({"language": "rust"})),
        ("priority", json!("low")),
        ("roles", json!(["lead", "lead"])),
        ("refines", json!("preferences/x.md")),
        ("scope", json!("all")),
    ] {
        let mut refused = full.clone();
        refused[key] = value;
        assert!(compiled.validate(&refused).is_err(), "{key}");
    }
}

/// A session in the board whose id is `board`, named home.
fn facets(board: &str, repo: Option<&str>, paths: &[&str]) -> Facets {
    Facets {
        name: Some("home".to_owned()),
        board: Some(board.to_owned()),
        repo: repo.map(str::to_owned),
        org: repo
            .and_then(|repo| repo.split('/').next())
            .map(str::to_lowercase),
        paths: paths.iter().map(|path| (*path).to_owned()).collect(),
    }
}

fn when(board: &[&str], repo: &[&str], path: &[&str]) -> When {
    let of = |values: &[&str]| values.iter().map(|value| (*value).to_owned()).collect();
    When {
        board: Values::of(of(board)),
        repo: Values::of(of(repo)),
        org: Values::default(),
        path: Values::of(of(path)),
    }
}

#[test]
fn a_condition_applies_only_when_every_facet_it_sets_matches() {
    let session = facets(HOME, Some("crumbkit/board"), &["/repos/board/crates"]);
    assert!(When::default().applies(&session));
    assert!(when(&[HOME, STUDIO], &[], &[]).applies(&session));
    assert!(!when(&[STUDIO], &[], &[]).applies(&session));
    assert!(when(&[], &["Crumbkit/Board"], &[]).applies(&session));
    assert!(!when(&[HOME], &["crumbkit/other"], &[]).applies(&session));
    assert!(when(&[], &[], &["/repos/board"]).applies(&session));
    assert!(when(&[], &[], &["/"]).applies(&session));
    assert!(!when(&[], &[], &["/repos/boa"]).applies(&session));
    assert!(!when(&[], &["crumbkit/board"], &[]).applies(&facets(HOME, None, &[])));
    let org = When {
        org: Values::of(vec!["crumbkit".to_owned()]),
        ..When::default()
    };
    assert!(org.applies(&session));
    assert!(!org.applies(&facets(HOME, Some("other/board"), &[])));
    let nowhere = Facets {
        name: None,
        board: None,
        ..facets(HOME, None, &[])
    };
    assert!(When::default().applies(&nowhere));
    assert!(!when(&[HOME], &[], &[]).applies(&nowhere));
    // A board that holds no id matches no when.board, whatever its name.
    let unnamed = Facets {
        board: None,
        ..facets(HOME, None, &[])
    };
    assert!(When::default().applies(&unnamed));
    assert!(!when(&[HOME], &[], &[]).applies(&unnamed));
}

#[test]
fn a_refinement_narrows_only_when_it_keeps_every_facet_to_a_subset_and_narrows_one() {
    let parent = when(&[HOME, STUDIO], &[], &["/repos"]);
    assert_eq!(when(&[HOME], &[], &["/repos"]).not_narrowing(&parent), None);
    assert_eq!(
        when(&[HOME, STUDIO], &[], &["/repos/board"]).not_narrowing(&parent),
        None
    );
    assert_eq!(
        when(&[HOME, STUDIO], &["crumbkit/board"], &["/repos"]).not_narrowing(&parent),
        None
    );
    let same = when(&[STUDIO, HOME], &[], &["/repos"]).not_narrowing(&parent);
    assert!(same.unwrap().contains("no facet more narrowly"));
    let wider = when(&[HOME, GARDEN], &[], &["/repos"]).not_narrowing(&parent);
    assert!(wider.unwrap().contains(&format!("board {GARDEN}")));
    let dropped = when(&[HOME], &[], &[]).not_narrowing(&parent);
    assert!(dropped.unwrap().contains("leaves out path"));
    let outside = when(&[HOME], &[], &["/notes"]).not_narrowing(&parent);
    assert!(outside.unwrap().contains("path /notes"));
    assert_eq!(
        when(&[STUDIO], &[], &[]).not_narrowing(&When::default()),
        None
    );
    assert!(When::default().not_narrowing(&When::default()).is_some());
}

fn held(name: &str, when: Option<When>, refines: Option<&str>) -> Held {
    let mut record: PreferenceRecord = serde_json::from_value(record()).unwrap();
    record.name = name.to_owned();
    record.description = format!("Rule {name}.");
    record.when = when;
    record.refines = refines.map(|parent| format!("/preferences/{parent}.md"));
    Held {
        path: format!("/preferences/{name}.md"),
        blob: "0".repeat(40),
        record,
    }
}

fn names(applied: &[Applied]) -> Vec<(String, Vec<String>)> {
    (applied.iter())
        .map(|row| (row.name.clone(), row.conflicts.clone()))
        .collect()
}

#[test]
fn a_refines_chain_shows_its_most_specific_member_and_siblings_are_both_shown_and_marked() {
    let session = facets(HOME, Some("crumbkit/board"), &["/repos/board"]);
    let all = [
        held("a-base", None, None),
        held("b-personal", Some(when(&[HOME], &[], &[])), Some("a-base")),
        held(
            "c-board",
            Some(when(&[HOME], &["crumbkit/board"], &[])),
            Some("b-personal"),
        ),
        held("d-studio", Some(when(&[STUDIO], &[], &[])), Some("a-base")),
        held(
            "e-path",
            Some(when(&[], &[], &["/repos/board"])),
            Some("a-base"),
        ),
        held("f-alone", None, None),
    ];
    let found: Vec<Found<'_>> = all
        .iter()
        .map(|held| Found {
            board: "personal",
            held,
        })
        .collect();
    let applied = resolve(&found, &session, None);
    assert_eq!(
        names(&applied),
        [
            ("c-board".to_owned(), vec!["e-path".to_owned()]),
            ("e-path".to_owned(), vec!["c-board".to_owned()]),
            ("f-alone".to_owned(), vec![]),
        ]
    );
    let studio = resolve(&found, &facets(STUDIO, None, &[]), None);
    assert_eq!(
        names(&studio),
        [
            ("d-studio".to_owned(), vec![]),
            ("f-alone".to_owned(), vec![])
        ]
    );
    let elsewhere = resolve(&found, &facets("garden", None, &[]), None);
    assert_eq!(
        names(&elsewhere),
        [
            ("a-base".to_owned(), vec![]),
            ("f-alone".to_owned(), vec![])
        ]
    );
}

#[test]
fn roles_and_priority_order_the_preferences_and_a_role_s_own_come_first() {
    let mut lead = held("zzz-lead", None, None);
    lead.record.roles = vec!["lead".to_owned()];
    let mut high = held("mmm-high", None, None);
    high.record.priority = Some(records::Priority::High);
    let plain = held("aaa-plain", None, None);
    let all = [plain, high, lead];
    let found: Vec<Found<'_>> = all
        .iter()
        .map(|held| Found {
            board: "personal",
            held,
        })
        .collect();
    let session = facets(HOME, None, &[]);
    let order = |role| {
        resolve(&found, &session, role)
            .into_iter()
            .map(|row| row.name)
            .collect::<Vec<_>>()
    };
    assert_eq!(order(None), ["mmm-high", "aaa-plain"]);
    assert_eq!(order(Some("lead")), ["zzz-lead", "mmm-high", "aaa-plain"]);
    assert_eq!(order(Some("orchestrator")), ["mmm-high", "aaa-plain"]);
}

/// `count` skipped files and no board left unread.
fn skipped(count: usize) -> Gaps<'static> {
    Gaps {
        skipped: count,
        unread: &[],
    }
}

fn applied(count: usize, description: &str) -> Vec<Applied> {
    (0..count)
        .map(|at| Applied {
            board: "personal".to_owned(),
            path: format!("/preferences/p{at:02}.md"),
            name: format!("preference-number-{at:02}"),
            description: description.to_owned(),
            conflicts: Vec::new(),
        })
        .collect()
}

#[test]
fn the_block_keeps_its_count_and_byte_budgets_and_names_what_it_left_out() {
    let session = facets(HOME, None, &[]);
    let (text, shown) = block(
        &session,
        None,
        &applied(5, "Rule."),
        false,
        skipped(0),
        3,
        9_000,
    );
    assert_eq!((shown, text.matches("\n- ").count()), (3, 3));
    assert!(text.contains("2 more preferences are not shown"), "{text}");
    assert!(
        text.contains("preference-number-03, preference-number-04\n"),
        "{text}"
    );
    for limit in [1_000, 1_500, 2_500, 9_000] {
        let (text, shown) = block(
            &session,
            None,
            &applied(80, &"y".repeat(120)),
            false,
            skipped(3),
            45,
            limit,
        );
        assert!(text.len() <= limit, "{limit}: {}", text.len());
        assert!(text.contains("more preferences are not shown"), "{limit}");
        assert_eq!(shown == 45, limit == 9_000, "{limit}: {shown}");
    }
    let (text, shown) = block(&session, Some("lead"), &[], false, skipped(2), 45, 9_000);
    assert_eq!(shown, 0);
    assert!(
        text.starts_with(&format!(
            "The owner's preferences for this session (board home, id {HOME}, role lead)."
        )),
        "{text}"
    );
    assert!(text.contains("2 files are in /preferences without being a typed preference"));
    assert!(text.contains("board preferences write") && text.contains("memory file"));
    let no_id = Facets {
        board: None,
        ..session.clone()
    };
    let (text, _) = block(&no_id, None, &[], false, skipped(0), 45, 9_000);
    assert!(
        text.starts_with(
            "The owner's preferences for this session (board home, which holds no board id, so a \
             preference that names a board does not apply; `board id show --apply` gives it one)."
        ),
        "{text}"
    );
    let outside = Facets {
        name: None,
        ..no_id
    };
    let (text, _) = block(&outside, None, &[], false, skipped(0), 45, 9_000);
    assert!(
        text.starts_with(
            "The owner's preferences for this session (no board holds this directory, so a \
             preference that names a board does not apply)."
        ),
        "{text}"
    );
}

#[test]
fn the_block_names_a_board_it_could_not_read_and_says_nothing_of_one_it_read() {
    let session = facets(STUDIO, None, &[]);
    let unread = [Unread {
        board: "personal".to_owned(),
        code: "board::config::not_found".to_owned(),
        message: "no personal board is at /gone".to_owned(),
    }];
    let gaps = Gaps {
        skipped: 0,
        unread: &unread,
    };
    let (text, shown) = block(&session, None, &applied(2, "Rule."), true, gaps, 45, 9_000);
    assert_eq!(shown, 2);
    assert!(
        text.contains(
            "\nThe personal board's preferences are missing from this block, because it could not \
             be read (board::config::not_found); `board --personal preferences load` shows why: no \
             personal board is at /gone\n"
        ),
        "{text}"
    );
    let (read, _) = block(
        &session,
        None,
        &applied(2, "Rule."),
        true,
        skipped(0),
        45,
        9_000,
    );
    assert!(!read.contains("missing"), "{read}");
    assert_eq!(text.lines().count(), read.lines().count() + 1, "{text}");
}

#[test]
fn a_line_is_cut_at_150_characters_on_a_word_and_a_shorter_one_is_whole() {
    let words = ["word"; 60].join(" ");
    let line = cut(&format!("- long-rule: {words}."));
    assert!(line.chars().count() <= 150, "{line}");
    assert!(line.ends_with(" word\u{2026}"), "{line}");
    let exact = format!("- exact: {}.", "a".repeat(150 - "- exact: ".len() - 1));
    assert_eq!(cut(&exact), exact);
    let mut rows = applied(1, "A short rule.");
    rows[0].conflicts = vec!["other".to_owned()];
    assert_eq!(
        crate::load::line(&rows[0], true),
        "- preference-number-00 (personal) [conflicts with other]: A short rule.\n"
    );
}

#[test]
fn ranking_shares_words_as_the_home_script_did() {
    assert_eq!(
        tokens(
            "mark-prs-ready",
            "Never hand the owner a draft pull request."
        ),
        [
            "draft", "hand", "mark", "never", "owner", "prs", "pull", "ready", "request"
        ]
        .iter()
        .map(|word| (*word).to_owned())
        .collect()
    );
    let drafts = held("mark-prs-ready", None, None);
    let mut jiff = held("jiff", None, None);
    jiff.record.description = "Rust code uses jiff for dates.".to_owned();
    let mut ready = drafts.clone();
    ready.record.description = "Never hand the owner a draft pull request.".to_owned();
    let ranked = rank("", "draft pull request", &[&jiff, &ready]);
    assert_eq!(ranked.len(), 1);
    assert_eq!(ranked[0].1.record.name, "mark-prs-ready");
}

#[test]
fn a_rendered_preference_reads_back_as_the_record_it_renders() {
    let mut preference: PreferenceRecord = serde_json::from_value(record()).unwrap();
    preference.description = "Say this: always # and \"quote\" it.".to_owned();
    preference.when = Some(when(&[HOME], &["crumbkit/board"], &["/repos/board"]));
    preference.refines = Some("/preferences/all-prs.md".to_owned());
    preference.priority = Some(records::Priority::High);
    preference.roles = vec!["lead".to_owned()];
    let text = render(&preference, "The rule.\n\n**Why:** because.\n");
    let read = board_model::frontmatter(text.as_bytes()).unwrap().unwrap();
    assert_eq!(read, serde_json::to_value(&preference).unwrap());
    assert!(
        text.ends_with("---\n\nThe rule.\n\n**Why:** because.\n"),
        "{text}"
    );
}

#[test]
fn a_credential_is_found_and_ordinary_words_are_not() {
    assert!(holds_secret(&format!("token ghp_{}", "a".repeat(36))));
    assert!(holds_secret("Use password=hunter2hunter2 always."));
    assert!(!holds_secret("Never print a password or a token."));
}

const LEGACY: &str = "---\nname: ask-once\ndescription: \"Ask: one question.\"\nscope: all\npriority: high\nroles: [lead]\ndate: 2026-11-22\n---\n\nBody with --- inside.\n";

/// What `write` renders for LEGACY's preference on LEGACY's own date, with
/// `when` in place of `{when}`.
fn standard(when: &str) -> String {
    format!(
        "---\n$type: preferences/preference/v1\nname: ask-once\ndescription: \"Ask: one question.\"\ndate: 2026-11-22\n{when}priority: high\nroles: [\"lead\"]\n---\n\nBody with --- inside.\n"
    )
}

#[test]
fn migration_writes_the_layout_write_renders_on_the_file_s_own_date_and_turns_scope_into_a_condition_on_the_board_s_id()
 {
    let (text, scope, becomes) = migrated(LEGACY, "ask-once", "personal", Some(HOME)).unwrap();
    assert_eq!((scope.as_str(), becomes.as_str()), ("all", "no when"));
    assert_eq!(text, standard(""));
    let personal = LEGACY.replace("scope: all", "scope: personal");
    let (text, _, becomes) = migrated(&personal, "ask-once", "personal", Some(HOME)).unwrap();
    assert_eq!(becomes, format!("when.board: [{HOME}]"));
    assert_eq!(text, standard(&format!("when:\n  board: [\"{HOME}\"]\n")));
    // The same bytes `write` renders for the record the file reads as.
    let mut record: PreferenceRecord =
        serde_json::from_value(board_model::frontmatter(text.as_bytes()).unwrap().unwrap())
            .unwrap();
    record.description = "Ask: one question.".to_owned();
    assert_eq!(render(&record, "Body with --- inside."), text);
    // Any order of keys and an unquoted description come out the same.
    let shuffled = "---\ndate: 2026-11-22\nroles: [lead]\nscope: all\ndescription: 'Ask: one question.'\npriority: high\nname: ask-once\n---\n\nBody with --- inside.\n";
    assert_eq!(
        migrated(shuffled, "ask-once", "personal", Some(HOME))
            .unwrap()
            .0,
        standard("")
    );
    let studio = LEGACY.replace("scope: all", "scope: studio");
    assert_eq!(
        migrated(&studio, "ask-once", "studio", Some(STUDIO))
            .unwrap()
            .2,
        format!("when.board: [{STUDIO}]")
    );
    // A board that holds no id still migrates a file that names no board.
    assert_eq!(
        migrated(LEGACY, "ask-once", "studio", None).unwrap().2,
        "no when"
    );
}

#[test]
fn migration_refuses_each_file_a_record_cannot_hold() {
    let refused =
        |text: &str, stem: &str| migrated(text, stem, "personal", Some(HOME)).unwrap_err();
    assert!(
        refused(&LEGACY.replace("scope: all", "scope: studio"), "ask-once")
            .contains("scope studio")
    );
    let unnamed = migrated(
        &LEGACY.replace("scope: all", "scope: studio"),
        "ask-once",
        "studio",
        None,
    )
    .unwrap_err();
    assert!(
        unnamed.contains("holds no board id") && unnamed.contains("board id show --apply"),
        "{unnamed}"
    );
    assert!(refused(LEGACY, "ask-twice").contains("is not its file's name"));
    assert!(refused(&LEGACY.replace("scope: all\n", ""), "ask-once").contains("no scope"));
    assert!(refused(&LEGACY.replace("date: 2026-11-22\n", ""), "ask-once").contains("no date"));
    assert!(refused("No frontmatter.\n", "ask-once").contains("no frontmatter"));
    assert!(refused("---\nname: x\n", "x").contains("no closing"));
}

/// Each line the standard layout has no place for refuses the file, naming
/// the line by its number in the file, where the opening `---` is line 1.
/// The same file without that line migrates.
#[test]
fn migration_refuses_a_line_the_layout_cannot_carry_naming_it_and_admits_the_file_without_it() {
    let cases = [
        (
            "scope: all\n",
            "scope: all\n# kept until the review\n",
            "line 5",
            "comment",
        ),
        ("scope: all\n", "scope: all\n\n", "line 5", "blank"),
        (
            "scope: all\n",
            "scope: all\nload: always\n",
            "line 5",
            "load",
        ),
        (
            "scope: all\n",
            "scope: all # everywhere\n",
            "line 4",
            "comment",
        ),
        (
            "roles: [lead]\n",
            "roles: [lead] # for now\n",
            "line 6",
            "comment",
        ),
        (
            "description: \"Ask: one question.\"\n",
            "description: |\n  Ask: one question.\n",
            "line 3",
            "more than one line",
        ),
        (
            "roles: [lead]\n",
            "roles:\n  - lead\n",
            "line 6",
            "more than one line",
        ),
        // Comments Board's reader drops that no ` #` inside the value marks.
        ("priority: high\n", "priority: #high\n", "line 5", "comment"),
        (
            "description: \"Ask: one question.\"\n",
            "description: \"Ask: one question.\" # note \"b\"\n",
            "line 3",
            "comment",
        ),
        (
            "roles: [lead]\n",
            "roles: [lead] # until [x]\n",
            "line 6",
            "comment",
        ),
        (
            "scope: all\n",
            "scope: all\t# everywhere\n",
            "line 4",
            "comment",
        ),
        (
            "description: \"Ask: one question.\"\n",
            "description: \"Ask: one question.\"\n  more words\n",
            "line 4",
            "continues a value",
        ),
        (
            "scope: all\n",
            "scope: all\njust words\n",
            "line 5",
            "is not a key",
        ),
    ];
    for (line, replaced, number, why) in cases {
        let text = LEGACY.replace(line, replaced);
        let refused = migrated(&text, "ask-once", "personal", Some(HOME)).unwrap_err();
        assert!(
            refused.contains(number) && refused.contains(why),
            "{replaced:?}: {refused}"
        );
        assert!(
            migrated(
                &text.replace(replaced, line),
                "ask-once",
                "personal",
                Some(HOME)
            )
            .is_ok(),
            "{replaced:?}"
        );
    }
}

/// A `#` that is part of a value, inside quotes or a word, is no comment,
/// so the file migrates and the value keeps it.
#[test]
fn migration_keeps_a_hash_that_is_part_of_a_value() {
    for (line, description) in [
        (
            "description: \"Ask: one # question.\"\n",
            "Ask: one # question.",
        ),
        (
            "description: 'Ask: one # question.'\n",
            "Ask: one # question.",
        ),
        ("description: Ask in C# once.\n", "Ask in C# once."),
    ] {
        let text = LEGACY.replace("description: \"Ask: one question.\"\n", line);
        let (written, _, _) = migrated(&text, "ask-once", "personal", Some(HOME)).unwrap();
        let read = board_model::frontmatter(written.as_bytes())
            .unwrap()
            .unwrap();
        assert_eq!(read["description"], description, "{line:?}");
    }
}

/// The description checks: over 500 characters, more than one line through
/// an escaped newline, or missing, each refuses; 500 characters on one line
/// migrates.
#[test]
fn migration_refuses_a_description_a_preference_cannot_hold_and_admits_its_twin() {
    let with = |description: &str| {
        LEGACY.replace(
            "description: \"Ask: one question.\"\n",
            &format!("description: {description}\n"),
        )
    };
    let refused = |text: &str| migrated(text, "ask-once", "personal", Some(HOME)).unwrap_err();
    let admitted = |text: &str| migrated(text, "ask-once", "personal", Some(HOME)).is_ok();
    assert!(refused(&with(&"a".repeat(501))).contains("over 500 characters"));
    assert!(admitted(&with(&"a".repeat(500))));
    assert!(refused(&with("\"Ask:\\nnext.\"")).contains("more than one line"));
    assert!(admitted(&with("\"Ask: next.\"")));
    let missing = LEGACY.replace("description: \"Ask: one question.\"\n", "");
    assert!(refused(&missing).contains("no description"));
}

/// A body that the standard layout would change, one not held as a blank
/// line, its text and a final newline, refuses the file, so every file the
/// migration writes keeps its body byte for byte. LEGACY's body migrates.
#[test]
fn migration_refuses_a_body_the_layout_would_change_and_admits_one_it_keeps() {
    let body = "\nBody with --- inside.\n";
    for changed in [
        "\n    indented code\n",
        "\n\nBody with --- inside.\n",
        "\nBody with --- inside.\n\n",
        "\nBody with --- inside.",
        "Body with --- inside.\n",
        "",
    ] {
        let text = LEGACY.replace(body, changed);
        let refused = migrated(&text, "ask-once", "personal", Some(HOME)).unwrap_err();
        assert!(refused.contains("its body"), "{changed:?}: {refused}");
    }
    let (written, _, _) = migrated(LEGACY, "ask-once", "personal", Some(HOME)).unwrap();
    assert!(written.ends_with(&format!("---\n{body}")), "{written}");
}

#[test]
fn a_board_other_than_the_personal_board_is_labelled_by_its_directory() {
    assert_eq!(
        board_name(Some(Path::new("/Users/ana/Code/board/studio"))),
        "studio"
    );
    assert_eq!(board_name(Some(Path::new("/tmp/.tmpAb_C9"))), "tmpab-c9");
    assert_eq!(board_name(None), "board");
}

/// lint.toml's `[mod_context]` budget, which the mod's tests measure on a
/// copy of this header: at most 400 words of fixed text, and 60 a line.
#[test]
fn the_block_s_fixed_text_and_each_line_keep_the_mod_context_budget() {
    let session = facets(HOME, None, &[]);
    let words = |text: &str| text.split_whitespace().count();
    let unread = [Unread {
        board: "personal".to_owned(),
        code: "board::config::not_found".to_owned(),
        message: "word ".repeat(100),
    }];
    let gaps = [
        (None, false, skipped(0)),
        (Some("orchestrator"), true, skipped(2)),
        (
            Some("orchestrator"),
            true,
            Gaps {
                skipped: 2,
                unread: &unread,
            },
        ),
    ];
    for (role, mark, gaps) in gaps {
        let (fixed, _) = block(&session, role, &[], mark, gaps, 45, 9_000);
        assert!(words(&fixed) <= 400, "{fixed}");
    }
    let (with_rest, _) = block(
        &session,
        None,
        &applied(3, "Rule."),
        false,
        skipped(0),
        1,
        9_000,
    );
    assert!(words(&with_rest) <= 400, "{with_rest}");
    let longest = crate::load::line(&applied(1, &"a ".repeat(200))[0], true);
    assert!(words(&longest) <= 60, "{longest}");
}
