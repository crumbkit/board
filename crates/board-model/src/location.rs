//! Where a resolution ends (docs/architecture/paths.md, Pointers: links and mounts).

use std::fmt;
use std::path::PathBuf;

use crate::path::LogicalPath;

/// A git object id. Holding the bytes makes every value well formed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ObjectId {
    Sha1([u8; 20]),
    Sha256([u8; 32]),
}

impl ObjectId {
    /// The id spelled by 40 or 64 lowercase hex digits. It is decoded in
    /// place, since a warm refresh decodes one for each of tens of
    /// thousands of index rows.
    pub fn from_hex(hex: &str) -> Option<Self> {
        match hex.len() {
            40 => decode(hex.as_bytes()).map(Self::Sha1),
            64 => decode(hex.as_bytes()).map(Self::Sha256),
            _ => None,
        }
    }

    pub fn as_bytes(&self) -> &[u8] {
        match self {
            Self::Sha1(bytes) => bytes,
            Self::Sha256(bytes) => bytes,
        }
    }
}

/// The `N` bytes that `2 * N` lowercase hex digits spell. Every digit is
/// decoded before any is judged, so the loop has no early exit to slow it.
fn decode<const N: usize>(hex: &[u8]) -> Option<[u8; N]> {
    // A digit's value, and whether it is a lowercase hex digit.
    let digit = |byte: u8| {
        let (decimal, letter) = (byte.wrapping_sub(b'0'), byte.wrapping_sub(b'a'));
        if decimal < 10 {
            (decimal, true)
        } else {
            (letter.wrapping_add(10), letter < 6)
        }
    };
    let mut bytes = [0u8; N];
    let mut valid = hex.len() == 2 * N;
    for (byte, &[high, low]) in bytes.iter_mut().zip(hex.as_chunks::<2>().0) {
        let ((high, high_valid), (low, low_valid)) = (digit(high), digit(low));
        valid &= high_valid & low_valid;
        *byte = (high << 4) | (low & 0xf);
    }
    valid.then_some(bytes)
}

impl fmt::Display for ObjectId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        const DIGITS: &[u8; 16] = b"0123456789abcdef";
        let mut hex = [0u8; 64];
        let bytes = self.as_bytes();
        for (at, byte) in bytes.iter().enumerate() {
            hex[2 * at] = DIGITS[usize::from(byte >> 4)];
            hex[2 * at + 1] = DIGITS[usize::from(byte & 0xf)];
        }
        // Only ASCII digits were written.
        formatter.write_str(std::str::from_utf8(&hex[..2 * bytes.len()]).map_err(|_| fmt::Error)?)
    }
}

/// What a board is read from.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Source {
    /// The checked-out files, uncommitted edits included.
    WorkingTree,
    /// The tree of this commit.
    Commit(ObjectId),
}

/// One repository read from one source.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Board {
    /// The repository's canonical working directory.
    pub repository: PathBuf,
    pub source: Source,
}

/// What a path resolves to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Object {
    Blob(ObjectId),
    Directory,
}

/// The end of a resolution. Its identity is its board and physical path.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Location {
    pub board: Board,
    /// The path inside the board's tree, `/`-separated, empty for the root.
    pub path: String,
    pub object: Object,
    /// Each pointer followed to get here, in order.
    pub pointers: Vec<Location>,
    /// The ref a mount pointer follows, as its record names it. Only a mount
    /// in another Location's `pointers` has one. It sits on every Location
    /// because `pointers` holds Locations, and a separate pointer type
    /// would change every reader of `pointers`.
    pub follow: Option<String>,
}

impl Location {
    /// The path that names this Location from the root board, with every
    /// link replaced by its target and every mount point kept
    /// (docs/architecture/paths.md, Pointers: links and mounts). A pointer is a
    /// mount exactly when what follows it is in another board, since links
    /// stay inside theirs. `None` only if a physical path is not a valid
    /// logical one, which resolution never produces.
    pub fn display_path(&self) -> Option<LogicalPath> {
        let mut segments: Vec<&str> = Vec::new();
        let next_boards = self
            .pointers
            .iter()
            .skip(1)
            .chain(std::iter::once(self))
            .map(|step| &step.board);
        for (pointer, next) in self.pointers.iter().zip(next_boards) {
            if pointer.board != *next {
                segments.extend(addressed(&pointer.path, true));
            }
        }
        segments.extend(addressed(
            &self.path,
            matches!(self.object, Object::Blob(_)),
        ));
        format!("/{}", segments.join("/")).parse().ok()
    }

    /// The path of the first mount point this Location was reached
    /// through, from the board the resolution started in; `None` when it
    /// is in that board.
    pub fn mount(&self) -> Option<LogicalPath> {
        self.mounts().into_iter().next()
    }

    /// The path of each mount point this Location was reached through, in
    /// order, from the board the resolution started in.
    pub fn mounts(&self) -> Vec<LogicalPath> {
        self.mounted().into_iter().map(|(path, _)| path).collect()
    }

    /// [`Location::mounts`], each with the board it mounts.
    pub fn mounted(&self) -> Vec<(LogicalPath, &Board)> {
        let next_boards = (self.pointers.iter().skip(1))
            .chain(std::iter::once(self))
            .map(|step| &step.board);
        let mut segments: Vec<&str> = Vec::new();
        let mut found = Vec::new();
        for (pointer, next) in self.pointers.iter().zip(next_boards) {
            if pointer.board != *next {
                segments.extend(addressed(&pointer.path, true));
                let path = format!("/{}", segments.join("/")).parse().ok();
                found.extend(path.map(|path| (path, next)));
            }
        }
        found
    }
}

/// The segments that address the physical `path`: a file's `.json` is
/// dropped, since records are addressed without it.
fn addressed(path: &str, file: bool) -> Vec<&str> {
    let mut segments: Vec<&str> = path
        .split('/')
        .filter(|segment| !segment.is_empty())
        .collect();
    if file && let Some(last) = segments.last_mut() {
        *last = last.strip_suffix(".json").unwrap_or(last);
    }
    segments
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    /// The allocating decoder `from_hex` had before it decoded in place
    /// (617d6235), kept to judge the one that replaced it.
    fn reference_from_hex(hex: &str) -> Option<ObjectId> {
        if !hex
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return None;
        }
        let bytes: Vec<u8> = (0..hex.len())
            .step_by(2)
            .map(|at| u8::from_str_radix(hex.get(at..at + 2)?, 16).ok())
            .collect::<Option<_>>()?;
        if let Ok(sha1) = <[u8; 20]>::try_from(bytes.as_slice()) {
            Some(ObjectId::Sha1(sha1))
        } else {
            <[u8; 32]>::try_from(bytes.as_slice())
                .ok()
                .map(ObjectId::Sha256)
        }
    }

    /// A string of about the length of an id, mostly of lowercase hex
    /// digits, with about one in forty characters one an id never holds: an
    /// uppercase hex letter, a byte just outside either range of digits
    /// (`/`, `:`, `` ` ``, `g`, `@`, `G`), `+` or a two-byte character. So
    /// most strings hold one or two characters the decoder must refuse.
    fn near_hex() -> impl Strategy<Value = String> {
        let hex = prop::sample::select("0123456789abcdef".chars().collect::<Vec<_>>());
        let other = prop::sample::select("ABCDEFG/:`g@+\u{e9}".chars().collect::<Vec<_>>());
        let character = prop_oneof![39 => hex, 1 => other];
        prop::sample::select(vec![39usize, 40, 41, 63, 64, 65]).prop_flat_map(move |length| {
            prop::collection::vec(character.clone(), length)
                .prop_map(|chars| chars.into_iter().collect())
        })
    }

    fn object_id() -> impl Strategy<Value = ObjectId> {
        prop_oneof![
            any::<[u8; 20]>().prop_map(ObjectId::Sha1),
            any::<[u8; 32]>().prop_map(ObjectId::Sha256),
        ]
    }

    proptest! {
        #[test]
        fn an_object_id_decodes_any_string_as_the_allocating_decoder_did(hex in any::<String>()) {
            prop_assert_eq!(ObjectId::from_hex(&hex), reference_from_hex(&hex));
        }

        #[test]
        fn an_object_id_decodes_a_near_hex_string_as_the_allocating_decoder_did(hex in near_hex()) {
            prop_assert_eq!(ObjectId::from_hex(&hex), reference_from_hex(&hex));
        }

        #[test]
        fn an_object_id_parses_from_the_hex_it_displays_as(id in object_id()) {
            prop_assert_eq!(ObjectId::from_hex(&id.to_string()), Some(id));
        }
    }

    #[test]
    fn an_object_id_displays_as_lowercase_hex() {
        let mut bytes = [0u8; 20];
        bytes[0] = 0xab;
        bytes[19] = 0x0f;
        assert_eq!(
            ObjectId::Sha1(bytes).to_string(),
            "ab0000000000000000000000000000000000000f"
        );
        assert_eq!(ObjectId::Sha256([0xff; 32]).to_string(), "f".repeat(64));
    }

    #[test]
    fn an_object_id_parses_from_its_lowercase_hex_and_from_nothing_else() {
        let mut bytes = [0u8; 20];
        bytes[0] = 0xab;
        bytes[19] = 0x0f;
        assert_eq!(
            ObjectId::from_hex("ab0000000000000000000000000000000000000f"),
            Some(ObjectId::Sha1(bytes))
        );
        let sha256 = ObjectId::Sha256(std::array::from_fn(|at| u8::try_from(at * 7).unwrap()));
        assert_eq!(ObjectId::from_hex(&sha256.to_string()), Some(sha256));
        for refused in [
            String::new(),
            "AB0000000000000000000000000000000000000F".to_owned(),
            "ab000000000000000000000000000000000000g0".to_owned(),
            "ab000000000000000000000000000000000000+f".to_owned(),
            "ab00000000000000000000000000000000000f".to_owned(),
            "ab0000000000000000000000000000000000000f0".to_owned(),
            "0".repeat(42),
            "é".repeat(20),
        ] {
            assert_eq!(ObjectId::from_hex(&refused), None, "{refused:?}");
        }
    }

    fn at(path: &str, object: Object) -> Location {
        Location {
            board: Board {
                repository: PathBuf::from("/boards/one"),
                source: Source::WorkingTree,
            },
            path: path.to_owned(),
            object,
            pointers: Vec::new(),
            follow: None,
        }
    }

    #[test]
    fn a_location_names_the_first_mount_it_was_reached_through_and_none_within_its_board() {
        let blob = Object::Blob(ObjectId::Sha1([1; 20]));
        let mut inside = at("tasks/a.md", blob);
        inside.pointers.push(at("docs/link.json", blob));
        assert_eq!(inside.mount(), None);
        let mut through = at("tasks/a.md", blob);
        through.board.repository = PathBuf::from("/boards/two");
        through.pointers.push(at("docs/link.json", blob));
        through.pointers.push(at("repos/team.json", blob));
        assert_eq!(through.mount(), Some("/repos/team".parse().unwrap()));
        let mut nested = through.clone();
        nested.board.repository = PathBuf::from("/boards/three");
        let mut inner = at("lib.json", blob);
        inner.board.repository = PathBuf::from("/boards/two");
        nested.pointers.push(inner);
        let paths: Vec<String> = nested.mounts().iter().map(ToString::to_string).collect();
        assert_eq!(paths, ["/repos/team", "/repos/team/lib"]);
    }

    #[test]
    fn a_file_displays_without_its_json_extension_and_a_directory_as_it_is() {
        let file = at("tasks/a.json", Object::Blob(ObjectId::Sha1([1; 20])));
        assert_eq!(file.display_path(), Some("/tasks/a".parse().unwrap()));
        let directory = at("tasks/a.json", Object::Directory);
        assert_eq!(
            directory.display_path(),
            Some("/tasks/a.json".parse().unwrap())
        );
    }
}
