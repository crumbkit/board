//! The lint's report, and the one place this binary prints.

use std::error::Error;
use std::fmt::Write as _;
use std::time::Duration;

use crate::bench::against::{Arm, Compared, Verdict};
use crate::bench::hot::Row;
use crate::bench::{Timed, Took};

/// How many parts a report line names before summarising the rest.
const SHOWN_PARTS: usize = 5;

const USAGE: &str = "usage: cargo xtask lint
       cargo xtask bench [--board <dir>] [--records <n>] [--against <board> [--runs <n>]]
       cargo xtask bench --hot [--records <n>] [--json]
       cargo xtask profile [--save <file>] -- <board arguments>
";

#[derive(Debug)]
pub(crate) struct Report {
    pub(crate) checks: Vec<Check>,
}

impl Report {
    pub(crate) fn passed(&self) -> bool {
        self.checks.iter().all(Check::passed)
    }
}

/// One measured quantity, its limit, and the files it was measured over.
#[derive(Debug)]
pub(crate) struct Check {
    pub(crate) kind: CheckKind,
    pub(crate) limit: Limit,
    pub(crate) used: usize,
    pub(crate) parts: Vec<Part>,
}

impl Check {
    /// A check whose usage is the sum of its parts.
    pub(crate) fn total(kind: CheckKind, limit: Limit, parts: Vec<Part>) -> Self {
        let used = parts.iter().map(|part| part.amount).sum();
        Self::sorted(kind, limit, used, parts)
    }

    /// A check whose usage is its largest part.
    pub(crate) fn largest(kind: CheckKind, limit: Limit, parts: Vec<Part>) -> Self {
        let used = parts.iter().map(|part| part.amount).max().unwrap_or(0);
        Self::sorted(kind, limit, used, parts)
    }

    fn sorted(kind: CheckKind, limit: Limit, used: usize, mut parts: Vec<Part>) -> Self {
        parts.sort_by(|left, right| {
            right
                .amount
                .cmp(&left.amount)
                .then_with(|| left.label.cmp(&right.label))
        });
        Self {
            kind,
            limit,
            used,
            parts,
        }
    }

    /// The check's name.
    pub(crate) fn name(&self) -> &str {
        self.kind.name()
    }

    pub(crate) fn passed(&self) -> bool {
        match self.limit {
            Limit::AtMost(max) => self.used <= max,
            Limit::Exactly(count) => self.used == count,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CheckKind {
    SourceLines,
    Expect,
    CodeLiteral,
    TestBranch,
    StarlarkLines,
}

impl CheckKind {
    fn name(self) -> &'static str {
        match self {
            Self::SourceLines => "source",
            Self::Expect => "expect",
            Self::CodeLiteral => "codes",
            Self::TestBranch => "test-branch",
            Self::StarlarkLines => "starlark-source",
        }
    }

    fn unit(self) -> &'static str {
        match self {
            Self::SourceLines | Self::StarlarkLines => "lines",
            Self::Expect | Self::TestBranch => "attributes",
            Self::CodeLiteral => "literals",
        }
    }

    /// The code a failure of this check carries.
    pub(crate) fn code(self) -> &'static str {
        match self {
            Self::SourceLines => "xtask::source::too_long",
            Self::Expect => "xtask::expect::count_changed",
            Self::CodeLiteral => "xtask::code::literal",
            Self::TestBranch => "xtask::test_branch::count_changed",
            Self::StarlarkLines => "xtask::starlark::too_long",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Limit {
    AtMost(usize),
    Exactly(usize),
}

/// One file's share of a check.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Part {
    pub(crate) label: String,
    pub(crate) amount: usize,
}

impl Part {
    pub(crate) fn new(label: String, amount: usize) -> Self {
        Self { label, amount }
    }
}

pub(crate) enum Output<'a> {
    Report(&'a Report),
    Bench(&'a [Timed]),
    Hot(&'a [Row]),
    Json(&'a serde_json::Value),
    Against(&'a [Compared]),
    Failure {
        code: &'static str,
        error: &'a dyn Error,
    },
    Usage,
}

#[expect(
    clippy::print_stdout,
    clippy::print_stderr,
    reason = "this module is the binary's one printer"
)]
pub(crate) fn emit(output: &Output<'_>) {
    match output {
        Output::Report(report) => print!("{}", render(report)),
        Output::Bench(timed) => print!("{}", render_bench(timed)),
        Output::Hot(rows) => print!("{}", render_hot(rows)),
        Output::Json(value) => println!("{value}"),
        Output::Against(compared) => print!("{}", render_against(compared)),
        Output::Failure { code, error } => eprint!("{}", render_failure(code, *error)),
        Output::Usage => eprint!("{USAGE}"),
    }
}

/// One line per hot row: its outcome, p50 and p90 and its budgets, or
/// the code Board refused it with.
pub(crate) fn render_hot(rows: &[Row]) -> String {
    let mut text = String::new();
    let ms = |duration: Duration| duration.as_secs_f64() * 1_000.0;
    for row in rows {
        let budget = &row.budget;
        let median = budget
            .median
            .map_or_else(|| "-".to_owned(), |median| format!("{:.0} ms", ms(median)));
        let _ = match &row.timed {
            Ok((p50, p90)) => writeln!(
                text,
                "{:<5}  p50 {:>8.1} ms  p90 {:>8.1} ms  budget {:>6.0} ms  median {median:>8}  {}",
                row.outcome(),
                ms(*p50),
                ms(*p90),
                ms(budget.p90),
                budget.command,
            ),
            Err(code) => writeln!(text, "error  {code}  {}", budget.command),
        };
    }
    text
}

/// One line per operation: its median, its budget and their ratio, or why
/// it was skipped.
pub(crate) fn render_bench(timed: &[Timed]) -> String {
    let mut text = String::new();
    for operation in timed {
        let median = match &operation.took {
            Took::Median(median) => median,
            Took::Skipped(reason) => {
                let _ = writeln!(text, "skip  {reason}  {}", operation.operation);
                continue;
            }
        };
        let status = if operation.passed() { "pass" } else { "FAIL" };
        let budget = operation.budget;
        let _ = writeln!(
            text,
            "{status}  {median:>8.1} ms  budget {millis:>6} ms  {ratio:>4.1}x  {name}",
            median = median.as_secs_f64() * 1_000.0,
            millis = budget.as_millis(),
            ratio = median.as_secs_f64() / budget.as_secs_f64(),
            name = operation.operation,
        );
    }
    text
}

/// One line per row: its verdict, each arm's median, the median round's
/// change and the rounds new was slower in.
pub(crate) fn render_against(compared: &[Compared]) -> String {
    let mut text = String::new();
    for row in compared {
        let verdict = match row.verdict {
            Verdict::Failed(arm, exit) => {
                let (status, arm) = match arm {
                    Arm::Base => ("skip", "base"),
                    Arm::New => ("FAIL", "new"),
                };
                let _ = writeln!(
                    text,
                    "{status:<6}  {arm} failed (exit {exit})  {}",
                    row.name
                );
                continue;
            }
            Verdict::Slower => "SLOWER",
            Verdict::Faster => "faster",
            Verdict::Same => "same",
        };
        let millis = |time: Duration| time.as_secs_f64() * 1_000.0;
        let _ = writeln!(
            text,
            "{verdict:<6}  base {:>8.1} ms  new {:>8.1} ms  {:>+6.1}%  {}/{} rounds slower  {}",
            millis(row.base),
            millis(row.new),
            row.delta * 100.0,
            row.slower,
            row.rounds,
            row.name,
        );
    }
    text
}

pub(crate) fn render(report: &Report) -> String {
    let mut text = String::new();
    let width = report
        .checks
        .iter()
        .map(|check| check.name().len())
        .max()
        .unwrap_or(0);
    for check in &report.checks {
        let status = if check.passed() { "pass" } else { "FAIL" };
        let limit = match check.limit {
            Limit::AtMost(max) => format!("/ {max}"),
            Limit::Exactly(count) => format!("= {count}"),
        };
        let _ = writeln!(
            text,
            "{status}  {name:<width$} {used:>6} {limit:<7} {unit:<10}  {parts}",
            name = check.name(),
            used = check.used,
            unit = check.kind.unit(),
            parts = summarise(check),
        );
        if !check.passed() {
            let _ = writeln!(text, "      {}: {}", check.kind.code(), advice(check));
        }
    }
    text
}

fn summarise(check: &Check) -> String {
    let parts = &check.parts;
    let mut shown: Vec<String> = parts
        .iter()
        .take(SHOWN_PARTS)
        .map(|part| format!("{} {}", part.label, part.amount))
        .collect();
    if parts.len() > SHOWN_PARTS {
        shown.push(format!("and {} more", parts.len() - SHOWN_PARTS));
    }
    shown.join(", ")
}

fn advice(check: &Check) -> String {
    match (check.kind, check.limit) {
        (CheckKind::Expect, Limit::Exactly(count)) if check.used > count => format!(
            "set EXPECT_COUNT = {} in xtask/src/source.rs in the same change, and give each new #[expect] its reason",
            check.used
        ),
        (CheckKind::Expect, _) => format!(
            "lower EXPECT_COUNT to {} in xtask/src/source.rs",
            check.used
        ),
        (CheckKind::SourceLines | CheckKind::StarlarkLines, _) => {
            "split the files above".to_owned()
        }
        (CheckKind::TestBranch, Limit::Exactly(count)) if check.used > count => {
            "move each #[cfg(test)] out of the production bodies above, into a test module, a parameter or a seam defined in column 0 (STANDARDS.md 8)".to_owned()
        }
        (CheckKind::TestBranch, _) => format!(
            "lower TEST_BRANCH_COUNT to {} in xtask/src/source/branches.rs",
            check.used
        ),
        (CheckKind::CodeLiteral, _) => {
            "name the board_model::Code variant in place of each code literal in the files above; crates/board-model/src/code.rs spells every code".to_owned()
        }
    }
}

pub(crate) fn render_failure(code: &str, error: &dyn Error) -> String {
    let mut text = format!("error: {code}: {error}");
    let mut source = error.source();
    while let Some(cause) = source {
        let _ = write!(text, ": {cause}");
        source = cause.source();
    }
    text.push('\n');
    text
}

#[cfg(test)]
mod tests;
