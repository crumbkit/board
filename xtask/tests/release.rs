//! A release's install check runs `board put`, which runs gitleaks from
//! Homebrew's fixed prefix (`board_ops::gitleaks::TRUSTED`), so every job
//! that runs `bin/install-check` installs gitleaks first, and
//! `bin/install-gitleaks` installs a pinned archive to that prefix on every
//! platform a release builds for.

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

/// The platforms of `expected` whose arm in `script`'s case is missing,
/// pins no 64-character sha256, or installs to another directory than the
/// one `expected` names. An arm reads
/// `<system>/<machine>) platform=<archive> sha=<sha256> trusted=<directory> ;;`.
fn platforms_not_pinned_where_trusted(script: &str, expected: &[(&str, &str)]) -> Vec<String> {
    expected
        .iter()
        .filter(|(platform, directory)| {
            let arm = script
                .lines()
                .map(str::trim)
                .find_map(|line| line.strip_prefix(&format!("{platform})")));
            let Some(arm) = arm else { return true };
            let field = |name: &str| {
                arm.split_whitespace()
                    .find_map(|word| word.strip_prefix(&format!("{name}=")))
            };
            let pinned = field("sha").is_some_and(|sha| {
                sha.len() == 64 && sha.bytes().all(|byte| byte.is_ascii_hexdigit())
            });
            let archive = field("platform").is_some_and(|archive| !archive.is_empty());
            !(pinned && archive && field("trusted") == Some(*directory))
        })
        .map(|(platform, _)| (*platform).to_owned())
        .collect()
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
fn a_platform_without_a_pin_or_installed_elsewhere_than_trusted_is_named() {
    let sha = "a".repeat(64);
    let script = format!(
        "case x in\n  \
         Darwin/arm64) platform=darwin_arm64 sha={sha} trusted=/opt/homebrew/bin ;;\n  \
         Linux/x86_64) platform=linux_x64 sha=short trusted=/home/linuxbrew/.linuxbrew/bin ;;\n  \
         Linux/aarch64) platform=linux_arm64 sha={sha} trusted=/opt/homebrew/bin ;;\n\
         esac\n"
    );
    assert_eq!(
        platforms_not_pinned_where_trusted(&script, TRUSTED_DIRECTORIES),
        vec![
            "Darwin/x86_64".to_owned(),
            "Linux/aarch64".to_owned(),
            "Linux/x86_64".to_owned()
        ]
    );
}

#[test]
fn a_platform_pinned_and_installed_where_trusted_is_not_named() {
    let sha = "0123456789abcdef".repeat(4);
    let script = format!(
        "case x in\n  \
         Darwin/arm64) platform=darwin_arm64 sha={sha} trusted=/opt/homebrew/bin ;;\n  \
         Darwin/x86_64) platform=darwin_x64 sha={sha} trusted=/usr/local/bin ;;\n  \
         Linux/aarch64) platform=linux_arm64 sha={sha} trusted=/home/linuxbrew/.linuxbrew/bin ;;\n  \
         Linux/x86_64) platform=linux_x64 sha={sha} trusted=/home/linuxbrew/.linuxbrew/bin ;;\n\
         esac\n"
    );
    assert_eq!(
        platforms_not_pinned_where_trusted(&script, TRUSTED_DIRECTORIES),
        Vec::<String>::new()
    );
}

#[test]
fn install_gitleaks_pins_an_archive_for_every_release_platform_and_installs_it_where_board_trusts()
{
    let script = read("bin/install-gitleaks").unwrap();
    assert_eq!(
        platforms_not_pinned_where_trusted(&script, TRUSTED_DIRECTORIES),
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
