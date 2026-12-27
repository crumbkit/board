//! Each built-in plugin's `board.call` names its target as a constant
//! built-in capability: a string literal such as `"plans.open"`, or a
//! literal prefix such as `"tasks." + capability` inside a helper whose
//! every caller passes a literal. Each name must be a capability that a
//! shipped `plugins/<name>/plugin.json` lists.
//!
//! lint.run is the one exception: it calls the capability a lint record
//! names. Its tests in board-cli's `built_in/lint.rs` show which targets it
//! calls and which it reports as invalid without calling.
#![cfg(test)]

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// The shipped plugin folders.
const PLUGINS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../plugins");

/// The one `board.call` whose target a record chooses: lint.run's call of
/// the capability its lint record names, as (file, target).
const LINT_RUN: (&str, &str) = ("lint/main.star", "body[\"call\"]");

/// A shipped `.star` file: its path under `plugins/`, such as
/// `lint/main.star`, and its text.
struct Star {
    path: String,
    text: String,
}

impl Star {
    /// The plugin whose folder holds the file.
    fn plugin(&self) -> &str {
        self.path.split('/').next().unwrap_or_default()
    }

    /// The 1-based line of byte `at`.
    fn line(&self, at: usize) -> usize {
        self.text[..at].matches('\n').count() + 1
    }
}

/// Every `<plugin>.<capability>` that a shipped manifest under `plugins`
/// lists.
fn capabilities(plugins: &Path) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    for folder in std::fs::read_dir(plugins).unwrap() {
        let manifest = folder.unwrap().path().join("plugin.json");
        let Ok(text) = std::fs::read_to_string(&manifest) else {
            continue;
        };
        let manifest: serde_json::Value = serde_json::from_str(&text).unwrap();
        let plugin = manifest["name"].as_str().unwrap();
        for capability in manifest["capabilities"].as_array().into_iter().flatten() {
            names.insert(format!("{plugin}.{}", capability["name"].as_str().unwrap()));
        }
    }
    names
}

/// Every `.star` file under `plugins`, by path.
fn stars(plugins: &Path) -> Vec<Star> {
    let mut found = Vec::new();
    let mut folders = vec![PathBuf::from(plugins)];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(&folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else if path
                .extension()
                .is_some_and(|extension| extension == "star")
            {
                let relative = path.strip_prefix(plugins).unwrap();
                found.push(Star {
                    path: relative.to_string_lossy().replace('\\', "/"),
                    text: std::fs::read_to_string(&path).unwrap(),
                });
            }
        }
    }
    found.sort_by(|one, other| one.path.cmp(&other.path));
    found
}

/// The first argument, as written, of the call whose `(` ends just
/// before `at`.
fn first_argument(text: &str, at: usize) -> &str {
    let mut depth = 0_usize;
    let mut quote = None;
    for (offset, character) in text[at..].char_indices() {
        match (quote, character) {
            (Some(open), _) if character == open => quote = None,
            (None, '"' | '\'') => quote = Some(character),
            (None, '(' | '[' | '{') => depth += 1,
            (None, ')' | ']' | '}') if depth > 0 => depth -= 1,
            (None, ',' | ')') if depth == 0 => return text[at..at + offset].trim(),
            _ => {}
        }
    }
    text[at..].trim()
}

/// The text of `argument` when it is one string literal.
fn literal(argument: &str) -> Option<&str> {
    let quote = argument
        .chars()
        .next()
        .filter(|quote| matches!(quote, '"' | '\''))?;
    let inner = argument.strip_prefix(quote)?.strip_suffix(quote)?;
    (!inner.contains(quote)).then_some(inner)
}

/// The top-level `def` that holds byte `at`, as its name and parameters.
fn enclosing(text: &str, at: usize) -> Option<(&str, Vec<&str>)> {
    let start = match text[..at].rfind("\ndef ") {
        Some(newline) => newline + "\ndef ".len(),
        None => text.starts_with("def ").then_some("def ".len())?,
    };
    let (name, rest) = text[start..].split_once('(')?;
    let (parameters, _) = rest.split_once(')')?;
    let parameters = (parameters.split(','))
        .map(|parameter| parameter.split('=').next().unwrap_or_default().trim())
        .filter(|parameter| !parameter.is_empty())
        .collect();
    Some((name.trim(), parameters))
}

/// Whether `character` can be part of a Starlark name.
fn word(character: char) -> bool {
    character.is_alphanumeric() || character == '_'
}

/// Each use of the helper `helper` in `plugin`'s files, other than its
/// `def`, that does not call it with a literal first argument, as
/// `<file>:<line>: <reason>`; and each literal it is called with.
fn helper_uses(stars: &[Star], plugin: &str, helper: &str) -> (Vec<String>, Vec<String>) {
    let (mut strays, mut literals) = (Vec::new(), Vec::new());
    for star in stars.iter().filter(|star| star.plugin() == plugin) {
        for (at, _) in star.text.match_indices(helper) {
            let before = star.text[..at].chars().next_back();
            let after = star.text[at + helper.len()..].chars().next();
            if before.is_some_and(|character| word(character) || character == '.')
                || after.is_some_and(word)
            {
                continue;
            }
            if star.text[..at].ends_with("def ") || (before == Some('"') && after == Some('"')) {
                continue;
            }
            let at_line = format!("{}:{}", star.path, star.line(at));
            if after != Some('(') {
                strays.push(format!("{at_line}: {helper} is used other than by a call"));
                continue;
            }
            let argument = first_argument(&star.text, at + helper.len() + 1);
            match literal(argument) {
                Some(text) => literals.push(text.to_owned()),
                None => strays.push(format!("{at_line}: {helper}({argument}, …)")),
            }
        }
    }
    (strays, literals)
}

/// Each `board.call` in `stars` whose target is not a constant name in
/// `capabilities`, as `<file>:<line>: <reason>`, beside lint.run's call
/// when it is gone from where [`LINT_RUN`] says.
fn strays(stars: &[Star], capabilities: &BTreeSet<String>) -> Vec<String> {
    let mut strays = Vec::new();
    let mut lint_run = false;
    for star in stars {
        for (at, call) in star.text.match_indices("board.call(") {
            let at_line = format!("{}:{}", star.path, star.line(at));
            let argument = first_argument(&star.text, at + call.len());
            let names = if let Some(name) = literal(argument) {
                vec![name.to_owned()]
            } else if (star.path.as_str(), argument) == LINT_RUN {
                lint_run = true;
                continue;
            } else if let Some((prefix, parameter)) = argument.split_once('+') {
                let (prefix, parameter) = (literal(prefix.trim()), parameter.trim());
                let helper = enclosing(&star.text, at)
                    .filter(|(_, parameters)| parameters.contains(&parameter));
                let (Some(prefix), Some((helper, _))) = (prefix, helper) else {
                    strays.push(format!("{at_line}: board.call({argument}, …)"));
                    continue;
                };
                let (uses, literals) = helper_uses(stars, star.plugin(), helper);
                strays.extend(uses);
                literals
                    .iter()
                    .map(|text| format!("{prefix}{text}"))
                    .collect()
            } else {
                strays.push(format!("{at_line}: board.call({argument}, …)"));
                continue;
            };
            for name in names {
                if !capabilities.contains(&name) {
                    strays.push(format!("{at_line}: {name} is no built-in capability"));
                }
            }
        }
    }
    if !lint_run {
        strays.push(format!(
            "{}: lint.run's board.call({}, …) is not there",
            LINT_RUN.0, LINT_RUN.1
        ));
    }
    strays.sort();
    strays.dedup();
    strays
}

#[test]
fn every_built_in_board_call_names_a_constant_built_in_capability_except_lint_run() {
    let plugins = Path::new(PLUGINS);
    let stars = stars(plugins);
    assert!(stars.iter().any(|star| star.text.contains("board.call(")));
    assert_eq!(strays(&stars, &capabilities(plugins)), Vec::<String>::new());
}

/// A `.star` file at `path` under `plugins/` that holds `text`, made in the test.
fn star(path: &str, text: &str) -> Star {
    Star {
        path: path.to_owned(),
        text: text.to_owned(),
    }
}

#[test]
fn a_target_that_is_not_a_constant_built_in_name_is_named_and_its_constant_twin_is_not() {
    let capabilities = BTreeSet::from(["a.x".to_owned(), "a.y".to_owned()]);
    let lint = star(
        LINT_RUN.0,
        "def _entry(body):\n    board.call(body[\"call\"], {})\n",
    );
    let constant = star(
        "a/main.star",
        "def run(input):\n    board.call(\"a.x\", {\"k\": (1, 2)})\n\ndef called(name, input):\n    return board.call(\"a.\" + name, input)\n\ndef go(input):\n    called(\"y\", input)\n",
    );
    let loaded = star(
        "a/other.star",
        "load(\"main.star\", \"called\")\n\ndef more(input):\n    called('x', input)\n",
    );
    assert_eq!(
        strays(&[constant, loaded, lint], &capabilities),
        Vec::<String>::new()
    );
    let chosen = star(
        "a/main.star",
        "def run(input):\n    board.call(input[\"call\"], {})\n    board.call(\"b.z\", {})\n    board.call(\"a.\" + input[\"name\"], {})\n\ndef called(name, input):\n    return board.call(\"a.\" + name, input)\n\ndef go(input):\n    called(input[\"name\"], input)\n    called(\"z\", input)\n    use = called\n",
    );
    assert_eq!(
        strays(&[chosen], &capabilities),
        [
            "a/main.star:10: called(input[\"name\"], …)",
            "a/main.star:12: called is used other than by a call",
            "a/main.star:2: board.call(input[\"call\"], …)",
            "a/main.star:3: b.z is no built-in capability",
            "a/main.star:4: board.call(\"a.\" + input[\"name\"], …)",
            "a/main.star:7: a.z is no built-in capability",
            "lint/main.star: lint.run's board.call(body[\"call\"], …) is not there",
        ]
    );
}
