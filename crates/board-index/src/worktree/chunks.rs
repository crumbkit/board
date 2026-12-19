//! The working tree's rows packed into chunks of about [`CHUNK`] rows, so a
//! warm load reads a few hundred values instead of one row per entry.
//! A chunk is its row count, then each row in path order: its path, its
//! logical path (none, its own, or stored), its code, its blob and its
//! stat. A count or a length is LEB128, and a number is little-endian.

use std::ops::Range;

use board_model::{Code, LogicalPath, ObjectId, Stat};
use board_tree::{Entry, Status};

use super::{Logical, WorktreeRow, own};

/// The rows a chunk is cut to. A refresh splits a chunk that grows past
/// twice this.
pub(super) const CHUNK: usize = 200;

/// The chunk of `keys`, the chunks' first paths in order, whose range holds
/// `path`. The first chunk also holds every path below its first.
pub(super) fn chunk_of(keys: &[String], path: &str) -> usize {
    keys.partition_point(|key| key.as_str() <= path)
        .saturating_sub(1)
}

/// Where the rows of chunk `at` of `keys` are in `entries`, which are in
/// path order.
pub(super) fn range_of(keys: &[String], at: usize, entries: &[&Entry]) -> Range<usize> {
    let below = |key: &String| entries.partition_point(|entry| entry.path < *key);
    let start = if at == 0 {
        0
    } else {
        keys.get(at).map_or(0, below)
    };
    start..keys.get(at + 1).map_or(entries.len(), below)
}

/// The pieces `entries` are cut into: one, or chunks of about [`CHUNK`]
/// rows when there are more than twice that.
pub(super) fn pieces<'a, 'b>(entries: &'a [&'b Entry]) -> std::slice::Chunks<'a, &'b Entry> {
    let count = if entries.len() > 2 * CHUNK {
        entries.len().div_ceil(CHUNK)
    } else {
        1
    };
    entries.chunks(entries.len().div_ceil(count).max(1))
}

fn put_len(out: &mut Vec<u8>, mut value: usize) {
    while value >= 0x80 {
        out.push(0x80 | value.to_le_bytes()[0]);
        value >>= 7;
    }
    out.push(value.to_le_bytes()[0]);
}

fn put_text(out: &mut Vec<u8>, text: &str) {
    put_len(out, text.len());
    out.extend_from_slice(text.as_bytes());
}

/// `entries`, which are in path order, as one chunk.
pub(super) fn encode(entries: &[&Entry]) -> Vec<u8> {
    let mut out = Vec::with_capacity(entries.len() * 128);
    put_len(&mut out, entries.len());
    for entry in entries {
        put_text(&mut out, &entry.path);
        match entry.logical.as_ref().map(LogicalPath::as_str) {
            None => out.push(0),
            Some(logical) if own(&entry.path, logical) => out.push(2),
            Some(logical) => {
                out.push(1);
                put_text(&mut out, logical);
            }
        }
        match entry.status {
            Status::Ok => out.push(0),
            Status::Degraded(code) => {
                out.push(1);
                put_text(&mut out, code.as_str());
            }
        }
        let blob = entry.blob.as_ref().map_or(&[][..], ObjectId::as_bytes);
        put_len(&mut out, blob.len());
        out.extend_from_slice(blob);
        if let Some(stat) = &entry.stat {
            out.push(1);
            out.extend_from_slice(&stat.size.to_le_bytes());
            out.extend_from_slice(&stat.modified_ns.to_le_bytes());
            out.extend_from_slice(&stat.changed_ns.to_le_bytes());
            out.extend_from_slice(&stat.inode.to_le_bytes());
            out.extend_from_slice(&stat.mode.to_le_bytes());
        } else {
            out.push(0);
        }
    }
    out
}

/// A chunk being decoded; each read gives `None` past its end.
struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (head, rest) = self.0.split_first_chunk::<N>()?;
        self.0 = rest;
        Some(*head)
    }

    fn bytes(&mut self, len: usize) -> Option<&'a [u8]> {
        let (head, rest) = self.0.split_at_checked(len)?;
        self.0 = rest;
        Some(head)
    }

    fn byte(&mut self) -> Option<u8> {
        self.take::<1>().map(|[byte]| byte)
    }

    fn len(&mut self) -> Option<usize> {
        let mut value = 0_usize;
        for shift in (0..usize::BITS).step_by(7) {
            let byte = self.byte()?;
            value |= usize::from(byte & 0x7f).checked_shl(shift)?;
            if byte < 0x80 {
                return Some(value);
            }
        }
        None
    }

    fn text(&mut self) -> Option<&'a str> {
        let len = self.len()?;
        std::str::from_utf8(self.bytes(len)?).ok()
    }
}

/// Appends the rows of `chunk` to `rows`, with their paths to `paths`.
/// `None` when the chunk does not decode or its paths do not follow the
/// last row's in order, which the caller takes as a cache miss.
pub(super) fn decode(chunk: &[u8], paths: &mut String, rows: &mut Vec<WorktreeRow>) -> Option<()> {
    let mut reader = Reader(chunk);
    for _ in 0..reader.len()? {
        let path = reader.text()?;
        if rows
            .last()
            .is_some_and(|last| paths[last.path.clone()] >= *path)
        {
            return None;
        }
        let logical = match reader.byte()? {
            0 => Logical::Stored(None),
            1 => Logical::Stored(Some(reader.text()?.to_owned())),
            2 => Logical::Own,
            _ => return None,
        };
        let code = match reader.byte()? {
            0 => None,
            1 => Code::parse(reader.text()?),
            _ => return None,
        };
        let blob = match reader.len()? {
            0 => None,
            20 => Some(ObjectId::Sha1(reader.take()?)),
            32 => Some(ObjectId::Sha256(reader.take()?)),
            _ => return None,
        };
        let stat = match reader.byte()? {
            0 => None,
            1 => Some(Stat {
                size: u64::from_le_bytes(reader.take()?),
                modified_ns: i64::from_le_bytes(reader.take()?),
                changed_ns: i64::from_le_bytes(reader.take()?),
                inode: u64::from_le_bytes(reader.take()?),
                mode: u32::from_le_bytes(reader.take()?),
            }),
            _ => return None,
        };
        rows.push(WorktreeRow {
            path: paths.len()..paths.len() + path.len(),
            logical,
            code,
            blob,
            stat,
        });
        paths.push_str(path);
    }
    reader.0.is_empty().then_some(())
}
