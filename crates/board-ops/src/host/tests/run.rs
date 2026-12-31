//! What `Host` gives every implementor: `run` is `run_hiding` hiding
//! nothing, and `run_hiding` drops only the variables it names.

use std::cell::RefCell;

use super::*;

/// A host whose `run_hiding` records what it was asked to hide and answers
/// without starting anything.
struct Recording {
    settings: Settings,
    hidden: RefCell<Vec<Vec<String>>>,
}

impl Host for Recording {
    fn query(&self, _: &str, _: Limit) -> Result<QueryReport, QueryError> {
        unreachable!("this host runs processes only")
    }

    fn refs(
        &self,
        _: &[LogicalPath],
        _: Absent,
        _: &[String],
    ) -> Result<Vec<Result<RefsReport, RefsError>>, RefsError> {
        unreachable!("this host runs processes only")
    }

    fn get_each(&self, _: &[LogicalPath]) -> Result<Vec<Result<GetReport, ReadError>>, ReadError> {
        unreachable!("this host runs processes only")
    }

    fn put(&self, _: &[Value]) -> Result<PutReport, PutError> {
        unreachable!("this host runs processes only")
    }

    fn call(&self, _: &Target, _: &Value) -> Result<CallReport, Box<Refusal>> {
        unreachable!("this host runs processes only")
    }

    fn settings(&self) -> &Settings {
        &self.settings
    }

    fn run_hiding(&self, _run: &Run<'_>, hidden: &[&str]) -> Result<Exited, ProcessError> {
        let hidden = hidden.iter().map(|name| (*name).to_owned()).collect();
        self.hidden.borrow_mut().push(hidden);
        Ok(Exited {
            code: Some(3),
            stdout: b"answered".to_vec(),
            stderr: Vec::new(),
        })
    }
}

fn settings(variables: &[(&str, &str)]) -> Settings {
    Settings {
        now: UNIX_EPOCH,
        day_start: None,
        utc_offset: 0,
        caller: None,
        environment: Variables(
            (variables.iter())
                .map(|(name, value)| ((*name).to_owned(), OsString::from(value)))
                .collect(),
        ),
    }
}

/// `sh -c <script>`, run in a new empty directory.
pub(super) fn shell(arguments: &[String]) -> Run<'_> {
    Run {
        program: "sh",
        arguments,
        directory: None,
        input: b"",
        deadline: Duration::from_secs(5),
        added: &[],
    }
}

#[test]
fn run_is_run_hiding_with_nothing_hidden_so_an_override_of_run_hiding_serves_both() {
    let host = Recording {
        settings: settings(&[]),
        hidden: RefCell::new(Vec::new()),
    };
    let arguments = ["-c".to_owned(), "exit 0".to_owned()];
    let ran = host.run(&shell(&arguments)).unwrap();
    assert_eq!((ran.code, ran.stdout), (Some(3), b"answered".to_vec()));
    host.run_hiding(&shell(&arguments), &["SECRET"]).unwrap();
    assert_eq!(
        host.hidden.into_inner(),
        [Vec::<String>::new(), vec!["SECRET".to_owned()]]
    );
}

#[cfg(unix)]
#[test]
fn run_hiding_drops_only_the_variables_it_names_and_a_runs_added_variables_replace_those_of_the_same_name()
 {
    let scenario = super::board(&[("fixture", true)], &["fixture"], Holds::Same);
    let mut board = open(&scenario);
    board.build_in(built(vec![hiding()]));
    let set = Plugins {
        environment: Environment {
            path: Some(OsString::from("/usr/bin:/bin")),
            inherited: [("FIXTURE_GIVEN", "given")]
                .into_iter()
                .map(|(name, value)| (OsString::from(name), OsString::from(value)))
                .collect(),
            ..Environment::default()
        },
        ..Plugins::default()
    };
    let output = call_base(&board, &set).unwrap().output;
    assert_eq!(
        (
            &output["all"],
            &output["none"],
            &output["hidden"],
            &output["added"]
        ),
        (
            &json!("given-fixture"),
            &json!("given-fixture"),
            &json!("-fixture"),
            &json!("over-added")
        )
    );
}

/// `fixture` answering with what `sh` prints of `FIXTURE_GIVEN` and
/// `BOARD_PLUGIN` when run, when run hiding `FIXTURE_GIVEN`, and when run
/// adding both.
fn hiding() -> Fixture {
    answering(
        "fixture",
        Box::new(|host| {
            let arguments = [
                "-c".to_owned(),
                "printf '%s' \"$FIXTURE_GIVEN-$BOARD_PLUGIN\"".to_owned(),
            ];
            let printed = |exited: Exited| String::from_utf8(exited.stdout).unwrap();
            Ok(json!({
                "count": 0,
                "all": printed(host.run(&shell(&arguments)).unwrap()),
                "none": printed(host.run_hiding(&shell(&arguments), &[]).unwrap()),
                "hidden": printed(
                    host.run_hiding(&shell(&arguments), &["FIXTURE_GIVEN", "NOT_SET"]).unwrap()
                ),
                "added": printed(host.run(&Run {
                    added: &[("FIXTURE_GIVEN", "over"), ("BOARD_PLUGIN", "added")],
                    ..shell(&arguments)
                }).unwrap()),
            }))
        }),
    )
}

/// The variables a plugin's environment holds show their names in debug
/// output and never their values, which may be secrets.
#[test]
fn debug_output_of_the_variables_names_each_one_and_shows_no_value() {
    let shown = format!(
        "{:?}",
        settings(&[("TOKEN", "s3cret"), ("HOME", "/h")]).environment
    );
    assert_eq!(shown, r#"["TOKEN", "HOME"]"#);
}
