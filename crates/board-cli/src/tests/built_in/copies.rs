//! A board's own copy of a built-in plugin's code at `/plugins/<name>/`:
//! `board call`, and the short form `board <plugin> <capability>`, run the
//! code built into Board, give what they give without the copy, and warn
//! once that the board holds a copy that did not run.

use super::*;

/// The copy's code: any run of it fails, naming itself, and it does not
/// parse, so a copy that Board ran or parsed would change the result.
const COPY: &str = "fail('THE COPY RAN')\ndef";

/// The warning a call of `plugin` prints beside a copy. It holds no
/// command that runs the copy, whose author may be anyone who can write
/// the board.
fn warning(plugin: &str) -> String {
    format!(
        "warning: board::plugin::customised: the board holds its own copy of the {plugin} plugin's code at /plugins/{plugin}/, and Board ran its built-in code instead; another person may have written the copy, and `git log -- plugins/{plugin}` in the board's folder shows who added it; to stop this warning, remove /plugins/{plugin}/\n"
    )
}

/// The first capability of `manifest` that only reads and takes `{}`.
fn read_only(manifest: &board_plugin::Manifest) -> Option<String> {
    (manifest.capabilities.iter())
        .find(|capability| {
            let reads = (capability.annotations.as_ref()).and_then(|hints| hints.read_only_hint)
                == Some(true);
            reads && capability.input.validate(&json!({})).is_ok()
        })
        .map(|capability| capability.name.as_str().to_owned())
}

/// Every built-in plugin with starlark code, with a copy that would fail
/// if it ran: each read-only capability that takes `{}` gives the same
/// result as without the copy, in both forms of the call, and gains
/// exactly the one warning: on standard error and in `data.warnings`, or in
/// a failure's `fields.stderr`. Plugins with no such
/// capability are named, so a new plugin is not left out silently.
#[test]
fn every_built_in_plugin_runs_its_built_in_code_beside_a_copy_and_warns_once() {
    let mut untested = Vec::new();
    for plugin in board_plugins::BUILT_IN.0 {
        if plugin.starlark().is_none() {
            continue;
        }
        let manifest = plugin.manifest();
        let name = manifest.name.as_str().to_owned();
        let Some(capability) = read_only(&manifest) else {
            untested.push(name);
            continue;
        };
        let fixture = Fixture::enabling(&[&name]);
        let called = format!("{name}.{capability}");
        for arguments in [
            ["--json", "call", &called].as_slice(),
            &["--json", &name, &capability],
        ] {
            let without = fixture.run(arguments);
            fixture
                .write(
                    &format!("plugins/{name}/plugin.json"),
                    &json!({"$type": "board/plugin/v1", "summary": "A copy.", "customises": name})
                        .to_string(),
                )
                .write(&format!("plugins/{name}/main.star"), COPY);
            let with = fixture.run(arguments);
            let shown = format!("{}{}", text(&with.stdout), text(&with.stderr));
            assert!(!shown.contains("THE COPY RAN"), "{arguments:?}: {shown}");
            let line = warning(&name);
            assert!(
                !shown.contains("board plugin run"),
                "{arguments:?}: {shown}"
            );
            let mut document = json(&with);
            // A call lists its warnings in `data.warnings`, and a failure
            // keeps what was printed in `fields.stderr`.
            if let Some(warnings) = document.pointer_mut("/data/warnings") {
                let listed = warnings.as_array_mut().unwrap();
                assert_eq!(
                    listed.pop(),
                    Some(json!(line["warning: ".len()..].trim_end()))
                );
            }
            if let Some(Value::String(printed)) = document.pointer_mut("/fields/stderr") {
                assert!(printed.ends_with(&line), "{printed}");
                printed.truncate(printed.len() - line.len());
            }
            assert_eq!(
                (with.code, document),
                (without.code, json(&without)),
                "{arguments:?}"
            );
            // A failed call in --json prints nothing on stderr; its
            // document holds the warning.
            let printed = if with.code == 0 { line.as_str() } else { "" };
            assert_eq!(
                text(&with.stderr),
                format!("{}{printed}", text(&without.stderr)),
                "{arguments:?}"
            );
            fixture.board.write("plugins", Item::Deleted);
        }
    }
    assert_eq!(
        untested,
        ["boundary", "journeys", "review", "rules", "runs"]
    );
}
