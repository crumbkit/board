//! How deep plugin code's source nests, found before it is parsed.
//!
//! starlark's parser, its compiler and the drop of its syntax tree recurse
//! once for each level of the tree, so source that nests deep enough
//! overflows the stack of whichever thread parses or compiles it, and the
//! 256 KiB source limit allows about 128,000 levels. [`deepest`] reads the
//! source once, without parsing it, and gives an upper bound of the tree's
//! depth at each token:
//!
//! - each enclosing bracket, and each operator character, keyword
//!   operator (`and`, `or`, `not`, `in`, `is`, `if`, `else`, `for`, and
//!   `lambda`, which counts four) or `.` since
//!   the last comma at that bracket level, because a chain such as `1+1+1`
//!   or `-(-(-x))` or `f()()` nests one level for each;
//! - each indented block enclosing the line, and each `elif` before it in
//!   its `if`, since an `elif` nests the rest of the chain inside the
//!   `else` of the one before.
//!
//! It skips strings and comments. The bound counts some tokens that do not
//! nest, such as `=` in a keyword argument, so it overstates the depth
//! rather than missing any; ordinary code stays far below [`MAX_NESTING`].
//! This is a scan, not a lexer: it misses nothing that nests, but it does
//! not check that the source is valid, which the parser does next.

/// The most levels plugin code's source may nest, as [`deepest`] counts
/// them. The schedules plugin's main.star reaches 20. At this limit, in
/// every shape `tests/source_depth.rs` builds, parsing and `board plugin
/// check` take at most about 470 KiB of stack and a call about 1.4 MiB, in
/// a debug or a release build, so the caller's thread and the 8 MiB worker
/// keep ample stack.
pub(crate) const MAX_NESTING: usize = 100;

/// Keywords that nest the expression after them; `lambda` counts
/// [`LAMBDA_LEVELS`].
const NESTING_WORDS: [&str; 8] = ["and", "or", "not", "in", "is", "if", "else", "for"];

/// The levels a `lambda` counts. Compiling one nests a whole function
/// scope, which takes about four times the stack of a bracket.
const LAMBDA_LEVELS: usize = 4;

/// Characters that make up operators, each of which nests once.
const OPERATOR: &[u8] = b"+-*/%&|^~<>=!@.";

/// The first line, 1-based, at which `source` nests more than `limit`
/// levels as this module counts them, with the depth it reached there.
pub(crate) fn deepest(source: &str, limit: usize) -> Option<(usize, usize)> {
    let mut scan = Scan::new(source.as_bytes());
    scan.run(limit)
}

/// One indented block: its column and the `elif`s its current `if` has had.
#[derive(Clone, Copy)]
struct Block {
    column: usize,
    elifs: usize,
}

struct Scan<'a> {
    text: &'a [u8],
    at: usize,
    line: usize,
    /// The chain since the last comma at each open bracket level, the
    /// statement's own level first.
    chains: Vec<usize>,
    /// The levels the open brackets and chains add, summed.
    open: usize,
    blocks: Vec<Block>,
    /// The levels the blocks add, summed.
    indented: usize,
    /// Whether the next token starts a logical line.
    line_start: bool,
}

impl<'a> Scan<'a> {
    fn new(text: &'a [u8]) -> Self {
        Self {
            text,
            at: 0,
            line: 1,
            chains: vec![0],
            open: 0,
            blocks: vec![Block {
                column: 0,
                elifs: 0,
            }],
            indented: 0,
            line_start: true,
        }
    }

    fn peek(&self, ahead: usize) -> Option<u8> {
        self.text.get(self.at + ahead).copied()
    }

    fn run(&mut self, limit: usize) -> Option<(usize, usize)> {
        while self.at < self.text.len() {
            if self.line_start {
                self.indent();
                if self.at >= self.text.len() {
                    break;
                }
            }
            self.token();
            let depth = self.indented + self.open;
            if depth > limit {
                return Some((self.line, depth));
            }
        }
        None
    }

    /// Reads the indentation of a logical line, skipping blank and comment
    /// lines, and adjusts the blocks.
    fn indent(&mut self) {
        loop {
            let mut column = 0;
            while let Some(byte @ (b' ' | b'\t' | b'\x0c')) = self.peek(0) {
                column += if byte == b'\t' { 8 - column % 8 } else { 1 };
                self.at += 1;
            }
            match self.peek(0) {
                Some(b'\n' | b'\r') => self.newline(),
                Some(b'#') => self.comment(),
                None => return,
                Some(_) => {
                    self.block(column);
                    self.line_start = false;
                    return;
                }
            }
        }
    }

    fn block(&mut self, column: usize) {
        while self.blocks.len() > 1 && self.blocks.last().is_some_and(|b| b.column > column) {
            if let Some(left) = self.blocks.pop() {
                self.indented -= 1 + left.elifs;
            }
        }
        if self.blocks.last().is_some_and(|b| b.column < column) {
            self.blocks.push(Block { column, elifs: 0 });
            self.indented += 1;
        }
        let word = self.word_here();
        if let Some(block) = self.blocks.last_mut() {
            match word {
                b"elif" => {
                    block.elifs += 1;
                    self.indented += 1;
                }
                b"else" => {}
                _ => {
                    self.indented -= block.elifs;
                    block.elifs = 0;
                }
            }
        }
    }

    /// The identifier that starts at the current byte, or nothing.
    fn word_here(&self) -> &'a [u8] {
        let rest = &self.text[self.at..];
        let end = rest
            .iter()
            .position(|byte| !(byte.is_ascii_alphanumeric() || *byte == b'_'))
            .unwrap_or(rest.len());
        &rest[..end]
    }

    fn newline(&mut self) {
        if self.peek(0) == Some(b'\r') && self.peek(1) == Some(b'\n') {
            self.at += 1;
        }
        self.at += 1;
        self.line += 1;
    }

    fn comment(&mut self) {
        while let Some(byte) = self.peek(0) {
            if byte == b'\n' || byte == b'\r' {
                return;
            }
            self.at += 1;
        }
    }

    fn chain(&mut self) {
        self.chain_by(1);
    }

    fn chain_by(&mut self, levels: usize) {
        if let Some(chain) = self.chains.last_mut() {
            *chain += levels;
            self.open += levels;
        }
    }

    fn token(&mut self) {
        let Some(byte) = self.peek(0) else { return };
        match byte {
            b'\n' | b'\r' => {
                self.newline();
                if self.chains.len() == 1 {
                    self.open -= self.chains[0];
                    self.chains[0] = 0;
                    self.line_start = true;
                }
            }
            b'\\' => {
                // A line continuation, or a stray backslash the parser
                // refuses.
                self.at += 1;
                if matches!(self.peek(0), Some(b'\n' | b'\r')) {
                    self.newline();
                }
            }
            b'#' => self.comment(),
            b'\'' | b'"' => self.string(byte),
            b'(' | b'[' | b'{' => {
                self.at += 1;
                self.chain();
                self.chains.push(0);
            }
            b')' | b']' | b'}' => {
                self.at += 1;
                if self.chains.len() > 1
                    && let Some(chain) = self.chains.pop()
                {
                    self.open -= chain;
                }
            }
            b',' | b';' => {
                self.at += 1;
                if let Some(chain) = self.chains.last_mut() {
                    self.open -= *chain;
                    *chain = 0;
                }
            }
            byte if OPERATOR.contains(&byte) => {
                self.at += 1;
                self.chain();
            }
            byte if byte.is_ascii_alphanumeric() || byte == b'_' => {
                let word = self.word_here();
                self.at += word.len();
                if word == b"lambda" {
                    self.chain_by(LAMBDA_LEVELS);
                } else if NESTING_WORDS
                    .iter()
                    .any(|nesting| nesting.as_bytes() == word)
                {
                    self.chain();
                }
            }
            _ => self.at += 1,
        }
    }

    /// Skips a string that opens with `quote` at the current byte, single
    /// or triple quoted; a backslash escapes the byte after it.
    fn string(&mut self, quote: u8) {
        let triple = self.peek(1) == Some(quote) && self.peek(2) == Some(quote);
        self.at += if triple { 3 } else { 1 };
        while let Some(byte) = self.peek(0) {
            match byte {
                b'\\' => {
                    self.at += 1;
                    if matches!(self.peek(0), Some(b'\n' | b'\r')) {
                        self.newline();
                    } else {
                        self.at += 1;
                    }
                }
                b'\n' | b'\r' if !triple => return,
                b'\n' | b'\r' => self.newline(),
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
