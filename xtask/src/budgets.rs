//! The word budgets: what an agent loads at session start, the documentation
//! map, the documentation itself, the plan, the plan's milestone leaves, the
//! skills, and the numbers each mod's context block is measured against.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use crate::config::{ContextBudget, DirectoryBudget, FileBudget, ModContextBudget, SkillsBudget};
use crate::files::{self, FilesError, Root};
use crate::report::{Check, CheckKind, Limit, Part};
use crate::words;

/// How many imports deep Claude Code follows `@path`.
const MAX_IMPORT_HOPS: usize = 5;

/// The entry files and every file they import, each counted once.
pub(crate) fn context(root: &Root, budget: &ContextBudget) -> Result<Check, FilesError> {
    let mut pending = VecDeque::new();
    for entry in &budget.entry {
        pending.push_back((files::canonical(&root.path().join(entry))?, 0));
    }
    let mut seen = BTreeSet::new();
    let mut parts = Vec::new();
    while let Some((path, hops)) = pending.pop_front() {
        if !seen.insert(path.clone()) {
            continue;
        }
        let text = files::read(&path)?;
        parts.push(Part::new(root.display(&path), words::count(&text)));
        if hops < MAX_IMPORT_HOPS {
            for import in words::imports(&text) {
                if let Some(target) = root.import(&path, &import) {
                    pending.push_back((target, hops + 1));
                }
            }
        }
    }
    Ok(Check::total(
        CheckKind::Context,
        Limit::AtMost(budget.max_words),
        parts,
    ))
}

/// One file's words, reported as `kind`.
pub(crate) fn file(root: &Root, kind: CheckKind, budget: &FileBudget) -> Result<Check, FilesError> {
    let words = words::count(&root.read(&budget.file)?);
    Ok(Check::total(
        kind,
        Limit::AtMost(budget.max_words),
        vec![Part::new(budget.file.clone(), words)],
    ))
}

/// One check for each directory under the docs directory, itself included.
/// Each counts only the `.md` files directly inside it, so a subdirectory's
/// words never count toward its parent.
pub(crate) fn docs(root: &Root, budget: &DirectoryBudget) -> Result<Vec<Check>, FilesError> {
    let mut checks = Vec::new();
    for node in root.markdown_nodes(&budget.directory)? {
        let mut parts = Vec::new();
        for path in &node.files {
            parts.push(Part::new(
                root.display(path),
                words::count(&files::read(path)?),
            ));
        }
        checks.push(
            Check::total(CheckKind::Docs, Limit::AtMost(budget.max_words), parts)
                .in_node(root.display(&node.directory)),
        );
    }
    Ok(checks)
}

/// One check for each milestone leaf directly in the budget's directory, and
/// a last check that `index` links every leaf once, links no missing leaf,
/// and that the directory holds no subdirectory.
pub(crate) fn plan_leaves(
    root: &Root,
    index: &str,
    budget: &DirectoryBudget,
) -> Result<Vec<Check>, FilesError> {
    let mut checks = Vec::new();
    let mut leaves = BTreeSet::new();
    for path in root.files_with_extension(&budget.directory, "md")? {
        let leaf = root.display(&path);
        let words = words::count(&files::read(&path)?);
        checks.push(
            Check::total(
                CheckKind::PlanLeaf,
                Limit::AtMost(budget.max_words),
                vec![Part::new(leaf.clone(), words)],
            )
            .in_node(leaf.clone()),
        );
        leaves.insert(leaf);
    }
    let prefix = format!("{}/", budget.directory);
    let mut links: BTreeMap<String, usize> = BTreeMap::new();
    for target in words::link_targets(&root.read(index)?) {
        if target.starts_with(&prefix) {
            *links.entry(target).or_default() += 1;
        }
    }
    let mut problems = Vec::new();
    for leaf in leaves.iter().filter(|leaf| !links.contains_key(*leaf)) {
        problems.push(format!("{leaf} is not linked from {index}"));
    }
    for (link, times) in &links {
        if !leaves.contains(link) {
            problems.push(format!("{index} links {link}, which does not exist"));
        } else if *times > 1 {
            problems.push(format!("{index} links {link} {times} times"));
        }
    }
    if root.path().join(&budget.directory).is_dir() {
        for node in root.markdown_nodes(&budget.directory)?.iter().skip(1) {
            problems.push(format!(
                "{} is a subdirectory; the plan holds one flat file per milestone",
                root.display(&node.directory)
            ));
        }
    }
    let parts = problems
        .into_iter()
        .map(|problem| Part::new(problem, 1))
        .collect();
    checks.push(Check::total(CheckKind::PlanLinks, Limit::Exactly(0), parts));
    Ok(checks)
}

/// The directory in a plugin that holds a skill's guide leaves.
const GUIDE: &str = "guide";

/// Two checks over every skill under the budget's directory: the largest
/// body, the text after the front matter, and the largest front matter
/// `description`. A skill is `<plugin>/SKILL.md` or
/// `<plugin>/skills/<skill>/SKILL.md`. Each Markdown file under a plugin's
/// `guide/` directory, a leaf a skill sends its reader to, counts as a body
/// of its own, so splitting a skill moves no words out of the budget.
pub(crate) fn skills(root: &Root, budget: &SkillsBudget) -> Result<[Check; 2], FilesError> {
    let mut found = Vec::new();
    let mut bodies = Vec::new();
    for plugin in root.subdirectories(&budget.directory)? {
        found.push(plugin.join("SKILL.md"));
        for skill in root.subdirectories(&root.display(&plugin.join("skills")))? {
            found.push(skill.join("SKILL.md"));
        }
        let guide = root.display(&plugin.join(GUIDE));
        if root.path().join(&guide).is_dir() {
            for node in root.markdown_nodes(&guide)? {
                for leaf in &node.files {
                    bodies.push(Part::new(
                        root.display(leaf),
                        words::count(&files::read(leaf)?),
                    ));
                }
            }
        }
    }
    let mut descriptions = Vec::new();
    for path in found.into_iter().filter(|path| path.is_file()) {
        let text = files::read(&path)?;
        let (front, body) = words::front_matter(&text);
        let description = front.and_then(words::description_words).unwrap_or(0);
        bodies.push(Part::new(root.display(&path), words::count(body)));
        descriptions.push(Part::new(root.display(&path), description));
    }
    Ok([
        Check::largest(CheckKind::Skills, Limit::AtMost(budget.max_words), bodies),
        Check::largest(
            CheckKind::SkillDescriptions,
            Limit::AtMost(budget.max_description_words),
            descriptions,
        ),
    ])
}

/// The copy of the mod context budget's numbers that each mod's tests
/// measure its block against, relative to the mod's directory.
pub(crate) const MOD_HELPER: &str = "tests/context-budget.ts";

/// The texts that register a context block in a mod's hooks.
const CONTEXT_HOOKS: [&str; 2] = ["'prompt.context'", "\"prompt.context\""];

/// The texts that import the helper in a mod's tests.
const HELPER_IMPORTS: [&str; 4] = [
    "'./context-budget'",
    "\"./context-budget\"",
    "'./context-budget.ts'",
    "\"./context-budget.ts\"",
];

/// The helper's functions, one of which a test calls to measure its block.
const HELPER_CALLS: [&str; 2] = ["overBudget(", "measure("];

/// One check that every mod under the budget's directory that adds a
/// context block carries [`MOD_HELPER`], that every copy is the same text and
/// sets lint.toml's numbers, and that one of the mod's tests imports it. Each
/// such mod is a part of no amount, and each problem a part of one.
pub(crate) fn mod_context(root: &Root, budget: &ModContextBudget) -> Result<Check, FilesError> {
    let mut parts = Vec::new();
    let mut first: Option<(String, String)> = None;
    for plugin in root.subdirectories(&budget.directory)? {
        let directory = root.display(&plugin.join("claude-code"));
        if !adds_context(root, &directory)? {
            continue;
        }
        parts.push(Part::new(directory.clone(), 0));
        let mut problems = Vec::new();
        let helper = format!("{directory}/{MOD_HELPER}");
        if root.path().join(&helper).is_file() {
            let text = root.read(&helper)?;
            for (name, key, number) in [
                ("MAX_WORDS", "max_words", budget.max_words),
                ("PER_ITEM_WORDS", "per_item_words", budget.per_item_words),
            ] {
                match constant(&text, name) {
                    Some(set) if set == number.to_string() => {}
                    Some(set) => problems.push(format!(
                        "{helper} sets {name} = {set}, but lint.toml mod_context.{key} = {number}"
                    )),
                    None => problems.push(format!(
                        "{helper} does not set {name} = {number}, as lint.toml mod_context.{key} does"
                    )),
                }
            }
            match &first {
                Some((canonical, copy)) if *copy != text => {
                    problems.push(format!("{helper} differs from {canonical}"));
                }
                Some(_) => {}
                None => first = Some((helper.clone(), text)),
            }
        } else {
            problems.push(format!(
                "{directory} adds a prompt.context block but has no {MOD_HELPER}"
            ));
        }
        if !imports_helper(root, &directory)? {
            problems.push(format!(
                "no test in {directory}/tests imports ./context-budget and calls overBudget or measure"
            ));
        }
        parts.extend(problems.into_iter().map(|problem| Part::new(problem, 1)));
    }
    Ok(Check::total(
        CheckKind::ModContext,
        Limit::Exactly(0),
        parts,
    ))
}

/// Whether a hooks module of the mod at `directory` registers a context block.
fn adds_context(root: &Root, directory: &str) -> Result<bool, FilesError> {
    let hooks = format!("{directory}/hooks");
    for extension in ["ts", "tsx"] {
        for path in root.files_with_extension(&hooks, extension)? {
            let text = files::read(&path)?;
            if CONTEXT_HOOKS.iter().any(|hook| text.contains(hook)) {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// Whether a `*.test.ts` or `*.test.tsx` file of the mod at `directory`
/// imports the helper and calls the function that measures a block or the
/// one that judges it.
fn imports_helper(root: &Root, directory: &str) -> Result<bool, FilesError> {
    let tests = format!("{directory}/tests");
    for extension in ["ts", "tsx"] {
        for path in root.files_with_extension(&tests, extension)? {
            let is_test = path
                .file_stem()
                .is_some_and(|stem| stem.to_string_lossy().ends_with(".test"));
            if !is_test {
                continue;
            }
            let text = files::read(&path)?;
            if HELPER_IMPORTS.iter().any(|import| text.contains(import))
                && HELPER_CALLS.iter().any(|call| text.contains(call))
            {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// The value `text` gives `name` on a line `export const <name> = <value>`.
fn constant<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    let prefix = format!("export const {name} = ");
    text.lines()
        .find_map(|line| line.strip_prefix(prefix.as_str()))
        .map(str::trim)
}

#[cfg(test)]
mod tests;
