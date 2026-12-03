//! The bypass plugin through the binary, in the owner's personal board
//! with the test signer: what `grant` writes and refuses, and when `check`
//! admits a gate's retried action through a grant. Each refusal has an
//! admitted twin.

use super::*;

/// A reason of `words` words.
fn reason(words: usize) -> String {
    vec!["word"; words].join(" ")
}

/// `bypass.grant` flags for `gate` and `scope` with a 20-word reason and
/// the exact confirmation.
fn flags(gate: &str, scope: &str) -> Vec<String> {
    [
        "--gate",
        gate,
        "--scope",
        scope,
        "--reason",
        &reason(20),
        "--confirm",
        &format!("I bypass {gate} for {scope}"),
    ]
    .map(str::to_owned)
    .to_vec()
}

impl Personal {
    /// `board --json call bypass.<capability>` with `flags`: its exit code
    /// and its one document.
    fn bypass(&self, capability: &str, flags: &[String]) -> (u8, Value) {
        let target = format!("bypass.{capability}");
        let mut arguments = vec!["--json", "call", &target];
        arguments.extend(flags.iter().map(String::as_str));
        let ran = self.run(&arguments);
        (ran.code, json(&ran))
    }

    /// The output of a `bypass.grant` that must write.
    fn grant(&self, flags: &[String]) -> Value {
        let (code, document) = self.bypass("grant", flags);
        assert_eq!(code, 0, "{document}");
        document["data"]["output"].clone()
    }

    /// The output of `bypass.check` for `gate` and `scope`.
    fn check(&self, gate: &str, scope: &str, extra: &[&str]) -> Value {
        let mut given = vec!["--gate".to_owned(), gate.to_owned(), "--scope".to_owned()];
        given.push(scope.to_owned());
        given.extend(extra.iter().map(|each| (*each).to_owned()));
        let (code, document) = self.bypass("check", &given);
        assert_eq!(code, 0, "{document}");
        document["data"]["output"].clone()
    }

    /// The paths under `/bypasses` in the working tree.
    fn bypasses(&self) -> Vec<String> {
        let Ok(entries) = std::fs::read_dir(self.board.workdir().join("bypasses")) else {
            return Vec::new();
        };
        let mut paths: Vec<String> = (entries.map(|entry| entry.unwrap().path()))
            .filter_map(|path| Some(format!("/bypasses/{}", path.file_stem()?.to_str()?)))
            .collect();
        paths.sort();
        paths.dedup();
        paths
    }
}

const WIP: &str = "changes::wip::full";
const CHANGE: &str = "/changes/a";

#[test]
fn grant_refuses_a_19_word_reason_and_writes_a_process_grant_with_20() {
    let personal = Personal::enabling(&["bypass"]);
    let mut short = flags(WIP, CHANGE);
    short[5] = reason(19);
    let (code, refused) = personal.bypass("grant", &short);
    assert_ne!(code, 0);
    assert_eq!(refused["code"], "bypass::grant::reason_short", "{refused}");
    assert_eq!(personal.bypasses(), Vec::<String>::new());
    let granted = personal.grant(&flags(WIP, CHANGE));
    assert_eq!((&granted["class"], &granted["state"]), (&json!("process"), &json!("active")));
    let path = granted["path"].as_str().unwrap();
    let record = personal.record(path).unwrap();
    assert_eq!(
        (&record["$type"], &record["gate"], &record["scope"], &record["reason"]),
        (&json!("bypass/grant/v1"), &json!(WIP), &json!(CHANGE), &json!(reason(20)))
    );
    assert_eq!(personal.pending(), Vec::<String>::new());
}

#[test]
fn grant_refuses_a_confirmation_one_character_off_and_writes_with_the_exact_one() {
    let personal = Personal::enabling(&["bypass"]);
    let mut off = flags(WIP, CHANGE);
    off[7] = format!("I bypass {WIP} for {CHANGE}.");
    let (code, refused) = personal.bypass("grant", &off);
    assert_ne!(code, 0);
    assert_eq!(refused["code"], "bypass::grant::unconfirmed", "{refused}");
    assert_eq!(personal.bypasses(), Vec::<String>::new());
    personal.grant(&flags(WIP, CHANGE));
    assert_eq!(personal.bypasses().len(), 1);
}

#[test]
fn grant_refuses_a_code_board_gives_when_it_cannot_act_and_writes_for_a_gate() {
    let personal = Personal::enabling(&["bypass"]);
    let (code, refused) = personal.bypass("grant", &flags("board::json::parse", CHANGE));
    assert_ne!(code, 0);
    assert_eq!(refused["code"], "bypass::grant::not_a_gate", "{refused}");
    let unmet = "changes::gate::unmet";
    let (code, refused) = personal.bypass("grant", &flags(unmet, CHANGE));
    assert_ne!(code, 0);
    assert_eq!(refused["code"], "bypass::grant::not_a_gate", "{refused}");
    assert_eq!(personal.bypasses(), Vec::<String>::new());
    let granted = personal.grant(&flags(unmet, "/changes/a#plan-sections"));
    assert_eq!(granted["class"], "process");
}

#[test]
fn check_admits_only_a_grant_of_the_same_code_and_scope() {
    let personal = Personal::enabling(&["bypass"]);
    let granted = personal.grant(&flags(WIP, CHANGE));
    let admitted = personal.check(WIP, CHANGE, &[]);
    assert_eq!(
        (&admitted["admitted"], &admitted["grant"]),
        (&json!(true), &granted["path"])
    );
    for (gate, scope) in [(WIP, "/changes/b"), ("changes::plan::too_long", CHANGE)] {
        let other = personal.check(gate, scope, &[]);
        assert_eq!(other["admitted"], false, "{gate} {scope}: {other}");
    }
}

#[test]
fn check_admits_nothing_through_a_grant_past_its_until() {
    let personal = Personal::enabling(&["bypass"]);
    let granted = personal.grant(&flags(WIP, CHANGE));
    let path = granted["path"].as_str().unwrap();
    let mut record = personal.record(path).unwrap();
    record["until"] = json!("2020-01-01T00:00:00Z");
    personal.write(&format!("{}.json", &path[1..]), &record.to_string());
    let expired = personal.check(WIP, CHANGE, &[]);
    assert_eq!(expired["admitted"], false, "{expired}");
    personal.grant(&flags(WIP, CHANGE));
    assert_eq!(personal.check(WIP, CHANGE, &[])["admitted"], true);
}

#[test]
fn grant_refuses_a_window_over_24_hours_and_list_shows_each_grant_with_its_state() {
    let personal = Personal::enabling(&["bypass"]);
    let mut long = flags(WIP, CHANGE);
    long.extend(["--for".to_owned(), "1441".to_owned()]);
    let (code, refused) = personal.bypass("grant", &long);
    assert_ne!(code, 0);
    assert_eq!(refused["code"], "board::plugin::bad_input", "{refused}");
    long[9] = "1440".to_owned();
    let granted = personal.grant(&long);
    let (code, listed) = personal.bypass("list", &[]);
    assert_eq!(code, 0, "{listed}");
    let rows = &listed["data"]["output"]["grants"];
    assert_eq!(rows.as_array().unwrap().len(), 1, "{listed}");
    assert_eq!(
        (&rows[0]["path"], &rows[0]["state"], &rows[0]["gate"]),
        (&granted["path"], &json!("active"), &json!(WIP))
    );
}
