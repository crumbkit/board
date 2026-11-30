//! `for-paths`: the controls that apply to any of several files and
//! patterns, such as the paths a change's plan declares.

use std::collections::{BTreeMap, BTreeSet};

use board_model::LogicalPath;
use board_ops::{Host, PluginError, literal};
use board_plugin::shape::{BoardPath, LogicalGlob, Prose};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::check::read;
use crate::for_path::{self, Place};
use crate::glob;
use crate::index::{self, Control, FILES};
use crate::overlap::overlap;
use crate::records::Checker;
use crate::summary::summary;
use crate::version;

/// The files and patterns to list the controls of.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Input {
    /// Files and `SQLite` GLOB patterns by logical path, such as `/repos/inbox/crates/inbox-store/**`, where `*` also matches `/`.
    #[schemars(length(min = 1), with = "Vec<LogicalGlob>")]
    paths: Vec<String>,
}

/// Each control that applies to one of the paths, once, by the control's
/// path.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "ForPathsOutput")]
pub(crate) struct Output {
    rules: Vec<Applying>,
    /// Each mount whose own rules Board could not read, coded as Board
    /// codes the mount; left out when it read every one.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    warnings: Vec<index::Warning>,
}

/// A control, its summary, or else its requirement's first sentence cut
/// to 25 words, the asked paths that reached it, in the order they were
/// asked, and how to close it when it is an obligation.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Applying {
    rule: String,
    summary: String,
    matched: Vec<String>,
    /// For a version control, how many versions its capture finds, older
    /// or not, in the files that both an asked path and the control reach;
    /// left out for any other control, and when one of those files cannot
    /// be read or a pattern asked matches no file yet.
    #[serde(skip_serializing_if = "Option::is_none")]
    versions_found: Option<usize>,
    /// How to close an obligation; left out for a standing control.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<Prose>")]
    close: Option<String>,
    /// What left an obligation owed; left out when it names nothing.
    #[serde(skip_serializing_if = "Option::is_none")]
    owed_by: Option<String>,
    /// The repository's rule that this board rule hides, by its path; left
    /// out when it hides none.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<BoardPath>")]
    shadows: Option<String>,
}

/// Each readable control that applies to one of the paths: the board's
/// own, and those each mount that holds a file, or that a pattern's
/// literal prefix holds or reaches into, holds itself, with their `paths`
/// read from the mount's root. A board rule at `/rules/<mount name>/<rest>`
/// hides the mount's rule at `<mount>/rules/<rest>`, and names it in
/// `shadows`.
///
/// A path with no `*`, `?` or `[` is a file, matched as `for-path` matches
/// it. Any other path is a pattern. A pattern reaches a control whose
/// `applies_to` names a path the pattern matches, and a control one of
/// whose `paths` matches a file the pattern matches, by the file's display
/// path. It also reaches a control one of whose `paths` some path the
/// pattern matches could match, whether or not a file is there yet, so
/// `/crates/new/**` reaches a control on `crates/*.rs`.
///
/// A version control is measured as `check` measures it, over the files
/// that both an asked path and the control reach, at the commit each mount
/// pins: a file path that names a file, and each file a pattern matches
/// that one of the control's `paths` matches or its `applies_to` names. A
/// file that cannot be read, or a pattern that matches no file yet, leaves
/// the count unknown.
///
/// The controls are read once and the files once, whatever the number of
/// paths: one `refs` call places every file path, one query lists the files
/// the paths can reach, or one for each 400 folders the patterns name, and
/// each pattern and file is matched with them in Rust, as `check` matches
/// its patterns.
pub(crate) fn for_paths(host: &dyn Host, input: &Value) -> Result<Value, PluginError> {
    let Input { paths } = PluginError::read_input("rules", "for-paths", input)?;
    let mut controls = index::controls(host)?;
    let (mut holding, mut beneath) = (Vec::new(), Vec::new());
    for path in &paths {
        if is_pattern(path) {
            let prefix = glob::prefix(path);
            holding.push(prefix.to_owned());
            beneath.push(prefix.to_owned());
        } else {
            holding.push(path.clone());
        }
    }
    let read = index::Mounts {
        holding: &holding,
        beneath: &beneath,
        held: false,
    };
    let mut own = index::own(host, &read, &controls)?;
    let mut seen = BTreeSet::new();
    let asked: Vec<&str> = (paths.iter())
        .filter(|path| seen.insert(*path))
        .map(String::as_str)
        .collect();
    let patterns: Vec<&str> = (asked.iter().copied())
        .filter(|path| is_pattern(path))
        .map(stripped)
        .collect();
    let files: Vec<&str> = (asked.iter().copied())
        .filter(|path| !is_pattern(path))
        .collect();
    let places = for_path::places(host, &files)?;
    let listed = Listed::read(host, &patterns, &places)?;
    let mut places = places.iter();
    let mut reached: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for path in asked {
        let applying = if is_pattern(path) {
            let pattern = stripped(path);
            let mut applying = globbed(&listed, &controls, pattern);
            applying.extend(
                (controls.iter().chain(&own.controls))
                    .filter(|(_, control)| {
                        (control.paths.iter().flatten()).any(|glob| overlap(pattern, glob))
                    })
                    .map(|(logical, _)| logical.clone()),
            );
            applying.extend(
                (own.controls.iter())
                    .filter(|(_, control)| named(control, pattern, true).next().is_some())
                    .map(|(logical, _)| logical.clone()),
            );
            applying
        } else {
            let place = places.next().expect("one place for each file asked");
            placed(&listed, &controls, &own.controls, place.as_ref())
        };
        for control in applying {
            reached.entry(control).or_default().push(path.to_owned());
        }
    }
    let owned: BTreeSet<String> = own.controls.keys().cloned().collect();
    own.merge_into(&mut controls);
    let mut found = versions_found(host, &listed, &reached, &controls, &owned)?;
    let controls = (reached.into_iter())
        .filter_map(|(logical, matched)| {
            let control = controls.remove(&logical)?;
            Some(Applying {
                close: control.kind().close(&logical),
                owed_by: control.owed(),
                versions_found: found.remove(&logical),
                shadows: own.shadowed(&logical),
                rule: logical,
                summary: (control.summary).unwrap_or_else(|| summary(&control.requirement)),
                matched,
            })
        })
        .collect();
    let output = Output {
        rules: controls,
        warnings: own.warnings(),
    };
    Ok(serde_json::to_value(output).expect("Output holds only strings, numbers and lists"))
}

/// Whether `path` is a pattern: it holds a `*`, `?` or `[`.
fn is_pattern(path: &str) -> bool {
    path.contains(['*', '?', '['])
}

/// `path` without its leading `/`, as a pattern matches a `full` path.
fn stripped(path: &str) -> &str {
    path.strip_prefix('/').unwrap_or(path)
}

/// The paths `control`'s `applies_to` names that `pattern` matches. A
/// mount's own rule, `own`, has its leading `/`s taken off, as a path from
/// the board's root; a board rule has its first character taken off, as
/// `substr(value, 2)` took it off when `SQLite` matched it.
fn named<'a>(
    control: &'a Control,
    pattern: &'a str,
    own: bool,
) -> impl Iterator<Item = &'a String> + 'a {
    (control.applies_to.iter().flatten()).filter(move |target| {
        let target = if own {
            target.trim_start_matches('/')
        } else {
            let first = target.chars().next().map_or(0, char::len_utf8);
            &target[first..]
        };
        glob::glob(pattern, target)
    })
}

/// Whether one of `control`'s `paths` matches one of `files`, which are
/// sorted by `full`.
fn reaches(control: &Control, files: &[&File]) -> bool {
    (control.paths.iter().flatten()).any(|glob| {
        let prefix = glob::prefix(glob);
        let first = files.partition_point(|file| file.full.as_str() < prefix);
        (files[first..].iter())
            .take_while(|file| file.full.starts_with(prefix))
            .any(|file| glob::glob(glob, &file.full))
    })
}

/// The board's controls that `pattern` reaches through the display path of
/// a file it matches, which a link or mount can make differ from the
/// pattern, or through `applies_to`.
fn globbed(listed: &Listed, board: &BTreeMap<String, Control>, pattern: &str) -> BTreeSet<String> {
    let files = listed.matching(pattern);
    (board.iter())
        .filter(|(_, control)| {
            reaches(control, &files) || named(control, pattern, false).next().is_some()
        })
        .map(|(logical, _)| logical.clone())
        .collect()
}

/// The controls that reach the file `place` names, as `for-path` matches
/// it: the records whose `applies_to` reaches it, and the board's and
/// `own`'s controls whose `paths` match the file's display path, or the
/// path where a file would be when nothing is there yet. A path beneath a
/// file reaches none.
fn placed(
    listed: &Listed,
    board: &BTreeMap<String, Control>,
    own: &BTreeMap<String, Control>,
    place: Option<&Place>,
) -> BTreeSet<String> {
    let Some(place) = place else {
        return BTreeSet::new();
    };
    let full = listed
        .full_at(&place.source, &place.path)
        .unwrap_or(&place.display);
    let mut applying: BTreeSet<String> = place.referencing.iter().cloned().collect();
    applying.extend(for_path::matched_by(board, full));
    applying.extend(for_path::matched_by(own, full));
    applying
}

/// A file a pattern or a file path can reach: its display path, none for a
/// file in the board's own tree whose path is malformed, and its `full`
/// path (see [`FILES`]).
struct File {
    logical: Option<String>,
    full: String,
}

/// The most SELECTs [`Listed::read`] joins with UNION ALL in one statement.
/// `SQLite` refuses a compound SELECT of more than 500 terms, so more
/// folders than this are read in one statement for each `ARMS` of them.
const ARMS: usize = 400;

/// The files the asked paths can reach, read in one query for each
/// [`ARMS`] folders: each file
/// under a pattern's literal prefix, cut back to its folder, each file in
/// the board's own tree with no display path, when a pattern is asked, and
/// each file a file path names, by its source and path.
struct Listed {
    /// Sorted by `full`, then by source.
    files: Vec<File>,
    /// The `full` path of each file a file path names, by source and path.
    placed: BTreeMap<(String, String), String>,
}

impl Listed {
    /// Lists the files `patterns`, without their leading `/`, and `places`
    /// reach. No query is made when there is nothing to list.
    ///
    /// The query names each folder as a range of display paths, which an
    /// index reads, so it reads only the files beneath it. A pattern's
    /// literal prefix is cut back to its last `/`, because a display path
    /// that drops `.json` makes a `full` path such as `a.json` start with a
    /// prefix such as `a.j` that the display path `/a` does not.
    fn read(
        host: &dyn Host,
        patterns: &[&str],
        places: &[Option<Place>],
    ) -> Result<Self, PluginError> {
        let columns = "SELECT logical, full, source, path FROM";
        let mut folders: Vec<&str> = (patterns.iter())
            .map(|pattern| {
                let prefix = glob::prefix(pattern);
                &prefix[..prefix.rfind('/').map_or(0, |at| at + 1)]
            })
            .collect();
        folders.sort_unstable();
        folders.dedup();
        let mut kept: Vec<&str> = Vec::new();
        for folder in folders {
            if !kept.iter().any(|above| folder.starts_with(above)) {
                kept.push(folder);
            }
        }
        let mut arms: Vec<String> = (kept.iter())
            .map(|folder| {
                let within = index::starting("logical", &format!("/{folder}"));
                format!("{columns} {FILES} WHERE full IS NOT NULL AND {within}")
            })
            .collect();
        if !patterns.is_empty() {
            arms.push(format!(
                "{columns} {FILES} WHERE logical IS NULL AND source = 'worktree'"
            ));
        }
        let asked: BTreeSet<(&str, &str)> = (places.iter().flatten())
            .map(|place| (place.source.as_str(), place.path.as_str()))
            .collect();
        let mut by_source: BTreeMap<&str, Vec<String>> = BTreeMap::new();
        for (source, path) in &asked {
            by_source.entry(source).or_default().push(literal(path));
        }
        for (source, paths) in &by_source {
            arms.push(format!(
                "{columns} {FILES} WHERE full IS NOT NULL AND source = {} AND path IN ({})",
                literal(source),
                paths.join(", ")
            ));
        }
        let mut listed = Self {
            files: Vec::new(),
            placed: BTreeMap::new(),
        };
        if arms.is_empty() {
            return Ok(listed);
        }
        let mut seen = BTreeSet::new();
        let mut files = Vec::new();
        let rows = (arms.chunks(ARMS))
            .map(|chunk| Ok(index::rows(host, &chunk.join(" UNION ALL "))?.rows))
            .collect::<Result<Vec<_>, PluginError>>()?;
        for row in rows.into_iter().flatten() {
            let Ok(
                [
                    logical,
                    Value::String(full),
                    Value::String(source),
                    Value::String(path),
                ],
            ) = <[Value; 4]>::try_from(row)
            else {
                continue;
            };
            if asked.contains(&(source.as_str(), path.as_str())) {
                listed
                    .placed
                    .insert((source.clone(), path.clone()), full.clone());
            }
            if !seen.insert((source.clone(), path)) {
                continue;
            }
            let logical = logical.as_str().map(str::to_owned);
            files.push((full, source, logical));
        }
        files.sort();
        listed.files = (files.into_iter())
            .map(|(full, _, logical)| File { logical, full })
            .collect();
        Ok(listed)
    }

    /// The `full` path of the file at `path` in `source`, when one is there.
    fn full_at(&self, source: &str, path: &str) -> Option<&String> {
        self.placed.get(&(source.to_owned(), path.to_owned()))
    }

    /// The listed files `pattern` matches, sorted by `full`.
    fn matching(&self, pattern: &str) -> Vec<&File> {
        let prefix = glob::prefix(pattern);
        let first = self
            .files
            .partition_point(|file| file.full.as_str() < prefix);
        (self.files[first..].iter())
            .take_while(|file| file.full.starts_with(prefix))
            .filter(|file| glob::glob(pattern, &file.full))
            .collect()
    }
}

/// For each version control in `reached` whose count is known, how many
/// versions its capture finds in the files that both a path it matched and
/// the control reach. Each file is read once, however many controls reach
/// it. The count is unknown, and the control left out, when one of those
/// files cannot be read, such as one not written yet, or when a pattern
/// it matched matches no file yet, because a file written there could pin
/// a version.
fn versions_found(
    host: &dyn Host,
    listed: &Listed,
    reached: &BTreeMap<String, Vec<String>>,
    controls: &BTreeMap<String, Control>,
    own: &BTreeSet<String>,
) -> Result<BTreeMap<String, usize>, PluginError> {
    let mut files: BTreeMap<&str, BTreeSet<LogicalPath>> = BTreeMap::new();
    let mut unknown: BTreeSet<&str> = BTreeSet::new();
    for (logical, matched) in reached {
        let Some(
            control @ Control {
                checker: Some(Checker::Version(_)),
                ..
            },
        ) = controls.get(logical)
        else {
            continue;
        };
        let reaching = files.entry(logical.as_str()).or_default();
        for path in matched {
            if is_pattern(path) {
                let pattern = stripped(path);
                let planned = listed.matching(pattern);
                if planned.is_empty() {
                    unknown.insert(logical);
                }
                reaching.extend(
                    (planned.iter())
                        .filter(|file| reaches(control, &[**file]))
                        .filter_map(|file| file.logical.as_ref()?.parse().ok()),
                );
                reaching.extend(
                    named(control, pattern, own.contains(logical))
                        .filter_map(|file| file.parse().ok()),
                );
            } else if let Ok(file) = path.parse() {
                reaching.insert(file);
            } else {
                unknown.insert(logical);
            }
        }
    }
    let reads = read(host, files.values().flatten().collect())?;
    let mut found = BTreeMap::new();
    for (logical, reaching) in &files {
        let Some(Checker::Version(rule)) = &controls[*logical].checker else {
            continue;
        };
        let texts: Option<Vec<&Vec<u8>>> = (reaching.iter())
            .map(|file| reads.get(file)?.as_ref().ok())
            .collect();
        let (Some(texts), false) = (texts, unknown.contains(logical)) else {
            continue;
        };
        let expression = version::compile(logical, rule)?;
        let count = (texts.into_iter())
            .map(|data| version::found(&expression, &String::from_utf8_lossy(data)))
            .sum();
        found.insert((*logical).to_owned(), count);
    }
    Ok(found)
}

#[cfg(test)]
mod tests;
