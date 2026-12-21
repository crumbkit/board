//! Repository lints that clippy cannot express: the source file length cap,
//! the `#[expect]` ratchet, the test-branch ratchet and the Starlark file
//! length cap, whose numbers live in the source module.
//! `bin/lint` runs it as `cargo xtask lint`. It also times Board and
//! profiles it.

mod bench;
mod files;
mod process;
mod profile;
mod report;
mod source;

#[cfg(test)]
mod tests;

use std::path::Path;
use std::process::ExitCode;

use crate::bench::against;
use crate::files::{FilesError, Root};
use crate::report::{Output, Report};

/// The workspace root: this crate's manifest directory sits one level below it.
const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/..");

fn main() -> ExitCode {
    let mut arguments = std::env::args().skip(1);
    let root = Path::new(ROOT);
    let usage = || {
        report::emit(&Output::Usage);
        ExitCode::from(2)
    };
    match arguments.next().as_deref() {
        Some("lint") if arguments.next().is_none() => {
            let linted = lint(root).map(|report| {
                report::emit(&Output::Report(&report));
                report.passed()
            });
            finish(linted, LintError::code)
        }
        Some("bench") => match bench::Options::parse(arguments) {
            Some(options) => finish(bench(root, &options), bench::BenchError::code),
            None => usage(),
        },
        Some("profile") => match profile::Profile::parse(arguments) {
            Some(profile) => finish(
                profile::run(root, &profile).map(|()| true),
                profile::ProfileError::code,
            ),
            None => usage(),
        },
        _ => usage(),
    }
}

/// Exit 0 when `result` passed, else 1, printing the error it failed with.
fn finish<E: std::error::Error>(
    result: Result<bool, E>,
    code: impl Fn(&E) -> &'static str,
) -> ExitCode {
    match result {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            report::emit(&Output::Failure {
                code: code(&error),
                error: &error,
            });
            ExitCode::FAILURE
        }
    }
}

/// Runs every check against the repository at `root`.
fn lint(root: &Path) -> Result<Report, LintError> {
    let root = Root::open(root)?;
    let mut checks: Vec<_> = source::checks(&root, source::MAX_LINES, source::EXPECT_COUNT)?.into();
    checks.push(source::codes::check(&root)?);
    checks.extend(source::branches::checks(
        &root,
        source::MAX_LINES,
        source::branches::TEST_BRANCH_COUNT,
    )?);
    Ok(Report { checks })
}

/// Times the budgeted operations on the board `options` names, or on one
/// generated for the run, or compares them in a release build of this
/// workspace with an older binary, and prints whether they passed.
/// The binaries `--against` compares get this machine's `PATH` and `HOME`.
fn bench(root: &Path, options: &bench::Options) -> Result<bool, bench::BenchError> {
    let docs = std::fs::read_to_string(root.join("docs/architecture/performance/budgets.md"))
        .map_err(bench::BenchError::Write)?;
    if options.hot {
        return hot(&docs, options);
    }
    let budgets = bench::budgets(&docs)?;
    let against = match options.against()? {
        Some((base, runs)) => Some(([base.to_owned(), against::build(root)?], runs)),
        None => None,
    };
    let host = bench::Host {
        path: process::var("PATH").unwrap_or_default(),
        home: process::var("HOME"),
    };
    let generated = tempfile::tempdir().map_err(bench::BenchError::Write)?;
    let mounts = tempfile::tempdir().map_err(bench::BenchError::Write)?;
    let generated_mounted;
    let (board, mounted) = if let Some(board) = &options.board {
        (board.as_path(), None)
    } else {
        bench::generate(generated.path(), options.records, &[], 0)
            .map_err(bench::BenchError::Write)?;
        generated_mounted = bench::generate_mounted(mounts.path(), options.records)
            .map_err(bench::BenchError::Write)?;
        bench::settle();
        (generated.path(), Some(generated_mounted.as_path()))
    };
    let Some((binaries, runs)) = against else {
        let timed = bench::run(board, &budgets, mounted)?;
        report::emit(&Output::Bench(&timed));
        return Ok(timed.iter().all(bench::Timed::passed));
    };
    let (sample, directory) = bench::sample(&bench::warmed(board)?.2)?;
    let rows = against::rows(board, sample.as_str(), directory.as_str(), mounted);
    let compared = against::compare(&binaries, &rows, runs, &host)?;
    report::emit(&Output::Against(&compared));
    Ok(against::passed(&compared))
}

/// Times the hot commands on a generated board with open changes, and
/// prints their rows, or with `--json` the CI run they make. It passes
/// whatever the times.
fn hot(docs: &str, options: &bench::Options) -> Result<bool, bench::BenchError> {
    let budgets = bench::hot::budgets(docs)?;
    let generated = tempfile::tempdir().map_err(bench::BenchError::Write)?;
    let started = jiff::Timestamp::now();
    bench::generate(generated.path(), options.records, &bench::hot::changes(), 0)
        .map_err(bench::BenchError::Write)?;
    bench::hot::enable(generated.path())?;
    bench::settle();
    let rows = bench::hot::run(generated.path(), &budgets)?;
    if options.json {
        let finished = jiff::Timestamp::now();
        let commit = process::var("GITHUB_SHA").map_or_else(
            || "unknown".to_owned(),
            |commit| commit.to_string_lossy().into_owned(),
        );
        let at = |time: jiff::Timestamp| time.round(jiff::Unit::Second).unwrap_or(time).to_string();
        let record = bench::hot::record(
            &rows,
            (&at(started), &at(finished)),
            options.records,
            &commit,
        );
        report::emit(&Output::Json(&record));
    } else {
        report::emit(&Output::Hot(&rows));
    }
    Ok(true)
}

#[derive(Debug, thiserror::Error)]
enum LintError {
    #[error(transparent)]
    Files(#[from] FilesError),
}

impl LintError {
    fn code(&self) -> &'static str {
        match self {
            Self::Files(error) => error.code(),
        }
    }
}
