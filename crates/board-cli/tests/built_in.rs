//! Built-in plugin integration tests plus pure in-process CLI tests, run
//! in-process in one binary.
#![cfg_attr(test, allow(clippy::disallowed_methods, reason = "BASE-5: test code"))]

#[cfg(test)]
#[path = "built_in/support.rs"]
mod built_in_common;

#[cfg(test)]
#[path = "."]
mod tests {
    mod built_in {
        use crate::built_in_common::*;

        mod artifacts;
        mod autosync;
        mod boundary;
        mod build_commit;
        mod copies;
        mod evals;
        mod first_class_plugins;
        mod first_class_plugins_edge;
        mod handoff;
        mod init;
        mod journeys;
        mod lint;
        mod loops;
        mod mounted_plugin_packs;
        mod not_enabled;
        mod plans;
        mod projects;
        mod prompts;
        mod review;
        mod rules;
        mod runs;
        mod tasks;
        mod workflow;

        /// Board no longer ships the map, service-map, places, schedules,
        /// foreign, ask and lead plugins, so no build has them built in and
        /// no skill of theirs ships; a plugin Board still ships, such as
        /// tasks, is built in.
        #[test]
        fn no_build_has_the_removed_plugins_and_one_still_shipped_is_built_in() {
            let names: Vec<String> = (board_ops::BUILT_IN.0.iter())
                .map(|plugin| plugin.manifest().name.as_str().to_owned())
                .collect();
            for removed in [
                "map",
                "service-map",
                "places",
                "schedules",
                "foreign",
                "ask",
                "lead",
            ] {
                assert!(
                    !names.iter().any(|name| name == removed),
                    "{removed} is built in"
                );
                let skill =
                    Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../plugins/{removed}"));
                assert!(!skill.exists(), "{} ships", skill.display());
            }
            assert!(names.iter().any(|name| name == "tasks"), "{names:?}");
        }

        /// MCP's defaults make a capability destructive, not idempotent and
        /// open-world unless it says otherwise, so every built-in capability
        /// states whether it only reads, whether it may overwrite what is
        /// there, whether a repeat changes nothing more, and whether it
        /// reaches beyond the boards and the checkout.
        #[test]
        fn every_built_in_capability_states_all_four_effect_hints() {
            let unstated: Vec<String> = (board_ops::BUILT_IN.0.iter())
                .map(|plugin| plugin.manifest())
                .flat_map(|manifest| {
                    (manifest.capabilities.into_iter())
                        .filter(|capability| {
                            capability.annotations.as_ref().is_none_or(|hints| {
                                [
                                    hints.read_only_hint,
                                    hints.destructive_hint,
                                    hints.idempotent_hint,
                                    hints.open_world_hint,
                                ]
                                .contains(&None)
                            })
                        })
                        .map(move |capability| format!("{}.{}", manifest.name, capability.name))
                })
                .collect();
            assert_eq!(unstated, Vec::<String>::new());
        }

        /// A board that enables plans, holding an open question under
        /// `projects/a` and another under `projects/b`.
        fn questions() -> Scenario {
            let board = Scenario::new();
            let config = r#"{"$type": "board/config/v1", "commit_on_put": false}"#;
            board.write(".board/board.json", Item::File(config));
            let (output, _) = built_in(board.workdir(), None, &["plugin", "enable", "plans"]);
            assert_eq!(output.code, 0, "{}", text(&output.stderr));
            for project in ["a", "b"] {
                let question = json!({
                    "$type": "plans/question/v1",
                    "question": "Which way?",
                    "by": {"session": "local_0a1b"},
                    "asked": "2026-10-01T09:00:00Z",
                    "status": "open",
                });
                let path = format!("projects/{project}/questions/q.json");
                board.write(&path, Item::File(&question.to_string()));
            }
            board
        }

        #[test]
        fn call_plans_open_reads_its_context_flag_from_the_current_directory_and_starts_no_process()
        {
            let board = questions();
            let projects = board.workdir().join("projects");
            for (path, expected) in [
                ("a", "/projects/a/questions/q"),
                ("b", "/projects/b/questions/q"),
            ] {
                let arguments = ["--json", "call", "plans.open", "--context", path];
                let (output, _) = built_in(&projects, None, &arguments);
                assert_eq!(output.code, 0, "{}", text(&output.stdout));
                let questions = &json(&output)["data"]["output"]["questions"];
                assert_eq!(questions.as_array().unwrap().len(), 1, "{questions}");
                assert_eq!(questions[0]["path"], expected);
            }
        }

        /// A question of plans in `status`, as its schema admits it.
        fn question(status: &str) -> String {
            let question = json!({
                "$type": "plans/question/v1",
                "question": "Which way?",
                "by": {"session": "local_0a1b"},
                "asked": "2026-10-01T09:00:00Z",
                "status": status,
            });
            question.to_string()
        }

        #[test]
        fn call_plans_open_answers_from_a_warm_index_as_from_a_cold_one_after_the_mount_moves() {
            let board = questions();
            let library = Scenario::new();
            let first = library.commit(&[("questions/l.json", &question("open"))]);
            let second = library.commit(&[("notes.md", "No questions.")]);
            let mount = |commit| {
                let repo = library.path();
                let mount = json!({"$type": "board/mount/v1", "repo": repo, "follow": "main", "commit": commit});
                mount.to_string()
            };
            board.write("vendor.json", Item::File(&mount(first.to_string())));
            let cache = tempfile::tempdir().unwrap();
            let answer = |cache: Option<&Path>| {
                let arguments = ["--json", "call", "plans.open", "--limit", "20"];
                let (output, _) = cached(board.workdir(), None, cache, &arguments);
                assert_eq!(output.code, 0, "{}", text(&output.stdout));
                json(&output)["data"]["output"].clone()
            };
            let before = answer(Some(cache.path()));
            board
                .write("vendor.json", Item::File(&mount(second.to_string())))
                .write("projects/c/questions/q.json", Item::File(&question("open")))
                .write("projects/a/questions/q.json", Item::Deleted);
            let warm = answer(Some(cache.path()));
            assert_ne!(warm, before, "the change is seen");
            assert_eq!(warm, answer(None));
        }

        #[test]
        fn call_plans_open_help_lists_its_input_as_flags() {
            let board = questions();
            let (output, _) = built_in(board.workdir(), None, &["call", "plans.open", "--help"]);
            assert_eq!(output.code, 0, "{}", text(&output.stderr));
            let help = text(&output.stdout);
            for flag in [
                "--context",
                "--limit",
                "The questions of a context whose status is open",
            ] {
                assert!(help.contains(flag), "{flag}: {help}");
            }
        }

        #[test]
        fn call_plans_answer_help_lists_its_input_as_flags() {
            let board = questions();
            let (output, _) = built_in(board.workdir(), None, &["call", "plans.answer", "--help"]);
            assert_eq!(output.code, 0, "{}", text(&output.stderr));
            let help = text(&output.stdout);
            for flag in [
                "--path",
                "--option",
                "--words",
                "--session",
                "--program",
                "--person",
                "--written_by",
                "Record the owner's answer to an open question",
            ] {
                assert!(help.contains(flag), "{flag}: {help}");
            }
        }

        /// An eval about gix in `status`, as its schema admits it.
        fn eval(status: &str) -> String {
            let eval = json!({
                "$type": "evals/eval/v1",
                "question": "Is gix faster?",
                "subjects": ["GitoxideLabs/gitoxide"],
                "status": status,
            });
            eval.to_string()
        }

        /// A board that enables evals, holding a planned eval at `/evals/a`.
        fn evals() -> Scenario {
            let board = Scenario::new();
            let config = r#"{"$type": "board/config/v1", "commit_on_put": false}"#;
            board.write(".board/board.json", Item::File(config));
            let (output, _) = built_in(board.workdir(), None, &["plugin", "enable", "evals"]);
            assert_eq!(output.code, 0, "{}", text(&output.stderr));
            board.write("evals/a.json", Item::File(&eval("planned")));
            board
        }

        #[test]
        fn call_evals_about_and_open_answer_from_a_warm_index_as_from_a_cold_one_after_evals_change()
         {
            let board = evals();
            let cache = tempfile::tempdir().unwrap();
            let answer = |cache: Option<&Path>, arguments: &[&str]| {
                let (output, _) = cached(board.workdir(), None, cache, arguments);
                assert_eq!(output.code, 0, "{}", text(&output.stdout));
                json(&output)["data"]["output"].clone()
            };
            let calls: [&[&str]; 2] = [
                &[
                    "--json",
                    "call",
                    "evals.about",
                    "--subject",
                    "GITOXIDELABS/GITOXIDE",
                ],
                &["--json", "call", "evals.open"],
            ];
            let before = calls.map(|arguments| answer(Some(cache.path()), arguments));
            board
                .write("evals/a.json", Item::File(&eval("abandoned")))
                .write("evals/b.json", Item::File(&eval("running")));
            for (arguments, before) in calls.iter().zip(before) {
                let warm = answer(Some(cache.path()), arguments);
                assert_ne!(warm, before, "the change is seen");
                assert_eq!(warm, answer(None, arguments));
            }
        }

        #[test]
        fn call_evals_about_help_lists_its_input_as_flags() {
            let board = evals();
            let (output, _) = built_in(board.workdir(), None, &["call", "evals.about", "--help"]);
            assert_eq!(output.code, 0, "{}", text(&output.stderr));
            let help = text(&output.stdout);
            for flag in ["--limit", "--mount", "--subject", "whatever their status"] {
                assert!(help.contains(flag), "{flag}: {help}");
            }
        }

        /// A rule at `/rules/docs` on `docs/*.md` that says `requirement`.
        fn docs_rule(requirement: &str) -> String {
            let rule = json!({
                "$type": "rules/rule/v2",
                "requirement": requirement,
                "purpose": "A test.",
                "paths": ["docs/*.md"],
            });
            rule.to_string()
        }

        /// The rules plugin's former name, as a board that has not migrated
        /// calls it.
        #[test]
        fn call_controls_for_path_answers_from_a_warm_index_as_from_a_cold_one_after_a_rule_changes()
         {
            let board = Scenario::new();
            let config = r#"{"$type": "board/config/v1", "commit_on_put": false}"#;
            board.write(".board/board.json", Item::File(config));
            let (output, _) = built_in(board.workdir(), None, &["plugin", "enable", "controls"]);
            assert_eq!(output.code, 0, "{}", text(&output.stderr));
            board
                .write("docs/a.md", Item::File("one two three"))
                .write("rules/docs.json", Item::File(&docs_rule("Short docs.")));
            let (cache, home) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
            let answer = |cache: Option<&Path>| {
                let arguments = [
                    "--json",
                    "call",
                    "controls.for-path",
                    "--path",
                    "/docs/a.md",
                ];
                let environment = running_board(environment(PATH, &[]), home.path());
                let (output, _) =
                    ran_in(board.workdir(), None, cache, environment, &arguments, b"");
                assert_eq!(output.code, 0, "{}", text(&output.stdout));
                json(&output)["data"]["output"].clone()
            };
            let before = answer(Some(cache.path()));
            assert_eq!(before["rules"][0]["requirement"], "Short docs.");
            board.write("rules/docs.json", Item::File(&docs_rule("Shorter docs.")));
            let warm = answer(Some(cache.path()));
            assert_ne!(warm, before, "the change is seen");
            assert_eq!(warm["rules"][0]["requirement"], "Shorter docs.");
            assert_eq!(warm, answer(None));
        }

        /// A full run of a clean revision of `/suites/a`, started on day `day`
        /// of October 2026, whose `wall_s` is `wall_s`.
        fn suite_run(day: u8, wall_s: f64) -> String {
            let run = json!({
                "$type": "runs/run/v1",
                "suite": "/suites/a",
                "by": "claude",
                "started": format!("2026-10-0{day}T09:00:00Z"),
                "scope": "full",
                "dirty": false,
                "results": [],
                "measures": {"wall_s": wall_s},
            });
            run.to_string()
        }

        #[test]
        fn call_runs_latest_and_trend_answer_from_a_warm_index_as_from_a_cold_one_after_a_run_lands()
         {
            let board = Scenario::new();
            let config = r#"{"$type": "board/config/v1", "commit_on_put": false}"#;
            board.write(".board/board.json", Item::File(config));
            let (output, _) = built_in(board.workdir(), None, &["plugin", "enable", "runs"]);
            assert_eq!(output.code, 0, "{}", text(&output.stderr));
            let suite = r#"{"$type": "runs/suite/v1", "subjects": ["board"], "method": "Run it."}"#;
            board
                .write("suites/a.json", Item::File(suite))
                .write("suites/a/runs/1.json", Item::File(&suite_run(1, 50.0)));
            let cache = tempfile::tempdir().unwrap();
            let answer = |cache: Option<&Path>, arguments: &[&str]| {
                let (output, _) = cached(board.workdir(), None, cache, arguments);
                assert_eq!(output.code, 0, "{}", text(&output.stdout));
                let mut output = json(&output)["data"]["output"].clone();
                // The age runs with the clock, so a later call may give a larger one.
                if let Some(run) = output.get_mut("run").and_then(Value::as_object_mut) {
                    run.remove("age_s");
                }
                output
            };
            let calls: [&[&str]; 2] = [
                &["--json", "call", "runs.latest", "--suite", "/suites/a"],
                &[
                    "--json",
                    "call",
                    "runs.trend",
                    "--suite",
                    "/suites/a",
                    "--measure",
                    "wall_s",
                ],
            ];
            let before = calls.map(|arguments| answer(Some(cache.path()), arguments));
            board.write("suites/a/runs/2.json", Item::File(&suite_run(2, 42.5)));
            for (arguments, before) in calls.iter().zip(before) {
                let warm = answer(Some(cache.path()), arguments);
                assert_ne!(warm, before, "the change is seen");
                assert_eq!(warm, answer(None, arguments));
            }
        }

        /// A board that enables `plans` through `board plugin enable` when
        /// `enabled`.
        fn planning(enabled: bool) -> Scenario {
            let board = Scenario::new();
            let config = json!({"$type": "board/config/v1", "plugins": []}).to_string();
            board.write(".board/board.json", Item::File(&config));
            board.write(
                ".git/config",
                Item::Appended("[user]\n\tname = T\n\temail = t@example.com\n"),
            );
            if enabled {
                let (output, _) = built_in(board.workdir(), None, &["plugin", "enable", "plans"]);
                assert_eq!(output.code, 0, "{}", text(&output.stderr));
            }
            board
        }

        #[test]
        fn a_built_in_plugins_name_the_board_does_not_enable_reports_what_board_call_does() {
            for (enabled, expected) in [(false, 1), (true, 0)] {
                let board = planning(enabled);
                let (short, _) = built_in(board.workdir(), None, &["--json", "plans", "open"]);
                let (call, _) = built_in(board.workdir(), None, &["--json", "call", "plans.open"]);
                assert_eq!(short.code, expected, "{enabled}: {}", text(&short.stdout));
                assert_eq!(short.code, call.code, "{enabled}");
                assert_eq!(text(&short.stdout), text(&call.stdout), "{enabled}");
                if expected == 1 {
                    assert_eq!(json(&short)["code"], "board::plugin::not_enabled");
                }
            }
        }

        #[test]
        fn a_built_in_plugins_name_outside_any_board_reports_that_no_board_is_there() {
            let outside = tempfile::tempdir().unwrap();
            let board = planning(true);
            for (directory, expected) in [(outside.path(), 1), (board.workdir(), 0)] {
                let (short, _) = built_in(directory, None, &["--json", "plans", "open"]);
                assert_eq!(
                    short.code,
                    expected,
                    "{directory:?}: {}",
                    text(&short.stdout)
                );
                if expected == 1 {
                    assert_eq!(json(&short)["code"], "board::config::not_found");
                }
            }
        }

        #[test]
        fn a_built_in_plugins_help_outside_any_board_lists_its_capabilities_and_says_no_board_opens()
         {
            let outside = tempfile::tempdir().unwrap();
            let line = "No board opens here; run this inside a board that enables tasks, or add --personal.";
            for arguments in [
                &["tasks", "--help"][..],
                &["tasks", "-h"],
                &["help", "tasks"],
            ] {
                let (output, _) = built_in(outside.path(), None, arguments);
                assert_eq!(output.code, 0, "{arguments:?}: {}", text(&output.stderr));
                let help = text(&output.stdout);
                let capabilities: Vec<&str> = (help.lines())
                    .filter_map(|line| line.split_whitespace().next())
                    .collect();
                assert!(capabilities.contains(&"add"), "{arguments:?}: {help}");
                assert!(capabilities.contains(&"tree"), "{arguments:?}: {help}");
                assert!(help.contains(line), "{arguments:?}: {help}");
            }
            let (output, _) = built_in(outside.path(), None, &["--json", "nosuch", "--help"]);
            assert_eq!(output.code, 2, "{}", text(&output.stdout));
            assert_eq!(json(&output)["code"], "board::cli::usage");
            let (root, _) = built_in(outside.path(), None, &["--help"]);
            assert!(
                !text(&root.stdout).contains("Plugins:"),
                "{}",
                text(&root.stdout)
            );
        }

        #[test]
        fn a_built_in_plugins_help_in_a_board_that_enables_it_does_not_say_no_board_opens() {
            let board = planning(true);
            let (output, _) = built_in(board.workdir(), None, &["plans", "--help"]);
            assert_eq!(output.code, 0, "{}", text(&output.stderr));
            assert!(!text(&output.stdout).contains("No board opens here"));
        }

        #[test]
        fn a_built_in_plugins_help_in_a_board_whose_config_is_invalid_is_refused_as_before() {
            let board = Scenario::new();
            board.write(".board/board.json", Item::File("{not json"));
            let (output, _) = built_in(board.workdir(), None, &["--json", "tasks", "--help"]);
            assert_eq!(output.code, 2, "{}", text(&output.stdout));
            assert_eq!(json(&output)["code"], "board::cli::usage");
            assert!(!text(&output.stdout).contains("No board opens here"));
        }

        /// Runs `board` with the binary's built-in plugins in a directory
        /// outside any board, with a known boards file naming as the personal
        /// board a repository that holds no board.
        fn personal_without_a_board(arguments: &[&str]) -> Output {
            let (outside, personal, xdg) = (
                tempfile::tempdir().unwrap(),
                Scenario::new(),
                Scenario::new(),
            );
            let known = json!({"personal": personal.workdir()}).to_string();
            xdg.write("board/config.json", Item::File(&known));
            let context = Context {
                start: outside.path().to_path_buf(),
                home: None,
                cache: None,
                plugins: None,
                boards: Some(xdg.workdir().join("board/config.json")),
                environment: board_plugin::Environment::default(),
                terminal: false,
                shows_person: false,
                built_in: board_ops::BUILT_IN,
            };
            let arguments = std::iter::once(BINARY_NAME)
                .chain(arguments.iter().copied())
                .map(OsString::from);
            run(arguments, &context, &mut &b""[..], &mut Ran::default())
        }

        /// `--personal` naming a repository that holds no board is refused
        /// before any board opens, with the known boards file's own advice, so
        /// neither the help nor the listing tells the person to add the
        /// `--personal` they gave.
        #[test]
        fn with_personal_naming_no_board_the_refusal_does_not_say_to_add_personal() {
            let help = personal_without_a_board(&["--json", "--personal", "tasks", "--help"]);
            assert_eq!(help.code, 2, "{}", text(&help.stdout));
            assert_eq!(json(&help)["code"], "board::cli::usage");
            let listed = personal_without_a_board(&["--json", "--personal", "plugin", "list"]);
            assert_eq!(listed.code, 1, "{}", text(&listed.stdout));
            assert_eq!(json(&listed)["code"], "board::config::not_found");
            for output in [&help, &listed] {
                let printed = format!("{}{}", text(&output.stdout), text(&output.stderr));
                assert!(!printed.contains("add --personal"), "{printed}");
                assert!(
                    !printed.contains("board --personal plugin list"),
                    "{printed}"
                );
            }
            let hint = json(&listed)["recovery"]["text"].to_string();
            assert!(hint.contains("config.json"), "{hint}");
        }

        /// Each shipped `plugins/<name>/plugin.json` of this repository, by
        /// its path in a board.
        fn shipped_manifests() -> Vec<(String, String)> {
            let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins");
            let mut manifests: Vec<(String, String)> = (std::fs::read_dir(folder).unwrap())
                .map(|entry| entry.unwrap().path().join("plugin.json"))
                .filter(|path| path.is_file())
                .map(|path| {
                    let name = path.parent().unwrap().file_name().unwrap();
                    let at = format!("plugins/{}/plugin.json", name.to_str().unwrap());
                    (at, std::fs::read_to_string(path).unwrap())
                })
                .collect();
            manifests.sort();
            manifests
        }

        #[test]
        fn check_and_put_admit_every_shipped_plugin_manifest_with_the_plugins_built_in() {
            let manifests = shipped_manifests();
            assert!(manifests.len() > 5, "{manifests:?}");
            let held = board();
            for (at, bytes) in &manifests {
                held.write(at, Item::File(bytes));
            }
            let arguments = ["--json", "check", "--healthy", "--all"];
            let (checked, _) = built_in(held.workdir(), None, &arguments);
            let report = json(&checked);
            for (at, _) in &manifests {
                let entry = (report["data"].as_array().unwrap().iter())
                    .find(|entry| entry["path"] == at.as_str())
                    .unwrap_or_else(|| panic!("{at} is not checked: {report}"));
                assert_eq!(entry["code"], Value::Null, "{entry}");
            }
            let written = committing();
            for (at, bytes) in &manifests {
                let logical = format!("/{}", at.trim_end_matches(".json"));
                let arguments = ["--json", "put", &logical];
                let (output, _) = cached_with(
                    written.workdir(),
                    None,
                    None,
                    PATH,
                    &[],
                    &arguments,
                    bytes.as_bytes(),
                );
                assert_eq!(output.code, 0, "{at}: {}", text(&output.stdout));
                let warned = text(&output.stderr);
                assert!(!warned.contains("bad_manifest"), "{at}: {warned}");
            }
        }
    }
}
