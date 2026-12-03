//! How deep plugin code's source nests, bounded so that no source within
//! the 256 KiB size limit can overflow a stack.
//!
//! starlark's parser descends recursively, and its compiler, its evaluator
//! and the drop of its syntax tree recurse once for each level of the tree.
//! [`Program::parse`](crate::Program::parse) bounds the depth in three
//! steps:
//!
//! 1. [`gate`] reads the source once, without parsing it, and refuses more
//!    than [`MAX_NESTING`] open brackets or a run of more than
//!    [`MAX_NESTING`] prefix operators. These are the shapes on which the
//!    parser spends the most stack for each byte of source: at the size
//!    limit, brackets take up to 226 MiB and a run of `-` 92 MiB, more
//!    than a stack of sane size holds with a wide margin. Both
//!    counts are exact, because a bracket stays open until its own closing
//!    bracket and a run of prefix operators ends only at an operand, so no
//!    separator, such as a comma, resets them.
//! 2. The parser runs on a thread with [`PARSE_STACK`] of stack, sized
//!    from the deepest source the gate passes at the size limit.
//! 3. [`deepest`] walks the parsed tree with an explicit stack, without
//!    recursing, and refuses a tree that nests more than [`MAX_NESTING`]
//!    levels, so the compiler and the evaluator only see trees they can
//!    handle on the caller's thread and on the worker. A refused tree is
//!    dropped on the parse thread.

mod tree;

pub(crate) use tree::deepest;

/// The most levels plugin code's syntax tree may nest, as [`deepest`]
/// counts them, and the most open brackets or prefix operators in a row
/// [`gate`] passes. The schedules plugin's main.star reaches 17 levels. At
/// this limit, in every shape `tests/source_depth.rs` builds, parsing and
/// `board plugin check` fit in 1 MiB of stack and a call in 2 MiB, in a
/// debug or a release build, so the caller's thread and the 8 MiB worker
/// keep ample stack.
pub(crate) const MAX_NESTING: usize = 100;

/// The stack of the thread that parses plugin code. Of the source the gate
/// passes at the 256 KiB size limit, the deepest shapes measured, chains of
/// lambdas in default values, of `elif`s and of conditional expressions,
/// parse within 19 MiB in a debug build and 17 MiB in a release build, as
/// starlark builds at opt-level 3 in both. This is 13 times the larger,
/// and `tests/source_depth.rs` parses each such shape on a quarter of it.
/// The stack is reserved address space; only the pages a parse touches
/// take memory.
pub const PARSE_STACK: usize = 256 << 20;

/// Words after which a `-`, `+` or `~` is a prefix operator, as after any
/// other operator. Every Starlark keyword and reserved word is listed; a
/// name that is none of these ends an operand.
const KEYWORDS: [&str; 33] = [
    "and", "as", "assert", "async", "await", "break", "class", "continue", "def", "del", "elif",
    "else", "except", "finally", "for", "from", "global", "if", "import", "in", "is", "lambda",
    "load", "nonlocal", "not", "or", "pass", "raise", "return", "try", "while", "with", "yield",
];

/// The first line, 1-based, at which `source` has more than `limit`
/// brackets open, or more than `limit` prefix operators in a row: `-`, `+`
/// or `~` where no operand comes before it, or `not` that does not follow
/// an operand as in `a not in b`. It skips strings and comments. It does
/// not check that the source is valid, which the parser does next.
pub(crate) fn gate(source: &str, limit: usize) -> Option<usize> {
    let mut scan = Scan {
        text: source.as_bytes(),
        at: 0,
        line: 1,
        open: 0,
        run: 0,
        after_operand: false,
    };
    scan.run(limit)
}

struct Scan<'a> {
    text: &'a [u8],
    at: usize,
    line: usize,
    /// Brackets open.
    open: usize,
    /// Prefix operators in a row.
    run: usize,
    /// Whether the last token ended an operand: a name, a number, a string
    /// or a closing bracket.
    after_operand: bool,
}

impl<'a> Scan<'a> {
    fn peek(&self, ahead: usize) -> Option<u8> {
        self.text.get(self.at + ahead).copied()
    }

    fn run(&mut self, limit: usize) -> Option<usize> {
        while let Some(byte) = self.peek(0) {
            self.token(byte);
            if self.open > limit || self.run > limit {
                return Some(self.line);
            }
        }
        None
    }

    /// Reads the token that starts with `byte`.
    fn token(&mut self, byte: u8) {
        match byte {
            b'\n' => {
                self.at += 1;
                self.line += 1;
            }
            b' ' | b'\t' | b'\r' | b'\x0c' | b'\\' => self.at += 1,
            b'#' => {
                while self.peek(0).is_some_and(|byte| byte != b'\n') {
                    self.at += 1;
                }
            }
            b'\'' | b'"' => {
                self.string(byte);
                self.operand();
            }
            b'(' | b'[' | b'{' => {
                self.at += 1;
                self.open += 1;
                self.operator();
            }
            b')' | b']' | b'}' => {
                self.at += 1;
                self.open = self.open.saturating_sub(1);
                self.operand();
            }
            b'-' | b'+' | b'~' => {
                self.at += 1;
                self.prefix_or_operator();
            }
            byte if byte.is_ascii_alphanumeric() || byte == b'_' => {
                let word = self.word_here();
                self.at += word.len();
                if word == b"not" {
                    self.prefix_or_operator();
                } else if KEYWORDS.iter().any(|keyword| keyword.as_bytes() == word) {
                    self.operator();
                } else {
                    self.operand();
                }
            }
            byte if byte.is_ascii() => {
                self.at += 1;
                self.operator();
            }
            // A byte of a UTF-8 character outside a string, which the
            // lexer refuses.
            _ => self.at += 1,
        }
    }

    fn operand(&mut self) {
        self.after_operand = true;
        self.run = 0;
    }

    fn operator(&mut self) {
        self.after_operand = false;
        self.run = 0;
    }

    /// A token that is a prefix operator where no operand comes before it,
    /// and a binary operator after one.
    fn prefix_or_operator(&mut self) {
        if self.after_operand {
            self.operator();
        } else {
            self.run += 1;
        }
    }

    /// The identifier or number that starts at the current byte.
    fn word_here(&self) -> &'a [u8] {
        let rest = &self.text[self.at..];
        let end = rest
            .iter()
            .position(|byte| !(byte.is_ascii_alphanumeric() || *byte == b'_'))
            .unwrap_or(rest.len());
        &rest[..end]
    }

    /// Skips a string that opens with `quote` at the current byte, single
    /// or triple quoted; a backslash escapes the byte after it.
    fn string(&mut self, quote: u8) {
        let triple = self.peek(1) == Some(quote) && self.peek(2) == Some(quote);
        self.at += if triple { 3 } else { 1 };
        while let Some(byte) = self.peek(0) {
            match byte {
                b'\\' => {
                    if self.peek(1) == Some(b'\n') {
                        self.line += 1;
                    }
                    self.at += 2;
                }
                b'\n' if !triple => return,
                b'\n' => {
                    self.line += 1;
                    self.at += 1;
                }
                byte if byte == quote => {
                    if !triple {
                        self.at += 1;
                        return;
                    }
                    if self.peek(1) == Some(quote) && self.peek(2) == Some(quote) {
                        self.at += 3;
                        return;
                    }
                    self.at += 1;
                }
                _ => self.at += 1,
            }
        }
    }
}

#[cfg(test)]
mod tests;
