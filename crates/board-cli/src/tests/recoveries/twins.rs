//! The twin check, one test for each part of the starts: crumbkit-test runs
//! each refusal beside a line one word apart that succeeds. Each part
//! passes every code, and lists as unprovoked each code that another part
//! twins; one test checks that the parts together twin every code that a
//! test can provoke.

use super::parts::{
    EARLIER_DEGRADED_ENTRIES, KNOWN_BOARDS_AND_SYNCS, LATER_DEGRADED_ENTRIES, PARTS, PLUGIN_CALLS,
    Part, REFUSALS_ON_THE_SEED, STARLARK_PLUGINS, WRITES_AND_OTHER_BOARDS,
};
use super::*;

/// Why a part lists a code that it neither pairs nor excuses.
const ELSEWHERE: &str = "another part of the twin check pairs the code or excuses it, as the_parts_together_twin_every_code_a_test_can_provoke checks";

/// Runs the twins of `part`.
fn twin(part: &Part) {
    let starts = part.starts(true);
    let (binary, reader) = (binary(), BoardReader::default());
    let examples = Examples::new(&binary, "")
        .env(ENV)
        .allow(&starts.untwinned)
        .failure_reader(&reader);
    let (codes, mut unprovoked) = declared();
    let unreproduced: BTreeSet<&str> = NOT_REPRODUCED
        .iter()
        .map(|(code, _)| code.as_str())
        .collect();
    let elsewhere = Code::ALL.into_iter().filter(|code| {
        let code = code.as_str();
        !unreproduced.contains(code)
            && !starts.paired.contains(code)
            && !starts.excused.contains(code)
    });
    unprovoked.extend(elsewhere.map(|code| Unprovoked::new(crumbkit_code(code), ELSEWHERE)));
    let twins = Twins::new(examples, &codes)
        .pairs(&starts.pairs)
        .unprovoked(&unprovoked);
    Suite::new(build).twins(twins).run(Check::Twins);
}

#[test]
fn the_parts_together_twin_every_code_a_test_can_provoke() {
    let (mut paired, mut excused) = (BTreeSet::new(), BTreeSet::new());
    for part in &PARTS {
        let starts = part.starts(true);
        paired.extend(starts.paired);
        excused.extend(starts.excused);
    }
    let stale: Vec<&&str> = paired.intersection(&excused).collect();
    assert!(
        stale.is_empty(),
        "an opt-out excuses a code that a twin pairs: {stale:?}"
    );
    let unreproduced: BTreeSet<&str> = NOT_REPRODUCED
        .iter()
        .map(|(code, _)| code.as_str())
        .collect();
    let untwinned: Vec<&str> = (Code::ALL.into_iter())
        .map(Code::as_str)
        .filter(|code| {
            !unreproduced.contains(code) && !paired.contains(code) && !excused.contains(code)
        })
        .collect();
    assert!(
        untwinned.is_empty(),
        "no part pairs or excuses these codes, and NOT_REPRODUCED does not list them: {untwinned:?}"
    );
}

#[test]
fn each_refusal_among_checks_and_reads_of_earlier_degraded_entries_has_a_twin_one_word_apart_that_succeeds()
 {
    twin(&EARLIER_DEGRADED_ENTRIES);
}

#[test]
fn each_refusal_among_checks_and_reads_of_later_degraded_entries_has_a_twin_one_word_apart_that_succeeds()
 {
    twin(&LATER_DEGRADED_ENTRIES);
}

#[test]
fn each_refusal_among_refusals_and_refused_puts_on_the_seed_has_a_twin_one_word_apart_that_succeeds()
 {
    twin(&REFUSALS_ON_THE_SEED);
}

#[test]
fn each_refusal_among_writes_and_boards_apart_from_the_seed_has_a_twin_one_word_apart_that_succeeds()
 {
    twin(&WRITES_AND_OTHER_BOARDS);
}

#[test]
fn each_refusal_among_plugin_calls_has_a_twin_one_word_apart_that_succeeds() {
    twin(&PLUGIN_CALLS);
}

#[test]
fn each_refusal_among_known_boards_syncs_skills_and_repositories_has_a_twin_one_word_apart_that_succeeds()
 {
    twin(&KNOWN_BOARDS_AND_SYNCS);
}

#[test]
fn each_refusal_among_starlark_plugins_has_a_twin_one_word_apart_that_succeeds() {
    twin(&STARLARK_PLUGINS);
}
