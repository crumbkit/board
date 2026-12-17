//! A refused command, as every interface reports it (STANDARDS.md 25).

use std::fmt;

use serde_json::{Map, Value};

use crate::{Code, Fields, PluginCode};

/// The code a refusal carries: one of Board's, or a plugin's own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RefusalCode {
    Board(Code),
    /// A plugin's code, `<plugin>::<area>::<reason>`, as the plugin gave it.
    Plugin(PluginCode),
}

impl RefusalCode {
    pub fn as_str(&self) -> &str {
        match self {
            Self::Board(code) => code.as_str(),
            Self::Plugin(code) => code.as_str(),
        }
    }
}

/// What failed, for which values, and what to try next.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    pub code: RefusalCode,
    /// What was wrong, naming the value at fault.
    pub message: String,
    /// What to try next. A plugin's own code has none from Board.
    pub hint: Option<String>,
    /// The values at fault, by their names in a failure's `fields`.
    pub fields: Map<String, Value>,
    /// The end of the stderr of a plugin call or a git transport that ran,
    /// or `None` when none ran. A batch's refused lines are in `fields`
    /// under `refusals`.
    pub stderr: Option<Box<[u8]>>,
    /// The refusal as text prints it when it runs over several lines,
    /// such as a schema refusal that lists each fault, or `None` when text
    /// prints the message alone. A JSON failure prints the message.
    pub lines: Option<Box<Lines>>,
}

/// A hash of the texts of each refusal Board's credential scan read whole
/// in this process and found nothing in ([`Refusal::mark_scanned`]), so
/// the scan of the run's output need not read them again. A refusal
/// changed since holds other text, and [`Refusal::is_scanned`] is false
/// for it.
static SCANNED: std::sync::Mutex<std::collections::BTreeSet<u64>> =
    std::sync::Mutex::new(std::collections::BTreeSet::new());

/// A refusal as text prints it over several lines: the first line, which
/// text prints in place of the message, then each line that follows it
/// before the help. Each line is escaped as it is printed, so none starts
/// a line of its own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lines {
    pub first: String,
    pub rest: Vec<String>,
}

impl Lines {
    /// Calls `each` on every line.
    pub fn each(&mut self, each: &mut dyn FnMut(&mut String)) {
        each(&mut self.first);
        self.rest.iter_mut().for_each(each);
    }
}

impl Refusal {
    /// Board's refusal with `code`, naming the values in `fields`, with the
    /// code's hint filled in from them.
    pub fn new(code: Code, message: impl fmt::Display, fields: &Fields) -> Self {
        Self {
            code: RefusalCode::Board(code),
            message: message.to_string(),
            hint: Some(code.hint(fields)),
            fields: fields.json(),
            stderr: None,
            lines: None,
        }
    }

    /// This refusal with `hint` in place of its code's hint, for a caller
    /// that knows more than the code.
    #[must_use]
    pub fn with_hint(self, hint: impl Into<String>) -> Self {
        Self {
            hint: Some(hint.into()),
            ..self
        }
    }

    /// This refusal printed in text as `first` and then `rest`, each on a
    /// line of its own, when `rest` holds any line.
    #[must_use]
    pub fn with_lines(self, first: String, rest: Vec<String>) -> Self {
        if rest.is_empty() {
            return self;
        }
        Self {
            lines: Some(Box::new(Lines { first, rest })),
            ..self
        }
    }

    /// A plugin's refusal with its own `code` and `fields`, and no hint.
    pub fn plugin(code: PluginCode, message: String, fields: Map<String, Value>) -> Self {
        Self {
            code: RefusalCode::Plugin(code),
            message,
            hint: None,
            fields,
            stderr: None,
            lines: None,
        }
    }

    /// Records that Board's credential scan has read every text of this
    /// refusal, as it is now, and found nothing in it.
    pub fn mark_scanned(&self) {
        let fingerprint = self.fingerprint();
        if let Ok(mut scanned) = SCANNED.lock() {
            scanned.insert(fingerprint);
        }
    }

    /// Whether Board's credential scan read this refusal as it is now and
    /// found nothing, so printing it prints nothing that scan has not read.
    pub fn is_scanned(&self) -> bool {
        let fingerprint = self.fingerprint();
        SCANNED
            .lock()
            .is_ok_and(|scanned| scanned.contains(&fingerprint))
    }

    /// A hash of every text the refusal prints.
    fn fingerprint(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::hash::DefaultHasher::new();
        self.code.as_str().hash(&mut hasher);
        self.message.hash(&mut hasher);
        self.hint.hash(&mut hasher);
        Value::Object(self.fields.clone())
            .to_string()
            .hash(&mut hasher);
        self.stderr.hash(&mut hasher);
        if let Some(lines) = &self.lines {
            lines.first.hash(&mut hasher);
            lines.rest.hash(&mut hasher);
        }
        hasher.finish()
    }
}

/// `text` with each control character escaped as Rust's debug format
/// escapes it, as a fault's pointer is escaped, and each Unicode format
/// character (category Cf), such as U+202E, which reverses the text after
/// it, written as `\u{202e}`, as crumbkit escapes a refusal's `error:`
/// message, and the line and paragraph separators U+2028 and U+2029
/// written the same way, so text from a record or a schema, such as a
/// property name or a description, never starts a line of its own in a
/// refusal or reorders or hides the text around it. Each backslash right before an escaped
/// character is doubled, as Rust's debug format writes a backslash, so a
/// reader of the text takes each escape as it was written: `\` and a NUL
/// read `\\\0`, never `\\0`, which reads as an escaped backslash and a
/// `0`. A credential scan of the printed text, such as the one `board
/// check` runs, then sees a key after the escape start a word.
pub fn controls_escaped(text: &str) -> String {
    let escaped = |character: char| {
        character.is_control()
            || is_format(character)
            || matches!(character, '\u{2028}' | '\u{2029}')
    };
    if !text.chars().any(escaped) {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    // The backslashes of the record's text just written, none an escape's.
    let mut slashes = 0;
    for character in text.chars() {
        if escaped(character) {
            out.extend(std::iter::repeat_n('\\', slashes));
            if character.is_control() {
                out.extend(character.escape_debug());
            } else {
                out.extend(character.escape_default());
            }
            slashes = 0;
        } else {
            slashes = if character == '\\' { slashes + 1 } else { 0 };
            out.push(character);
        }
    }
    out
}

/// Whether `character` is in Unicode general category Cf, a format
/// character.
fn is_format(character: char) -> bool {
    let point = u32::from(character);
    FORMAT
        .binary_search_by(|&(first, last)| {
            if last < point {
                std::cmp::Ordering::Less
            } else if first > point {
                std::cmp::Ordering::Greater
            } else {
                std::cmp::Ordering::Equal
            }
        })
        .is_ok()
}

/// The code-point ranges of general category Cf in Unicode 16.0, sorted,
/// with the first and last code point of each: the table crumbkit 0.6
/// escapes a refusal's message with, which it does not export. The
/// standard library has no test for the category.
const FORMAT: &[(u32, u32)] = &[
    (0x00AD, 0x00AD),
    (0x0600, 0x0605),
    (0x061C, 0x061C),
    (0x06DD, 0x06DD),
    (0x070F, 0x070F),
    (0x0890, 0x0891),
    (0x08E2, 0x08E2),
    (0x180E, 0x180E),
    (0x200B, 0x200F),
    (0x202A, 0x202E),
    (0x2060, 0x2064),
    (0x2066, 0x206F),
    (0xFEFF, 0xFEFF),
    (0xFFF9, 0xFFFB),
    (0x110BD, 0x110BD),
    (0x110CD, 0x110CD),
    (0x13430, 0x1343F),
    (0x1BCA0, 0x1BCA3),
    (0x1D173, 0x1D17A),
    (0xE0001, 0xE0001),
    (0xE0020, 0xE007F),
];

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use serde_json::json;

    use super::*;
    use crate::{Found, Known, Lined, ObjectId};

    fn generic(code: Code) -> String {
        code.hint(&Fields::default())
    }

    #[test]
    fn a_refusal_with_a_board_code_carries_that_codes_hint_filled_from_its_fields() {
        let fields = Fields::at(&"/tasks/t9".parse().unwrap());
        for code in Code::ALL {
            let refusal = Refusal::new(code, "nothing is at /tasks/t9", &fields);
            assert_eq!(refusal.code.as_str(), code.as_str());
            assert_eq!(refusal.hint, Some(code.hint(&fields)));
            assert_eq!(refusal.fields, fields.json());
        }
        let missing = Fields {
            ancestor: Some("/tasks".parse().unwrap()),
            ..fields
        };
        let refusal = Refusal::new(Code::PathNotFound, "nothing is at /tasks/t9", &missing);
        assert_eq!(
            refusal.hint.as_deref(),
            Some("run `board ls /tasks` to see what is there; paths leave out `.json`")
        );
        assert_eq!(
            Value::Object(refusal.fields),
            json!({ "path": "/tasks/t9", "ancestor": "/tasks" })
        );
    }

    #[test]
    fn a_path_refusal_that_names_a_directory_has_a_hint_about_that_directory() {
        let beneath = Fields {
            directory: Some("Projects".to_owned()),
            ..Fields::at(&"/Projects/q".parse().unwrap())
        };
        assert_eq!(
            Code::PathCaseCollision.hint(&beneath),
            "move any files in `Projects` beneath the spelling the message names, then write there"
        );
        assert_eq!(
            Code::PathMalformed.hint(&beneath),
            "the logical path beneath `Projects` would be over 4096 bytes; write to a path with fewer or shorter segments, or link to a shallower target"
        );
    }

    #[test]
    fn a_merge_conflict_at_a_path_hints_checking_that_path_and_one_at_none_hints_a_placeholder() {
        assert_eq!(
            Code::JsonMergeConflict.hint(&Fields::at(&"/tasks/t".parse().unwrap())),
            "resolve the git merge conflict in the file, then run `board check /tasks/t`"
        );
        assert_eq!(
            Code::JsonMergeConflict.hint(&Fields::default()),
            "resolve the git merge conflict in the file, then run `board check <path>`"
        );
    }

    #[test]
    fn a_path_refusal_that_names_no_directory_has_the_generic_hint() {
        let at = Fields::at(&"/Projects/q".parse().unwrap());
        assert_eq!(
            Code::PathCaseCollision.hint(&at),
            "rename one of the names that differ only in case; a macOS working tree cannot hold both"
        );
        assert_eq!(
            Code::PathMalformed.hint(&at),
            "a logical path starts with `/`, leaves out `.json`, has no empty, `.` or `..` segment, and holds no invisible character such as U+202E"
        );
    }

    #[test]
    fn a_put_through_a_named_mount_hints_updating_it_and_one_naming_none_has_the_generic_hint() {
        assert_eq!(
            Code::PutThroughMount.hint(&Fields::at(&"/vendor/m".parse().unwrap())),
            "write in the mounted repository and run `board mount update /vendor/m`; a put writes through one mount whose board commits its puts and whose HEAD is on the branch the mount follows"
        );
        assert_eq!(
            Code::PutThroughMount.hint(&Fields::default()),
            "write in the mounted repository and run `board mount update <path>`; a put writes through one mount whose board commits its puts and whose HEAD is on the branch the mount follows"
        );
    }

    #[test]
    fn a_refusal_that_names_a_schema_hints_at_that_file_and_one_without_has_the_generic_hint() {
        let schema = Fields {
            schema: Some(".board/types/lr/note/v1.schema.json".to_owned()),
            ..Fields::at(&"/notes/a".parse().unwrap())
        };
        assert_eq!(
            Code::RepoUnreadable.hint(&schema),
            "check that `.board/types/lr/note/v1.schema.json` can be read, then run the command again"
        );
        assert_eq!(
            Code::RepoUnreadable.hint(&Fields::at(&"/notes/a".parse().unwrap())),
            "run the command again, because a file may have changed while it was read; if it fails again, check that git can read the repository, for example with `git fsck`"
        );
        assert_eq!(
            Code::SchemaInvalid.hint(&schema),
            "fix the schema at `.board/types/lr/note/v1.schema.json` so it compiles as JSON Schema 2020-12; `board check /.board/types` says what failed"
        );
        assert_eq!(
            Code::SchemaInvalid.hint(&Fields::at(&"/notes/a".parse().unwrap())),
            "fix the schema so it compiles as JSON Schema 2020-12; the message says what failed"
        );
    }

    #[test]
    fn a_stale_refusal_hints_the_expect_that_matches_what_it_found() {
        let blob = ObjectId::Sha1([1; 20]);
        let stale = |found| Fields {
            found: Some(found),
            ..Fields::at(&"/tasks/a".parse().unwrap())
        };
        assert_eq!(
            Code::PutStale.hint(&stale(Found::Blob(blob))),
            format!(
                "read the record again with `board get /tasks/a`, reapply your change, and put it with `board put /tasks/a --expect {blob}`"
            )
        );
        assert_eq!(
            Code::PutStale.hint(&stale(Found::Nothing)),
            "nothing is at /tasks/a; put it as a new file with `board put /tasks/a --expect none`"
        );
        assert_eq!(
            Code::PutStale.hint(&Fields::at(&"/tasks/a".parse().unwrap())),
            Code::PutStale.hint(&Fields::default())
        );
    }

    #[test]
    fn a_put_refusal_that_lists_refused_lines_has_the_batch_hint_and_one_without_has_its_own() {
        let line = Lined::new(2, Code::PutStale, "it holds nothing", Fields::default());
        let batch = Fields {
            refusals: vec![line],
            ..Fields::default()
        };
        let refused = Refusal::new(Code::PutStale, "the batch is refused", &batch);
        assert_eq!(
            refused.fields["refusals"],
            json!([{"line": 2, "code": "board::put::stale", "message": "it holds nothing"}])
        );
        for code in [Code::PutInvalid, Code::PutStale] {
            assert_eq!(
                code.hint(&batch),
                "fix each line listed, then send the whole batch again; nothing was written"
            );
            assert_eq!(code.hint(&Fields::default()), generic(code));
        }
        assert_eq!(Code::JsonParse.hint(&batch), generic(Code::JsonParse));
    }

    #[test]
    fn a_query_refusal_that_names_the_names_there_are_has_a_hint_that_lists_them() {
        let known = |known: Known| Fields {
            known: Some(known),
            ..Fields::default()
        };
        let tables = known(Known::Tables(vec![
            "entries".to_owned(),
            "records".to_owned(),
        ]));
        assert_eq!(
            Code::QueryInvalid.hint(&tables),
            "the tables and views are entries, records; `board query --help` describes them"
        );
        let columns = known(Known::Columns(BTreeMap::from([
            ("blobs".to_owned(), vec!["blob".to_owned()]),
            (
                "entries".to_owned(),
                vec!["path".to_owned(), "logical".to_owned()],
            ),
        ])));
        assert_eq!(
            Code::QueryInvalid.hint(&columns),
            "the columns are blobs: blob; entries: path, logical"
        );
        assert_eq!(
            Code::QueryInvalid.hint(&known(Known::Columns(BTreeMap::new()))),
            "run `board query \"SELECT name, sql FROM sqlite_master\"` for every table and its columns"
        );
        let refusal = Refusal::new(Code::QueryInvalid, "no such table: entires", &tables);
        assert!(!refusal.fields.contains_key("refusals"));
        assert_eq!(refusal.hint, Some(Code::QueryInvalid.hint(&tables)));
        assert_eq!(refusal.fields, tables.json());
    }

    #[test]
    fn a_query_refusal_that_names_no_names_has_the_generic_hint() {
        assert_eq!(
            Code::QueryInvalid.hint(&Fields::default()),
            "fix the statement as the message describes; Board runs one read-only SQL statement, and `board query --help` lists the tables"
        );
    }

    #[test]
    fn a_refusal_marked_scanned_stays_so_only_while_its_texts_are_unchanged() {
        let fields = Fields::at(&"/tasks/t9.json".parse().unwrap());
        let refusal = Refusal::new(
            Code::PathNotFound,
            "nothing is at /tasks/t9.json?scan",
            &fields,
        );
        assert!(!refusal.is_scanned());
        refusal.mark_scanned();
        assert!(refusal.is_scanned());
        let lined = refusal
            .clone()
            .with_lines("first".to_owned(), vec!["AKIA".to_owned()]);
        assert!(!lined.is_scanned());
        let hinted = refusal.clone().with_hint("run ./fix.sh");
        assert!(!hinted.is_scanned());
        let mut changed = refusal;
        changed.message.push_str(" AKIA");
        assert!(!changed.is_scanned());
    }

    #[test]
    fn a_refusal_given_a_hint_carries_it_in_place_of_its_codes_hint_and_keeps_the_rest() {
        let fields = Fields::at(&"/tasks/t9.json".parse().unwrap());
        let refusal = Refusal::new(Code::PathNotFound, "nothing is at /tasks/t9.json", &fields);
        let hinted = refusal.clone().with_hint("try `board ls /tasks/t9`");
        assert_eq!(hinted.hint.as_deref(), Some("try `board ls /tasks/t9`"));
        assert_eq!(
            Refusal {
                hint: refusal.hint.clone(),
                ..hinted
            },
            refusal
        );
    }

    #[test]
    fn a_refusal_with_a_plugin_code_has_no_hint_and_keeps_the_plugins_code_and_fields() {
        let fields = Map::from_iter([
            ("due".to_owned(), json!("2026-10-06")),
            ("refusals".to_owned(), json!([{"line": 1}])),
        ]);
        let tasks = "tasks".parse().unwrap();
        let refusal = Refusal::plugin(
            PluginCode::parse(&tasks, "tasks::due::past".to_owned()).unwrap(),
            "the date is past".to_owned(),
            fields.clone(),
        );
        assert_eq!(refusal.code.as_str(), "tasks::due::past");
        assert_eq!(refusal.hint, None);
        assert_eq!(refusal.fields, fields);
        assert_eq!(refusal.stderr, None);
    }

    #[test]
    fn a_format_character_is_escaped_as_crumbkit_escapes_a_refusals_message() {
        // crumbkit 0.6 escapes each control and Unicode format character
        // (category Cf) of an `error:` message with `char::escape_default`.
        assert_eq!(
            controls_escaped("a\u{202e}b\u{200b}c\u{feff}d\u{e0001}e\u{ad}"),
            r"a\u{202e}b\u{200b}c\u{feff}d\u{e0001}e\u{ad}"
        );
        // A backslash right before one is doubled, as before a control
        // character, and a character outside Cc and Cf stays as written.
        assert_eq!(
            controls_escaped("\\\u{202e}\u{a0}é"),
            "\\\\\\u{202e}\u{a0}é"
        );
    }

    #[test]
    fn a_line_or_paragraph_separator_is_escaped_as_a_format_character_is() {
        // U+2028 and U+2029 are in neither Cc nor Cf, and a viewer may
        // start a line at either.
        assert_eq!(
            controls_escaped("a\u{2028}b\u{2029}c"),
            r"a\u{2028}b\u{2029}c"
        );
        assert_eq!(controls_escaped("\\\u{2028}"), r"\\\u{2028}");
    }
}
