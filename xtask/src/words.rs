//! Counting words, finding `@path` imports and link targets in Markdown,
//! and reading a skill's front matter.

/// The number of whitespace-separated words in `text`.
pub(crate) fn count(text: &str) -> usize {
    text.split_whitespace().count()
}

/// The paths `text` imports with Claude Code's `@path` syntax, in order: every
/// whitespace-separated token that starts with `@`, outside fenced code blocks
/// and inline code spans.
pub(crate) fn imports(text: &str) -> Vec<String> {
    let mut imports = Vec::new();
    let mut fenced = false;
    for line in text.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            fenced = !fenced;
            continue;
        }
        if fenced {
            continue;
        }
        for token in outside_code_spans(line).split_whitespace() {
            if let Some(path) = token.strip_prefix('@')
                && !path.is_empty()
            {
                imports.push(path.to_owned());
            }
        }
    }
    imports
}

/// The target of every inline link `[text](target)` in `text`, in order,
/// outside fenced code blocks and inline code spans. A target loses its
/// angle brackets, its title, its `#fragment` and a leading `./` or `/`, so
/// it names a path relative to the repository root.
pub(crate) fn link_targets(text: &str) -> Vec<String> {
    let mut targets = Vec::new();
    let mut fenced = false;
    for line in text.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            fenced = !fenced;
            continue;
        }
        if fenced {
            continue;
        }
        let line = outside_code_spans(line);
        for rest in line.split("](").skip(1) {
            let Some((inside, _)) = rest.split_once(')') else {
                continue;
            };
            let inside = inside.trim();
            let target = match inside.strip_prefix('<') {
                Some(bracketed) => bracketed.split('>').next().unwrap_or_default(),
                None => inside.split_whitespace().next().unwrap_or_default(),
            };
            let target = target.split('#').next().unwrap_or_default();
            let target = target.strip_prefix("./").unwrap_or(target);
            targets.push(target.strip_prefix('/').unwrap_or(target).to_owned());
        }
    }
    targets
}

/// A Markdown file's YAML front matter and its body: the front matter is
/// the lines between a first line of `---` and the next line of `---`, and
/// the body is everything after that second line. A file that does not open
/// and close its front matter is all body.
pub(crate) fn front_matter(text: &str) -> (Option<&str>, &str) {
    let Some(rest) = text
        .strip_prefix("---\n")
        .or_else(|| text.strip_prefix("---\r\n"))
    else {
        return (None, text);
    };
    let mut offset = 0;
    for line in rest.split_inclusive('\n') {
        if line.trim_end_matches(['\r', '\n']) == "---" {
            return (Some(&rest[..offset]), &rest[offset + line.len()..]);
        }
        offset += line.len();
    }
    (None, text)
}

/// The words of a front matter's top-level `description`: the text after
/// its key and every more-indented line below it. A block indicator such as
/// `>-` is not a word. `None` when there is no description.
pub(crate) fn description_words(front: &str) -> Option<usize> {
    let mut lines = front.lines();
    let first = lines.find_map(|line| line.strip_prefix("description:"))?;
    let first = first.trim();
    let mut words = if matches!(first, ">" | ">-" | ">+" | "|" | "|-" | "|+") {
        0
    } else {
        count(first)
    };
    for line in lines.take_while(|line| line.starts_with([' ', '\t']) || line.is_empty()) {
        words += count(line);
    }
    Some(words)
}

/// `line` with every inline code span, and its backticks, replaced by a space.
fn outside_code_spans(line: &str) -> String {
    let mut kept = String::with_capacity(line.len());
    let mut in_span = false;
    for character in line.chars() {
        if character == '`' {
            in_span = !in_span;
            kept.push(' ');
        } else if !in_span {
            kept.push(character);
        }
    }
    kept
}

#[cfg(test)]
mod tests;
