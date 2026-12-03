//! Board's JSON writer for a run's values: [`measure`] writes a value's
//! JSON into a counter that refuses once a limit of the run passes, and
//! every conversion of a run's value to JSON goes through it first.

use std::cell::Cell;
use std::io;

use starlark::values::Value;
use starlark::values::memory_limit::memory_used;

use super::{Budget, CLOCK_EVERY, CURRENT, MAX_DEPTH, Over};

/// Counts the bytes serde writes, refusing once a limit passes.
struct Counter<'a> {
    budget: Option<&'a Budget>,
    limit: usize,
    /// The bytes the heap cap leaves once the heap and the JSON the run
    /// holds are counted; neither grows while a value is measured.
    room: usize,
    bytes: usize,
    clock_at: usize,
    over: Option<Over>,
}

impl Counter<'_> {
    fn refuse(&mut self, over: Over) -> io::Error {
        self.over = Some(over);
        io::Error::other("a limit of the run passed")
    }
}

impl io::Write for Counter<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.bytes = self.bytes.saturating_add(buf.len());
        if self.bytes > self.limit {
            let (bytes, limit) = (self.bytes, self.limit);
            return Err(self.refuse(Over::Output { bytes, limit }));
        }
        if self.bytes > self.room {
            return Err(self.refuse(Over::Memory));
        }
        if let Some(budget) = self.budget
            && self.bytes >= self.clock_at
        {
            self.clock_at = self.bytes.saturating_add(CLOCK_EVERY);
            if budget.passed() {
                return Err(self.refuse(Over::Deadline));
            }
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Bytes `json.decode` may build in Rust for each byte of text before the
/// heap is charged: a short element such as `0,` becomes a 32-byte
/// `serde_json::Value`, then a Starlark value.
const PARSE_BYTES: usize = 16;

/// The bytes the heap cap leaves this thread's run once the heap and the
/// JSON the run holds are counted, or no limit outside a run.
fn room(budget: Option<&Budget>) -> usize {
    budget.map_or(usize::MAX, |budget| {
        let used = memory_used().saturating_add(budget.held.get());
        budget.heap_bytes.saturating_sub(used)
    })
}

/// Refuses, as [`measure`] refuses for the heap cap, JSON text of `bytes`
/// whose parse could pass the room the heap cap leaves, before it is
/// parsed, so the buffers parsing builds stay near the cap.
pub(crate) fn parsable(bytes: usize) -> starlark::Result<()> {
    let budget = CURRENT.with(|current| current.borrow().clone());
    if bytes.saturating_mul(PARSE_BYTES) <= room(budget.as_deref()) {
        return Ok(());
    }
    if let Some(budget) = &budget {
        budget.over.set(Some(Over::Memory));
        budget.refused.set(true);
    }
    Err(starlark::Error::new_other(Refused(Over::Memory)))
}

/// Counts `bytes` that this thread's run now holds outside the heap, such
/// as a printed line, against its heap cap. When the heap and what the run
/// already holds leave too little room, it holds nothing and refuses as
/// [`measure`] refuses for the heap cap.
pub(crate) fn hold_within(bytes: usize) -> starlark::Result<()> {
    let Some(budget) = CURRENT.with(|current| current.borrow().clone()) else {
        return Ok(());
    };
    if bytes <= room(Some(&budget)) {
        budget.held.set(budget.held.get().saturating_add(bytes));
        return Ok(());
    }
    budget.over.set(Some(Over::Memory));
    budget.refused.set(true);
    Err(starlark::Error::new_other(Refused(Over::Memory)))
}

/// Compact JSON that refuses to open a list or dict more than [`MAX_DEPTH`]
/// levels deep, so the serializer never recurses past it.
struct Depth<'a> {
    levels: usize,
    deep: &'a Cell<bool>,
}

impl Depth<'_> {
    fn open<W: ?Sized + io::Write>(&mut self, writer: &mut W, bracket: &[u8]) -> io::Result<()> {
        self.levels += 1;
        if self.levels > MAX_DEPTH {
            self.deep.set(true);
            return Err(io::Error::other("the value nests too deep"));
        }
        writer.write_all(bracket)
    }

    fn close<W: ?Sized + io::Write>(&mut self, writer: &mut W, bracket: &[u8]) -> io::Result<()> {
        self.levels -= 1;
        writer.write_all(bracket)
    }
}

impl serde_json::ser::Formatter for Depth<'_> {
    fn begin_array<W: ?Sized + io::Write>(&mut self, writer: &mut W) -> io::Result<()> {
        self.open(writer, b"[")
    }

    fn end_array<W: ?Sized + io::Write>(&mut self, writer: &mut W) -> io::Result<()> {
        self.close(writer, b"]")
    }

    fn begin_object<W: ?Sized + io::Write>(&mut self, writer: &mut W) -> io::Result<()> {
        self.open(writer, b"{")
    }

    fn end_object<W: ?Sized + io::Write>(&mut self, writer: &mut W) -> io::Result<()> {
        self.close(writer, b"}")
    }
}

/// How many bytes `value` takes as compact JSON, or the limit it passed
/// first: `limit` bytes, the heap cap counting the heap, the JSON the run
/// holds and these bytes, the deadline, or [`MAX_DEPTH`] levels of nesting,
/// which is checked before each level is entered. A refusal is remembered in the
/// thread's budget. A value JSON cannot hold, such as a function, gives
/// `Ok(None)`; the caller's conversion then says why.
pub(crate) fn measure(value: Value, limit: usize) -> Result<Option<usize>, Over> {
    let budget = CURRENT.with(|current| current.borrow().clone());
    let room = room(budget.as_deref());
    let mut counter = Counter {
        budget: budget.as_deref(),
        limit,
        room,
        bytes: 0,
        clock_at: 0,
        over: None,
    };
    let deep = Cell::new(false);
    let written = {
        let formatter = Depth {
            levels: 0,
            deep: &deep,
        };
        let mut serializer = serde_json::Serializer::with_formatter(&mut counter, formatter);
        serde::Serialize::serialize(&value, &mut serializer)
    };
    if deep.get() {
        counter.over = Some(Over::Depth { limit: MAX_DEPTH });
    }
    match (counter.over, written) {
        (Some(over), _) => {
            if let Some(budget) = &budget {
                budget.over.set(Some(over));
                budget.refused.set(true);
            }
            Err(over)
        }
        (None, Ok(())) => Ok(Some(counter.bytes)),
        (None, Err(_)) => Ok(None),
    }
}

/// `value` as a JSON value, measured first as [`measure`] measures it
/// within `limit` bytes, so the conversion cannot pass a limit of the run
/// or overflow the stack. `Err` is the limit it passed, and `Ok(Err(text))`
/// says why JSON cannot hold the value, such as a function. Every
/// conversion of a run's value to JSON goes through here or [`encode`].
pub(crate) fn converted(
    value: Value,
    limit: usize,
) -> Result<Result<serde_json::Value, String>, Over> {
    measure(value, limit)?;
    Ok(value.to_json_value().map_err(|error| error.to_string()))
}

/// [`converted`] with no byte limit of its own, for a builtin, whose
/// refusal ends the run.
pub(crate) fn json_value(value: Value) -> starlark::Result<Result<serde_json::Value, String>> {
    converted(value, usize::MAX).map_err(|over| starlark::Error::new_other(Refused(over)))
}

/// `value` as compact JSON text, refused as [`measure`] refuses, for
/// `json.encode`.
pub(crate) fn encode(value: Value) -> starlark::Result<String> {
    measure(value, usize::MAX).map_err(|over| starlark::Error::new_other(Refused(over)))?;
    value
        .to_json()
        .map_err(|error| starlark::Error::new_other(Unencodable(error.to_string())))
}

/// A value whose JSON passed a limit of the run.
#[derive(Debug, thiserror::Error)]
#[error("{}", over_text(*.0))]
pub(crate) struct Refused(pub(crate) Over);

/// A value JSON cannot hold, such as a function.
#[derive(Debug, thiserror::Error)]
#[error("{0}")]
struct Unencodable(String);

/// What a refusal of `over` says, before the run replaces it with its own.
fn over_text(over: Over) -> String {
    match over {
        Over::Output { bytes, limit } => {
            format!("the value's JSON passed {bytes} bytes, over its limit of {limit} bytes")
        }
        Over::Memory => "the value's JSON would pass the plugin code's memory limit".to_owned(),
        Over::Deadline => "the plugin code ran past its deadline or its ceiling".to_owned(),
        Over::Depth { limit } => format!("the value nests more than {limit} levels deep"),
    }
}
