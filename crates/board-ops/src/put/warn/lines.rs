//! The lines of a task's prose, as a put reads them to find the entries
//! it lists and the code fence it leaves open.

/// A line of a task's prose: its text with no line ending, and whether it
/// opens, closes or lies inside a code fence.
pub(super) struct TaskLine<'t> {
    pub(super) text: &'t str,
    pub(super) fenced: bool,
}

/// The lines of `prose`, each marked when it belongs to a fenced code
/// block: from a line of three or more backticks or tildes, indented by
/// at most three spaces, through the line that closes it with at least as
/// many of the same character, or to the end of `prose`; and where the
/// line that opens a fence `prose` leaves open starts.
pub(super) fn task_lines(prose: &str) -> (Vec<TaskLine<'_>>, Option<usize>) {
    let mut lines = Vec::new();
    let mut open: Option<(char, usize, usize)> = None;
    let mut end = 0;
    for line in prose.split_inclusive('\n') {
        let start = end;
        end += line.len();
        let text = line.trim_end_matches('\n').trim_end_matches('\r');
        let fence = fence(text);
        let fenced = match (open, fence) {
            (Some((mark, length, _)), Some((closing, run, rest)))
                if closing == mark && run >= length && rest.trim().is_empty() =>
            {
                open = None;
                true
            }
            (Some(_), _) => true,
            (None, Some((mark, run, rest))) if mark == '~' || !rest.contains('`') => {
                open = Some((mark, run, start));
                true
            }
            (None, _) => false,
        };
        lines.push(TaskLine { text, fenced });
    }
    (lines, open.map(|(_, _, start)| start))
}

/// The fence `line` starts with, when it starts with one: its character,
/// how many of it, and the rest of the line.
fn fence(line: &str) -> Option<(char, usize, &str)> {
    let indent = line.len() - line.trim_start_matches(' ').len();
    if indent > 3 {
        return None;
    }
    let rest = &line[indent..];
    let mark = rest
        .chars()
        .next()
        .filter(|mark| matches!(mark, '`' | '~'))?;
    let run = rest.len() - rest.trim_start_matches(mark).len();
    (run >= 3).then(|| (mark, run, &rest[run..]))
}

/// The entry `line` holds, `` - <path as a code span>: <message> ``: the
/// path's code span as written, and the message.
pub(super) fn entry(line: &str) -> Option<(String, &str)> {
    let rest = line.strip_prefix("- ")?;
    let fence = rest.len() - rest.trim_start_matches('`').len();
    if fence == 0 {
        return None;
    }
    // The span closes at the next run of exactly as many backticks.
    let mut at = fence;
    loop {
        let start = at + rest[at..].find('`')?;
        let run = rest[start..].len() - rest[start..].trim_start_matches('`').len();
        at = start + run;
        if run == fence {
            break;
        }
    }
    let message = rest[at..].strip_prefix(": ")?;
    Some((rest[..at].to_owned(), message))
}
