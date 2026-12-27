//! Each built-in plugin's `board.call` names its target as a constant
//! built-in capability: a string literal such as `"plans.open"`, or a
//! literal prefix such as `"tasks." + capability` inside a helper whose
//! every caller passes a literal for that parameter. Each name must be a
//! capability that a shipped `plugins/<name>/plugin.json` lists. Comments
//! and triple-quoted strings are not code, so a `board.call` in them is no
//! call.
//!
//! lint.run is the one exception: it calls the capability a lint record
//! names. Its tests in board-cli's `built_in/lint.rs` show which targets it
//! calls and which it reports as invalid without calling:
//! `run_calls_no_capability_that_may_write_nor_itself_and_runs_its_read_only_twin`,
//! `lint_run_refuses_a_lint_whose_capability_runs_a_program` and
//! `run_reports_each_lint_that_could_not_run_first_and_still_runs_the_others`.
#![cfg(test)]

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// The shipped plugin folders.
const PLUGINS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../plugins");

/// The one `board.call` whose target a record chooses: lint.run's call of
/// the capability its lint record names, as (file, target).
const LINT_RUN: (&str, &str) = ("lint/main.star", "body[\"call\"]");

/// A shipped `.star` file: its path under `plugins/`, such as
/// `lint/main.star`, and its code as [`code`] leaves it.
struct Star {
    path: String,
    text: String,
}

impl Star {
    /// The file at `path` under `plugins/` whose text is `text`.
    fn new(path: &str, text: &str) -> Self {
        Self {
            path: path.to_owned(),
            text: code(text),
        }
    }

    /// The plugin whose folder holds the file.
    fn plugin(&self) -> &str {
        self.path.split('/').next().unwrap_or_default()
    }

    /// `<file>:<line>` of byte `at`, with a 1-based line.
    fn at(&self, at: usize) -> String {
        let line = self.text[..at].matches('\n').count() + 1;
        format!("{}:{line}", self.path)
    }
}

/// `text` with each comment and the inside of each triple-quoted string
/// turned to spaces, so that only code is left and every byte keeps its
/// offset and its line.
fn code(text: &str) -> String {
    let mut kept = String::with_capacity(text.len());
    let (mut quote, mut comment, mut rest) = (None::<&str>, false, text);
    while let Some(character) = rest.chars().next() {
        let mut take = character.len_utf8();
        let blank = match quote {
            _ if character == '\n' => {
                comment = false;
                false
            }
            _ if comment => true,
            None if character == '#' => {
                comment = true;
                true
            }
            None => {
                let triple = ["\"\"\"", "'''"]
                    .into_iter()
                    .find(|triple| rest.starts_with(triple));
                if let Some(triple) = triple {
                    take = triple.len();
                    quote = Some(triple);
                } else if matches!(character, '"' | '\'') {
                    quote = Some(&rest[..1]);
                }
                false
            }
            Some(open) if rest.starts_with(open) => {
                take = open.len();
                quote = None;
                false
            }
            Some(open) => {
                if character == '\\' {
                    take += rest[1..].chars().next().map_or(0, char::len_utf8);
                }
                open.len() == 3
            }
        };
        for kept_character in rest[..take].chars() {
            if blank && kept_character != '\n' {
                kept.extend(std::iter::repeat_n(' ', kept_character.len_utf8()));
            } else {
                kept.push(kept_character);
            }
        }
        rest = &rest[take..];
    }
    kept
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
                found.push(Star::new(
                    &relative.to_string_lossy().replace('\\', "/"),
                    &std::fs::read_to_string(&path).unwrap(),
                ));
            }
        }
    }
    found.sort_by(|one, other| one.path.cmp(&other.path));
    found
}

/// The arguments, as written, of the call whose `(` ends just before `at`.
fn arguments(text: &str, at: usize) -> Vec<&str> {
    let (mut found, mut start, mut depth) = (Vec::new(), at, 0_usize);
    let (mut quote, mut escaped) = (None, false);
    for (offset, character) in text[at..].char_indices() {
        let here = at + offset;
        match (quote, character) {
            (Some(_), _) if escaped => escaped = false,
            (Some(_), '\\') => escaped = true,
            (Some(open), _) if character == open => quote = None,
            (None, '"' | '\'') => quote = Some(character),
            (None, '(' | '[' | '{') => depth += 1,
            (None, ')' | ']' | '}') if depth > 0 => depth -= 1,
            (None, ',' | ')') if depth == 0 => {
                found.push(text[start..here].trim());
                if character == ')' {
                    return found;
                }
                start = here + 1;
            }
            _ => {}
        }
    }
    found.push(text[start..].trim());
    found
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

/// A top-level `def`: its name, its parameters, and its body from the end
/// of its signature up to the next top-level `def`, from byte `start`.
struct Def<'a> {
    name: &'a str,
    parameters: Vec<&'a str>,
    start: usize,
    body: &'a str,
}

/// The top-level `def` that holds byte `at`.
fn enclosing(text: &str, at: usize) -> Option<Def<'_>> {
    let start = match text[..at].rfind("\ndef ") {
        Some(newline) => newline + "\ndef ".len(),
        None => text.starts_with("def ").then_some("def ".len())?,
    };
    let end = text[start..]
        .find("\ndef ")
        .map_or(text.len(), |next| start + next);
    let (name, rest) = text[start..end].split_once('(')?;
    let (parameters, _) = rest.split_once(')')?;
    let body = start + name.len() + "(".len() + parameters.len() + ")".len();
    let parameters = (parameters.split(','))
        .map(|parameter| parameter.split('=').next().unwrap_or_default().trim())
        .filter(|parameter| !parameter.is_empty())
        .collect();
    Some(Def {
        name: name.trim(),
        parameters,
        start: body,
        body: &text[body..end],
    })
}

/// Whether `character` can be part of a Starlark name.
fn word(character: char) -> bool {
    character.is_alphanumeric() || character == '_'
}

/// Each use of `name` in `text` as a whole name, as its byte, and the byte
/// just after the call's `(` when the use calls it.
fn uses<'a>(text: &'a str, name: &'a str) -> impl Iterator<Item = (usize, Option<usize>)> + 'a {
    text.match_indices(name).filter_map(move |(at, _)| {
        let before = text[..at].chars().next_back();
        let after = &text[at + name.len()..];
        if before.is_some_and(|character| word(character) || character == '.')
            || after.chars().next().is_some_and(word)
        {
            return None;
        }
        let open = after.trim_start_matches([' ', '\t']);
        Some((
            at,
            open.starts_with('(').then(|| text.len() - open.len() + 1),
        ))
    })
}

/// Each place in `plugin`'s files where the helper `helper` does not take
/// a literal for its parameter at `position`, as `<file>:<line>: <reason>`,
/// and each literal it takes there. A `load` that names the helper under
/// another name, and a use of it other than by a call, count as places.
fn helper_uses(
    stars: &[Star],
    plugin: &str,
    helper: &str,
    position: usize,
) -> (Vec<String>, Vec<String>) {
    let (mut strays, mut literals) = (Vec::new(), Vec::new());
    for star in stars.iter().filter(|star| star.plugin() == plugin) {
        for (at, open) in uses(&star.text, helper) {
            let before = star.text[..at].chars().next_back();
            if star.text[..at].ends_with("def ") {
                continue;
            }
            if matches!(before, Some('"' | '\'')) {
                if star.text[..at - 1].trim_end().ends_with('=') {
                    let at = star.at(at);
                    strays.push(format!("{at}: {helper} is loaded under another name"));
                }
                continue;
            }
            let Some(open) = open else {
                let at = star.at(at);
                strays.push(format!("{at}: {helper} is used other than by a call"));
                continue;
            };
            let arguments = arguments(&star.text, open);
            let Some(argument) = arguments
                .get(position)
                .filter(|argument| !argument.is_empty())
            else {
                let at = star.at(at);
                strays.push(format!("{at}: {helper} takes no argument {}", position + 1));
                continue;
            };
            if let Some(text) = literal(argument) {
                literals.push(text.to_owned());
            } else {
                let at = star.at(at);
                strays.push(format!("{at}: {helper} takes {argument}"));
            }
        }
    }
    (strays, literals)
}

/// Each place in `helper` where it assigns to its parameter `parameter`.
fn assigned(star: &Star, helper: &Def<'_>, parameter: &str) -> Vec<String> {
    uses(helper.body, parameter)
        .filter(|&(at, _)| {
            let after = helper.body[at + parameter.len()..].trim_start_matches([' ', '\t']);
            (after.starts_with('=') && !after.starts_with("==")) || after.starts_with("+=")
        })
        .map(|(at, _)| {
            let at = star.at(helper.start + at);
            format!("{at}: {} assigns {parameter}", helper.name)
        })
        .collect()
}

/// Each `board.call` in `stars` whose target is not a constant name in
/// `capabilities`, as `<file>:<line>: <reason>`, beside lint.run's call
/// when it is not where [`LINT_RUN`] says exactly once.
fn strays(stars: &[Star], capabilities: &BTreeSet<String>) -> Vec<String> {
    let mut strays = Vec::new();
    let mut lint_runs = 0_usize;
    for star in stars {
        for (at, open) in uses(&star.text, "board.call") {
            let at_line = star.at(at);
            let Some(open) = open else {
                strays.push(format!(
                    "{at_line}: board.call is used other than by a call"
                ));
                continue;
            };
            let argument = arguments(&star.text, open)
                .first()
                .copied()
                .unwrap_or_default();
            let names = if let Some(name) = literal(argument) {
                vec![name.to_owned()]
            } else if (star.path.as_str(), argument) == LINT_RUN {
                lint_runs += 1;
                continue;
            } else if let Some((prefix, parameter)) = argument.split_once('+') {
                let (prefix, parameter) = (literal(prefix.trim()), parameter.trim());
                let helper = enclosing(&star.text, at).and_then(|helper| {
                    let position = helper
                        .parameters
                        .iter()
                        .position(|&name| name == parameter)?;
                    Some((helper, position))
                });
                let (Some(prefix), Some((helper, position))) = (prefix, helper) else {
                    strays.push(format!("{at_line}: board.call({argument}, …)"));
                    continue;
                };
                strays.extend(assigned(star, &helper, parameter));
                let (uses, literals) = helper_uses(stars, star.plugin(), helper.name, position);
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
    let (file, target) = LINT_RUN;
    match lint_runs {
        1 => {}
        0 => strays.push(format!(
            "{file}: lint.run's board.call({target}, …) is not there"
        )),
        _ => strays.push(format!(
            "{file}: lint.run's board.call({target}, …) is there {lint_runs} times"
        )),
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

/// lint.run's call, as a scratch `lint/main.star`.
const LINT: &str = r#"def _entry(body):
    board.call(body["call"], {})
"#;

#[test]
fn a_target_that_is_not_a_constant_built_in_name_is_named_and_its_constant_twin_is_not() {
    let capabilities = BTreeSet::from(["a.x".to_owned(), "a.y".to_owned()]);
    let constant = Star::new(
        "a/main.star",
        r#"# board.call(input["call"], {}) in a comment is no call, and called is no use
"""A docstring may say board.call(target, input) or 'called'."""

def run(input):
    board.call("a.x", {"k": (1, 2)})
    board.call ("a.x", {"s": "it\"s"})

def called(input, name):
    return board.call("a." + name, input)

def go(input):
    called(input, "y")
"#,
    );
    let loaded = Star::new(
        "a/other.star",
        r#"load("main.star", "called")

def more(input):
    called(input, 'x')
"#,
    );
    let lint = Star::new(LINT_RUN.0, LINT);
    assert_eq!(
        strays(&[constant, loaded, lint], &capabilities),
        Vec::<String>::new()
    );
    let chosen = Star::new(
        "a/main.star",
        r#"def run(input):
    board.call(input["call"], {})
    board.call("b.z", {})
    board.call("a." + input["name"], {})
    c = board.call

def called(input, name = "x"):
    name = name + input["more"]
    return board.call("a." + name, input)

def go(input):
    called(input, input["name"])
    called(input["name"], "z")
    use = called
    called(input)
"#,
    );
    let renamed = Star::new(
        "a/other.star",
        r#"load("main.star", c = "called")
"#,
    );
    assert_eq!(
        strays(&[chosen, renamed], &capabilities),
        [
            "a/main.star:12: called takes input[\"name\"]",
            "a/main.star:14: called is used other than by a call",
            "a/main.star:15: called takes no argument 2",
            "a/main.star:2: board.call(input[\"call\"], …)",
            "a/main.star:3: b.z is no built-in capability",
            "a/main.star:4: board.call(\"a.\" + input[\"name\"], …)",
            "a/main.star:5: board.call is used other than by a call",
            "a/main.star:8: called assigns name",
            "a/main.star:9: a.z is no built-in capability",
            "a/other.star:1: called is loaded under another name",
            "lint/main.star: lint.run's board.call(body[\"call\"], …) is not there",
        ]
    );
    let twice = Star::new(LINT_RUN.0, &format!("{LINT}{LINT}"));
    assert_eq!(
        strays(&[twice], &capabilities),
        ["lint/main.star: lint.run's board.call(body[\"call\"], …) is there 2 times"]
    );
}
