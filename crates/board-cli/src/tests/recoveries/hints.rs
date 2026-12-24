//! The hint walk, one test for each part of the starts: crumbkit-test
//! follows each command a hint names, up to three hops, and pins the chains
//! in the part's `recoveries.txt`.

use super::parts::{
    EARLIER_DEGRADED_ENTRIES, KNOWN_BOARDS_AND_SYNCS, LATER_DEGRADED_ENTRIES, PARTS, PLUGIN_CALLS,
    Part, REFUSALS_ON_THE_SEED, STARLARK_PLUGINS, WRITES_AND_OTHER_BOARDS,
};
use super::*;

/// Follows the hints from `starts`, which must provoke each code that
/// `part` names, pins the chains in the part's golden folder, and returns
/// each `board check` a hint says to run after a fix.
fn recover(part: &Part, starts: &[Failing<'_>]) -> BTreeSet<String> {
    let (binary, reader) = (binary(), BoardReader::default());
    let examples = Examples::new(&binary, "")
        .env(ENV)
        .allow(part.allow)
        .failure_reader(&reader);
    let codes = part.codes();
    let recoveries = Recoveries::new(examples, &codes).starts(starts);
    Suite::new(build)
        .goldens(&part.goldens())
        .recoveries(recoveries)
        .run(Check::Recoveries);
    reader.then_run.take()
}

/// The command lines that a chain of `report` comes round to, having run
/// them earlier in the chain. It panics at a chain longer than three hops.
///
/// The report indents a chain's step by two spaces for each hop, and
/// crumbkit lists, without running it, a fourth hop or a command line the
/// chain ran already. This reads only that layout, so it still checks the
/// report if crumbkit rewords why it stopped.
fn come_round(report: &str) -> Vec<&str> {
    let mut repeated = Vec::new();
    for chain in report.split("\n\n") {
        let mut lines = chain.lines();
        let mut ran: Vec<&str> = lines.next().into_iter().collect();
        for line in lines {
            let step = line.trim_start();
            let Some(command) = step.strip_prefix("run ") else {
                continue;
            };
            let hop = (line.len() - step.len()) / 2;
            assert!(hop <= 3, "a chain is longer than three hops: {line}");
            if ran.contains(&command) {
                repeated.push(command);
            }
            ran.push(command);
        }
    }
    repeated
}

/// The chains of `part`'s golden file.
fn report(part: &Part) -> String {
    std::fs::read_to_string(format!("{}/recoveries.txt", part.goldens())).unwrap()
}

/// Runs the hint walk of `part`, and checks that no chain changes a shared
/// board and that a chain comes round only to a `check` that a hint says to
/// run after a step Board cannot take.
fn walk(part: &Part) {
    let starts = part.starts(false);
    let before = snapshot(&starts.shared);
    let then_run = recover(part, &starts.failing);
    let after = snapshot(&starts.shared);
    let changed: Vec<_> = before
        .keys()
        .chain(after.keys())
        .filter(|path| before.get(*path) != after.get(*path))
        .collect();
    assert!(
        changed.is_empty(),
        "a chain changed a shared board: {changed:?}"
    );
    for command in come_round(&report(part)) {
        assert!(
            then_run.contains(command),
            "a chain comes round to {command}, which no hint says to run after a fix"
        );
    }
}

#[test]
fn some_pinned_chain_comes_round_to_a_check_so_the_rule_on_coming_round_checks_something() {
    let repeated: usize = (PARTS.iter())
        .map(|part| come_round(&report(part)).len())
        .sum();
    assert!(
        repeated > 0,
        "no chain comes round to a check, so the rule in walk checks nothing"
    );
}

#[test]
fn hints_from_checks_and_reads_of_earlier_degraded_entries_lead_within_three_hops_to_success_or_advice_and_change_no_shared_board()
 {
    walk(&EARLIER_DEGRADED_ENTRIES);
}

#[test]
fn hints_from_checks_and_reads_of_later_degraded_entries_lead_within_three_hops_to_success_or_advice_and_change_no_shared_board()
 {
    walk(&LATER_DEGRADED_ENTRIES);
}

#[test]
fn hints_from_refusals_and_refused_puts_on_the_seed_lead_within_three_hops_to_success_or_advice_and_change_no_shared_board()
 {
    walk(&REFUSALS_ON_THE_SEED);
}

#[test]
fn hints_from_writes_and_boards_apart_from_the_seed_lead_within_three_hops_to_success_or_advice_and_change_no_shared_board()
 {
    walk(&WRITES_AND_OTHER_BOARDS);
}

#[test]
fn hints_from_plugin_calls_lead_within_three_hops_to_success_or_advice_and_change_no_shared_board()
{
    walk(&PLUGIN_CALLS);
}

#[test]
fn hints_from_known_boards_syncs_skills_and_repositories_lead_within_three_hops_to_success_or_advice_and_change_no_shared_board()
 {
    walk(&KNOWN_BOARDS_AND_SYNCS);
}

#[test]
fn hints_from_starlark_plugins_lead_within_three_hops_to_success_or_advice_and_change_no_shared_board()
 {
    walk(&STARLARK_PLUGINS);
}
