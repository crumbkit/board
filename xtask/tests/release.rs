//! A release's install check runs `board put`, which runs gitleaks from
//! Homebrew's fixed prefix (`board_ops::gitleaks::TRUSTED`), so every job
//! that runs `bin/install-check` installs gitleaks first, and
//! `bin/install-gitleaks` builds gitleaks from a pinned source archive and
//! installs it to that prefix on every platform a release builds for.

use std::path::{Path, PathBuf};

/// The directory `TRUSTED` names for each `uname -s`/`uname -m` pair a
/// release builds on.
const TRUSTED_DIRECTORIES: &[(&str, &str)] = &[
    ("Darwin/arm64", "/opt/homebrew/bin"),
    ("Darwin/x86_64", "/usr/local/bin"),
    ("Linux/aarch64", "/home/linuxbrew/.linuxbrew/bin"),
    ("Linux/x86_64", "/home/linuxbrew/.linuxbrew/bin"),
];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn read(relative: &str) -> std::io::Result<String> {
    std::fs::read_to_string(root().join(relative))
}

/// The names of the jobs in `workflow` that run `bin/install-check` with no
/// earlier step that runs `bin/install-gitleaks`. A job starts at a line
/// indented by two spaces under `jobs:`; comment lines are skipped.
///
/// This reads the workflow's lines and does not parse YAML: it handles the
/// block style the repository's workflows use and would miss a job written
/// in flow style, which none is.
fn jobs_checking_without_gitleaks(workflow: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut in_jobs = false;
    let mut job: Option<(String, bool)> = None;
    for line in workflow.lines() {
        if line.trim_start().starts_with('#') {
            continue;
        }
        if !line.starts_with(' ') && !line.is_empty() {
            in_jobs = line.trim_end() == "jobs:";
            job = None;
            continue;
        }
        if !in_jobs {
            continue;
        }
        let indent = line.len() - line.trim_start().len();
        if indent == 2 && line.trim_end().ends_with(':') {
            job = Some((line.trim().trim_end_matches(':').to_owned(), false));
            continue;
        }
        let Some((name, installed)) = job.as_mut() else {
            continue;
        };
        if line.contains("bin/install-gitleaks") {
            *installed = true;
        } else if line.contains("bin/install-check") && !*installed && !found.contains(name) {
            found.push(name.clone());
        }
    }
    found
}

/// The platforms of `expected` whose arm in `script`'s case is missing or
/// installs to another directory than the one `expected` names. An arm
/// reads `<system>/<machine>) trusted=<directory> ;;`.
fn platforms_not_installed_where_trusted(script: &str, expected: &[(&str, &str)]) -> Vec<String> {
    expected
        .iter()
        .filter(|(platform, directory)| {
            let arm = script
                .lines()
                .map(str::trim)
                .find_map(|line| line.strip_prefix(&format!("{platform})")));
            let Some(arm) = arm else { return true };
            let trusted = arm
                .split_whitespace()
                .find_map(|word| word.strip_prefix("trusted="));
            trusted != Some(*directory)
        })
        .map(|(platform, _)| (*platform).to_owned())
        .collect()
}

/// What `script` lacks of a build of gitleaks from a pinned source: a
/// `source_sha=` line holding a 64-character sha256, a `go build -trimpath`,
/// and no `gore2regex` tag, whose RE2 compiled to WebAssembly makes every
/// gitleaks process start slowly. Comment lines are skipped.
fn source_build_lacks(script: &str) -> Vec<&'static str> {
    let code: Vec<&str> = (script.lines().map(str::trim))
        .filter(|line| !line.starts_with('#'))
        .collect();
    let pinned = code.iter().any(|line| {
        line.strip_prefix("source_sha=")
            .is_some_and(|sha| sha.len() == 64 && sha.bytes().all(|byte| byte.is_ascii_hexdigit()))
    });
    let built = code.iter().any(|line| line.contains("go build -trimpath"));
    let mut lacks = Vec::new();
    if !pinned {
        lacks.push("a source sha256");
    }
    if !built {
        lacks.push("go build -trimpath");
    }
    if code.iter().any(|line| line.contains("gore2regex")) {
        lacks.push("a build without gore2regex");
    }
    lacks
}

#[test]
fn a_job_that_runs_the_install_check_before_installing_gitleaks_is_named() {
    let workflow = "\
jobs:
  install:
    steps:
      - run: bin/install-check dist/board.tar.gz
      - run: bin/install-gitleaks
  other:
    steps:
      - run: bin/install-check dist/board.tar.gz
";
    assert_eq!(
        jobs_checking_without_gitleaks(workflow),
        vec!["install".to_owned(), "other".to_owned()]
    );
}

#[test]
fn a_job_that_installs_gitleaks_before_the_install_check_is_not_named() {
    let workflow = "\
jobs:
  install:
    steps:
      # bin/install-check needs gitleaks.
      - run: bin/install-gitleaks
      - run: bin/install-check dist/board.tar.gz
  build:
    steps:
      - run: cargo build
";
    assert_eq!(
        jobs_checking_without_gitleaks(workflow),
        Vec::<String>::new()
    );
}

#[test]
fn every_release_job_that_runs_the_install_check_installs_gitleaks_first() {
    let workflow = read(".github/workflows/release.yml").unwrap();
    assert!(workflow.contains("bin/install-check"));
    assert_eq!(
        jobs_checking_without_gitleaks(&workflow),
        Vec::<String>::new()
    );
}

#[test]
fn a_platform_missing_or_installed_elsewhere_than_trusted_is_named() {
    let script = "case x in\n  \
         Darwin/arm64) trusted=/opt/homebrew/bin ;;\n  \
         Linux/aarch64) trusted=/opt/homebrew/bin ;;\n  \
         Linux/x86_64) trusted=/home/linuxbrew/.linuxbrew/bin ;;\n\
         esac\n";
    assert_eq!(
        platforms_not_installed_where_trusted(script, TRUSTED_DIRECTORIES),
        vec!["Darwin/x86_64".to_owned(), "Linux/aarch64".to_owned()]
    );
}

#[test]
fn a_platform_installed_where_trusted_is_not_named() {
    let script = "case x in\n  \
         Darwin/arm64) trusted=/opt/homebrew/bin ;;\n  \
         Darwin/x86_64) trusted=/usr/local/bin ;;\n  \
         Linux/aarch64) trusted=/home/linuxbrew/.linuxbrew/bin ;;\n  \
         Linux/x86_64) trusted=/home/linuxbrew/.linuxbrew/bin ;;\n\
         esac\n";
    assert_eq!(
        platforms_not_installed_where_trusted(script, TRUSTED_DIRECTORIES),
        Vec::<String>::new()
    );
}

#[test]
fn a_script_with_a_short_pin_no_trimpath_or_the_gore2regex_tag_is_named() {
    let script = "# Not gore2regex.\nsource_sha=abc\ngo build -tags=gore2regex -o gitleaks .\n";
    assert_eq!(
        source_build_lacks(script),
        vec![
            "a source sha256",
            "go build -trimpath",
            "a build without gore2regex"
        ]
    );
}

#[test]
fn a_script_that_builds_a_pinned_source_with_trimpath_is_not_named() {
    let sha = "0123456789abcdef".repeat(4);
    let script = format!("# Not gore2regex.\nsource_sha={sha}\ngo build -trimpath -o gitleaks .\n");
    assert_eq!(source_build_lacks(&script), Vec::<&str>::new());
}

#[test]
fn install_gitleaks_builds_a_pinned_source_and_installs_it_where_board_trusts_on_every_release_platform()
 {
    let script = read("bin/install-gitleaks").unwrap();
    assert_eq!(source_build_lacks(&script), Vec::<&str>::new());
    assert_eq!(
        platforms_not_installed_where_trusted(&script, TRUSTED_DIRECTORIES),
        Vec::<String>::new()
    );
}

#[test]
fn each_directory_install_gitleaks_uses_is_one_that_board_trusts() {
    let source = read("crates/board-ops/src/gitleaks.rs").unwrap();
    let untrusted: Vec<&str> = TRUSTED_DIRECTORIES
        .iter()
        .map(|(_, directory)| *directory)
        .filter(|directory| {
            !source.contains(&format!(
                "pub const TRUSTED: &str = \"{directory}/gitleaks\";"
            ))
        })
        .collect();
    assert_eq!(untrusted, Vec::<&str>::new());
}

/// The lines of job `id` in `workflow`, comment lines left out: those after
/// the line `  <id>:` under `jobs:` and before the next job.
fn job_lines(workflow: &str, id: &str) -> Vec<String> {
    let start = format!("  {id}:");
    workflow
        .lines()
        .skip_while(|line| line.trim_end() != start)
        .skip(1)
        .take_while(|line| line.is_empty() || line.starts_with("   ") || line.starts_with("  #"))
        .filter(|line| !line.trim_start().starts_with('#') && !line.trim().is_empty())
        .map(str::to_owned)
        .collect()
}

/// The value of the job's own key `key`, from a line indented by four
/// spaces.
fn job_key<'a>(lines: &'a [String], key: &str) -> Option<&'a str> {
    lines
        .iter()
        .find_map(|line| line.strip_prefix(&format!("    {key}:")))
        .map(str::trim)
}

/// What is wrong with `workflow`'s `ci` and `release` jobs. The `release`
/// job needs `ci`, which calls ci.yml in every run but a pull request's, so
/// a tag is released only after ci.yml's `git-floor` shards, which run only
/// outside pull requests, passed on the tagged commit.
fn ci_problems(workflow: &str) -> Vec<String> {
    let mut problems = Vec::new();
    let ci = job_lines(workflow, "ci");
    if job_key(&ci, "if") != Some("github.event_name != 'pull_request'") {
        problems.push("the `ci` job does not run in every run but a pull request's".to_owned());
    }
    if !job_key(&ci, "uses").is_some_and(|uses| uses.ends_with("/.github/workflows/ci.yml")) {
        problems.push("the `ci` job does not call ci.yml".to_owned());
    }
    let release = job_lines(workflow, "release");
    let needs = job_key(&release, "needs").unwrap_or_default();
    let needs: Vec<&str> = needs
        .trim_start_matches('[')
        .trim_end_matches(']')
        .split(',')
        .map(str::trim)
        .collect();
    if !needs.contains(&"ci") {
        problems.push("the `release` job does not need the `ci` job".to_owned());
    }
    problems
}

#[test]
fn the_release_job_needs_the_ci_job_and_ci_runs_on_a_tag_push() {
    let workflow = read(".github/workflows/release.yml").unwrap();
    assert_eq!(ci_problems(&workflow), Vec::<String>::new());
}

#[test]
fn a_release_job_that_does_not_need_ci_is_refused() {
    let written = read(".github/workflows/release.yml").unwrap();
    let workflow = written.replacen(
        "    needs: [version, ci, install]\n",
        "    needs: [version, install]\n",
        1,
    );
    assert_ne!(
        workflow, written,
        "release.yml's `release` job needs no `ci`"
    );
    assert_eq!(
        ci_problems(&workflow),
        vec!["the `release` job does not need the `ci` job".to_owned()]
    );
}

#[test]
fn a_ci_job_skipped_outside_main_is_refused() {
    let written = read(".github/workflows/release.yml").unwrap();
    let workflow = written.replacen(
        "  ci:\n    if: github.event_name != 'pull_request'\n",
        "  ci:\n    if: github.ref == 'refs/heads/main'\n",
        1,
    );
    assert_ne!(
        workflow, written,
        "release.yml's `ci` job has another `if:`"
    );
    assert_eq!(
        ci_problems(&workflow),
        vec!["the `ci` job does not run in every run but a pull request's".to_owned()]
    );
}
