//! How `journeys.run` hands a filled `{name}` to bash: each value reaches a
//! command as one word of data wherever the name stands, steps.json shows
//! the command with the value filled in, and a command that opens a heredoc
//! and holds a `{name}` is blocked.

use super::*;

/// A step that prints `value`, keeps it as `{title}` and runs `uses`.
fn kept(value: &str, uses: &[&str]) -> String {
    let commands: Vec<String> = uses.iter().map(|c| format!("$ {c}\n? 0")).collect();
    format!(
        "### 1. Keep\n\n{FENCE}console\n$ printf '%s' '{}'\n{FENCE}\n\n- keep: title = stdout\n\n{FENCE}console\n{}\n{FENCE}\n",
        value.replace('\'', "'\\''"),
        commands.join("\n")
    )
}

/// The stdout of each command of the run's first step.
fn stdouts(out: &str) -> Vec<String> {
    (steps_file(out)["steps"][0]["commands"]
        .as_array()
        .unwrap()
        .iter())
    .map(|c| c["stdout"].as_str().unwrap().to_owned())
    .collect()
}

#[test]
fn a_kept_value_with_shell_words_is_printed_as_text() {
    let journeys = Journeys::new();
    let value = "x; echo ran-as-code";
    let path = journeys.journey("j", "reads", &kept(value, &["echo {title}"]));
    let out = journeys.out("j");
    let summary = journeys.run(&path, &out, &[]);
    assert_eq!(summary["verdict"], "pass", "{summary}");
    assert_eq!(stdouts(&out)[1], format!("{value}\n"));
    let written = steps_file(&out);
    assert_eq!(
        written["steps"][0]["commands"][1]["command"],
        format!("echo {value}"),
        "steps.json shows the command with the value filled in"
    );
}

#[test]
fn a_kept_value_with_a_quote_reads_the_same_inside_and_outside_quotes() {
    let journeys = Journeys::new();
    let uses = [
        "echo {title}",
        "echo \"title: {title}\"",
        "printf '%s' '{title}'",
        "echo \"$(printf '<%s>' {title})\"",
        "echo '[{title}]' \"[{title}]\" [{title}]",
    ];
    let path = journeys.journey("j", "reads", &kept("Ana's list", &uses));
    let out = journeys.out("j");
    let summary = journeys.run(&path, &out, &[]);
    assert_eq!(summary["verdict"], "pass", "{summary}");
    assert_eq!(
        stdouts(&out)[1..],
        [
            "Ana's list\n",
            "title: Ana's list\n",
            "Ana's list",
            "<Ana's list>\n",
            "[Ana's list] [Ana's list] [Ana's list]\n"
        ]
    );
}

#[test]
fn a_value_with_spaces_and_a_star_stays_one_word_and_digits_count() {
    let journeys = Journeys::new();
    let steps = console(
        "1. Words",
        "$ printf '<%s>' {v}\n$ printf '<%s>' \"{v}\"\n$ echo $(( {n} + 1 )) $(( {n} << 1 ))\n$ [[ {n} -eq 41 ]]",
        "",
    );
    let path = journeys.journey("j", "reads", &steps);
    let out = journeys.out("j");
    let summary = journeys.run(&path, &out, &["--var", "v=a  b *", "--var", "n=41"]);
    assert_eq!(summary["verdict"], "pass", "{summary}");
    assert_eq!(stdouts(&out), ["<a  b *>", "<a  b *>", "42 82\n", ""]);
}

#[test]
fn a_var_and_a_secret_with_shell_words_run_nothing_and_are_saved_as_given() {
    let journeys = Journeys::new();
    let first = journeys.runs.path().join("first");
    let second = journeys.runs.path().join("second");
    let var = format!("$(touch {})", first.display());
    let secret = format!("; touch {}", second.display());
    let steps = console("1. Both", "$ echo {v} {s}\n? 0", "");
    let path = journeys.journey("j", "reads", &steps);
    let out = journeys.out("j");
    let flags = [
        "--var",
        &format!("v={var}"),
        "--secret",
        &format!("s={secret}"),
    ];
    let summary = journeys.run(&path, &out, &flags);
    assert_eq!(summary["verdict"], "pass", "{summary}");
    assert!(!first.exists() && !second.exists());
    let command = &steps_file(&out)["steps"][0]["commands"][0];
    assert_eq!(command["command"], format!("echo {var} {{s}}"));
    assert_eq!(command["stdout"], format!("{var} {{s}}\n"));
}

#[test]
fn a_command_that_opens_a_heredoc_with_a_value_is_blocked_and_a_here_string_runs() {
    let journeys = Journeys::new();
    let heredoc = console("1. Heredoc", "$ cat <<EOF\n> {v}\n> EOF", "");
    let path = journeys.journey("h", "reads", &heredoc);
    let summary = journeys.run(&path, &journeys.out("h"), &["--var", "v=a b"]);
    let step = &summary["steps"][0];
    assert_eq!(step["verdict"], "blocked", "{summary}");
    let reason = step["reason"].as_str().unwrap();
    assert!(
        reason.contains("cat <<EOF") && reason.contains("printf"),
        "{reason}"
    );
    let plain = console("1. Heredoc", "$ cat <<EOF\n> hi\n> EOF\n? 0\nhi", "");
    let path = journeys.journey("p", "reads", &plain);
    assert_eq!(
        journeys.run(&path, &journeys.out("p"), &[])["verdict"],
        "pass"
    );
    let here = console("1. Here", "$ cat <<< {v}\n? 0\na b", "");
    let path = journeys.journey("s", "reads", &here);
    let summary = journeys.run(&path, &journeys.out("s"), &["--var", "v=a b"]);
    assert_eq!(summary["verdict"], "pass", "{summary}");
}

#[test]
fn a_quote_in_a_comment_changes_neither_a_later_value_nor_the_heredoc_check() {
    let journeys = Journeys::new();
    let steps = console(
        "1. Note",
        "$ # it's a note\n> printf '<%s>' {v} x#y $# # {v}'\n? 0",
        "",
    );
    let path = journeys.journey("c", "reads", &steps);
    let out = journeys.out("c");
    let summary = journeys.run(&path, &out, &["--var", "v=a  b *"]);
    assert_eq!(summary["verdict"], "pass", "{summary}");
    assert_eq!(stdouts(&out), ["<a  b *><x#y><0>"]);
    for (name, note) in [("q", "# \""), ("a", "# don't")] {
        let heredoc = console(
            "1. Heredoc",
            &format!("$ {note}\n> cat <<EOF\n> {{v}}\n> EOF"),
            "",
        );
        let path = journeys.journey(name, "reads", &heredoc);
        let summary = journeys.run(&path, &journeys.out(name), &["--var", "v=a"]);
        assert_eq!(summary["steps"][0]["verdict"], "blocked", "{summary}");
    }
}
