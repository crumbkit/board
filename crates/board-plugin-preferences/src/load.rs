//! `load`: the preferences that apply to the calling session, from the
//! board it reads and the personal board, as the block a session starts
//! with, and what the block left out.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use board_ops::{Host, PluginError};
use board_plugin::shape::{Slug, whole};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::records::Priority;
use crate::session::{Facets, PERSONAL, facets, own_name, personal};
use crate::store::{Held, Skipped, read};

/// The most lines the block lists when the input names no number.
pub(crate) const MAX_COUNT: u16 = 45;
/// The most bytes the block holds when the input names no number.
pub(crate) const MAX_BYTES: u16 = 9_000;
/// The most characters each listed line holds.
pub(crate) const MAX_LINE: usize = 150;
/// The bytes kept free for the line naming what the block left out.
const RESERVE: usize = 300;

/// The role whose preferences to add, and the block's budgets.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "LoadInput")]
pub(crate) struct Input {
    /// A role, such as lead: its preferences are added and listed first.
    /// Left out, a preference that names roles is left out.
    #[schemars(with = "Option<Slug>")]
    role: Option<String>,
    /// The most preferences the block lists, 1 to 1000; 45 when left out.
    #[serde(default, deserialize_with = "optional_whole")]
    #[schemars(range(min = 1, max = 1000))]
    max_count: Option<u16>,
    /// The most bytes the block holds, 1000 to 60000; 9000 when left out.
    #[serde(default, deserialize_with = "optional_whole")]
    #[schemars(range(min = 1000, max = 60000))]
    max_bytes: Option<u16>,
}

fn optional_whole<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<u16>, D::Error> {
    whole(deserializer).map(Some)
}

/// One preference that applies: the board that holds it, its path there,
/// its name and rule, and the preferences it conflicts with, which refine
/// the same preference and also apply.
#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Applied {
    pub(crate) board: String,
    pub(crate) path: String,
    pub(crate) name: String,
    pub(crate) description: String,
    pub(crate) conflicts: Vec<String>,
}

/// A board that could not be read, and Board's refusal.
#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Unread {
    pub(crate) board: String,
    pub(crate) code: String,
    pub(crate) message: String,
}

/// What the block cannot list: how many files in /preferences are not
/// typed preferences, and the boards that could not be read.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Gaps<'a> {
    pub(crate) skipped: usize,
    pub(crate) unread: &'a [Unread],
}

/// The session's facets, the block, the preferences it lists and those it
/// left out for its budgets, the files that are not typed preferences, and
/// the boards that could not be read.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "LoadOutput")]
pub(crate) struct Output {
    facets: Facets,
    role: Option<String>,
    text: String,
    shown: Vec<Applied>,
    left_out: Vec<Applied>,
    skipped: Vec<Skipped>,
    unread: Vec<Unread>,
}

/// A preference and the board that holds it.
pub(crate) struct Found<'a> {
    pub(crate) board: &'a str,
    pub(crate) held: &'a Held,
}

pub(crate) fn load(host: &dyn Host, input: &Value) -> Result<Value, PluginError> {
    let asked: Input = PluginError::read_input("preferences", "load", input)?;
    let mut unread = Vec::new();
    let elsewhere = match personal(host) {
        Ok(elsewhere) => Some(elsewhere),
        Err(refusal) => {
            unread.push(Unread {
                board: PERSONAL.to_owned(),
                code: refusal.code.as_str().to_owned(),
                message: refusal.message.clone(),
            });
            None
        }
    };
    let is_personal = matches!(elsewhere, Some(None));
    let facets = facets(host, is_personal);
    let name = own_name(host, is_personal);
    let own = read(host, &name)?;
    let other = match &elsewhere {
        Some(Some(board)) => match read(board.as_ref(), PERSONAL) {
            Ok(store) => Some(store),
            Err(error) => {
                unread.push(Unread {
                    board: PERSONAL.to_owned(),
                    code: error.code,
                    message: error.message,
                });
                None
            }
        },
        _ => None,
    };
    let mut found: Vec<Found<'_>> = (own.held.iter())
        .map(|held| Found { board: &name, held })
        .collect();
    let mut skipped: Vec<Skipped> = own.skipped.iter().map(|(row, _)| row.clone()).collect();
    if let Some(other) = &other {
        found.extend(other.held.iter().map(|held| Found {
            board: PERSONAL,
            held,
        }));
        skipped.extend(other.skipped.iter().map(|(row, _)| row.clone()));
    }
    let applied = resolve(&found, &facets, asked.role.as_deref());
    let max_count = usize::from(asked.max_count.unwrap_or(MAX_COUNT));
    let max_bytes = usize::from(asked.max_bytes.unwrap_or(MAX_BYTES));
    let mark = !is_personal;
    let (text, shown) = block(
        &facets,
        asked.role.as_deref(),
        &applied,
        mark,
        Gaps {
            skipped: skipped.len(),
            unread: &unread,
        },
        max_count,
        max_bytes,
    );
    let (shown, left_out) = {
        let mut applied = applied;
        let rest = applied.split_off(shown);
        (applied, rest)
    };
    let output = Output {
        facets,
        role: asked.role,
        text,
        shown,
        left_out,
        skipped,
        unread,
    };
    Ok(serde_json::to_value(output).expect("the output is plain data"))
}

/// The preferences of `found` that apply to `facets` and `role`, in the
/// block's order. Of a `refines` chain only the most specific that
/// applies is kept; two kept that refine one preference conflict.
pub(crate) fn resolve(found: &[Found<'_>], facets: &Facets, role: Option<&str>) -> Vec<Applied> {
    let key = |board: &str, path: &str| (board.to_owned(), path.to_owned());
    let by_path: BTreeMap<(String, String), &Found<'_>> = (found.iter())
        .map(|one| (key(one.board, &one.held.path), one))
        .collect();
    let applies = |one: &Found<'_>| {
        let record = &one.held.record;
        let roles = record.roles.is_empty()
            || role.is_some_and(|role| record.roles.iter().any(|r| r == role));
        roles && record.when.as_ref().is_none_or(|when| when.applies(facets))
    };
    // Each preference's ancestors, nearest first, within its own board.
    let ancestors = |one: &Found<'_>| {
        let mut chain = Vec::new();
        let mut seen = BTreeSet::new();
        let mut at = one.held.record.refines.clone();
        while let Some(parent) = at {
            if !seen.insert(parent.clone()) {
                break;
            }
            chain.push(key(one.board, &parent));
            at = (by_path.get(&key(one.board, &parent)))
                .and_then(|found| found.held.record.refines.clone());
        }
        chain
    };
    let applying: Vec<&Found<'_>> = found.iter().filter(|one| applies(one)).collect();
    let refined: BTreeSet<(String, String)> =
        applying.iter().flat_map(|one| ancestors(one)).collect();
    let kept: Vec<&Found<'_>> = (applying.into_iter())
        .filter(|one| !refined.contains(&key(one.board, &one.held.path)))
        .collect();
    let lines: Vec<BTreeSet<(String, String)>> = kept
        .iter()
        .map(|one| ancestors(one).into_iter().collect())
        .collect();
    let mut rows: Vec<(bool, bool, Applied)> = (kept.iter().enumerate())
        .map(|(at, one)| {
            let conflicts = (kept.iter().enumerate())
                .filter(|(other, _)| *other != at && !lines[at].is_disjoint(&lines[*other]))
                .map(|(_, other)| other.held.record.name.clone())
                .collect();
            let record = &one.held.record;
            let row = Applied {
                board: one.board.to_owned(),
                path: one.held.path.clone(),
                name: record.name.clone(),
                description: record.description.trim().to_owned(),
                conflicts,
            };
            (
                record.roles.is_empty(),
                record.priority != Some(Priority::High),
                row,
            )
        })
        .collect();
    rows.sort_by(|a, b| (a.0, a.1, &a.2.name, &a.2.board).cmp(&(b.0, b.1, &b.2.name, &b.2.board)));
    rows.into_iter().map(|(_, _, row)| row).collect()
}

/// `line` cut to at most [`MAX_LINE`] characters at a word boundary,
/// ending in an ellipsis when it was cut.
pub(crate) fn cut(line: &str) -> String {
    if line.chars().count() <= MAX_LINE {
        return line.to_owned();
    }
    let head: String = line.chars().take(MAX_LINE - 1).collect();
    let head = head
        .rsplit_once(' ')
        .map_or(head.as_str(), |(kept, _)| kept);
    format!("{}\u{2026}", head.trim_end_matches([' ', ',', ';', ':']))
}

/// The line that lists `row`; `mark` names the personal board's rows.
pub(crate) fn line(row: &Applied, mark: bool) -> String {
    let mut name = row.name.clone();
    if mark && row.board == PERSONAL {
        name.push_str(" (personal)");
    }
    if !row.conflicts.is_empty() {
        let _ = write!(name, " [conflicts with {}]", row.conflicts.join(", "));
    }
    format!("{}\n", cut(&format!("- {name}: {}", row.description)))
}

/// The block's first paragraph.
fn header(facets: &Facets, role: Option<&str>, mark: bool) -> String {
    let who = role.map_or_default(|role| format!(", role {role}"));
    let board = match (&facets.name, &facets.board) {
        (None, _) => {
            "no board holds this directory, so a preference that names a board does not apply"
                .to_owned()
        }
        (Some(name), Some(id)) => format!("board {name}, id {id}"),
        (Some(name), None) => format!(
            "board {name}, which holds no board id, so a preference that names a board does not \
             apply; `board id show --apply` gives it one"
        ),
    };
    let read = if mark {
        "Read one's full text with `board get /preferences/<name>.md`, or with `board --personal get` \
         for one marked (personal)."
    } else {
        "Read one's full text with `board get /preferences/<name>.md`."
    };
    format!(
        "The owner's preferences for this session ({board}{who}). Each line gives a preference's \
         name and its rule, cut at {MAX_LINE} characters. {read} A line marked with conflicts names \
         preferences that refine the same rule and both apply; ask the owner which holds. When the \
         owner corrects you or states a lasting preference, run `board preferences write` with \
         `when` or `everywhere`, which replaces the preference on the same subject, and do not save \
         the correction as a memory file.\n"
    )
}

/// The block's text, and how many of `applied` it lists, within
/// `max_count` lines and `max_bytes` bytes. Each board of `gaps` that
/// could not be read is named, and its skipped files are counted.
pub(crate) fn block(
    facets: &Facets,
    role: Option<&str>,
    applied: &[Applied],
    mark: bool,
    gaps: Gaps<'_>,
    max_count: usize,
    max_bytes: usize,
) -> (String, usize) {
    let mut out = header(facets, role, mark);
    for unread in gaps.unread {
        let _ = writeln!(
            out,
            "The {} board's preferences are missing from this block, because it could not be read \
             ({}); `board --personal preferences load` shows why: {}",
            unread.board,
            unread.code,
            cut(unread.message.trim())
        );
    }
    let skipped = gaps.skipped;
    let mut shown = 0;
    for row in applied {
        let line = line(row, mark);
        if shown >= max_count || out.len() + line.len() + RESERVE > max_bytes {
            break;
        }
        out.push_str(&line);
        shown += 1;
    }
    if skipped > 0 {
        let noun = if skipped == 1 { "file is" } else { "files are" };
        let tail = format!(
            "{skipped} {noun} in /preferences without being a typed preference, so they are not \
             listed; `board preferences migrate` lists them.\n"
        );
        if out.len() + tail.len() + RESERVE / 2 <= max_bytes {
            out.push_str(&tail);
        }
    }
    let rest = &applied[shown..];
    if !rest.is_empty() {
        let tail = format!(
            "{} more preferences are not shown; run `board preferences find <words>` to search them. \
             Their names: ",
            rest.len()
        );
        let names = rest
            .iter()
            .map(|row| row.name.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        let room = max_bytes.saturating_sub(out.len() + tail.len() + 1);
        if out.len() + tail.len() + 1 > max_bytes {
            let _ = writeln!(
                out,
                "{} more preferences are not shown; run `board preferences find <words>`.",
                rest.len()
            );
        } else if names.len() > room {
            let mut kept = String::new();
            for name in rest.iter().map(|row| row.name.as_str()) {
                if kept.len() + name.len() + 2 + ", ...".len() > room {
                    break;
                }
                if !kept.is_empty() {
                    kept.push_str(", ");
                }
                kept.push_str(name);
            }
            let _ = writeln!(out, "{tail}{kept}, ...");
        } else {
            let _ = writeln!(out, "{tail}{names}");
        }
    }
    (out, shown)
}
