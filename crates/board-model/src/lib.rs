//! Board's pure types and decisions. Nothing here performs I/O.

mod app;
mod attachment;
mod code;
pub mod command;
mod conflict;
mod fields;
mod foreign;
mod frontmatter;
mod glob;
mod id;
mod json;
mod location;
mod markdown;
mod name;
mod path;
mod pointer;
mod record;
mod refusal;
mod repo;
mod stat;
mod time;
mod typing;

pub use crate::app::{BINARY_NAME, DISPLAY_NAME};
pub use crate::attachment::{ATTACHMENT_TYPE, Attachment, Digest, FieldHasher, media_type};
pub use crate::code::{Code, several_faults};
pub use crate::conflict::{
    CONFLICT_TYPE, CONFLICTS_DIRECTORY, Conflict, ConflictKind, Side, Version,
};
pub use crate::fields::{Fields, Found, Known, Lined, SchemaFault};
pub use crate::foreign::{
    BoardUri, FOREIGN, FOREIGN_TYPE, ForeignError, ForeignRecord, UriError, foreign_path,
    foreign_schema, slug,
};
pub use crate::frontmatter::{
    Feature, FrontmatterError, frontmatter, frontmatter_prose, render_frontmatter,
};
pub use crate::glob::glob;
pub use crate::id::{BOARD_ID_KEY, BoardId, BoardIdError};
pub use crate::json::{
    Canonical, JsonError, StrictValue, canonical_json, deserialize_json_map,
    deserialize_json_value, parse_json, parse_json_lenient,
};
pub use crate::location::{Board, Location, Object, ObjectId, Source};
pub use crate::markdown::{FencedLine, TEXT_BYTES, Text, fenced_lines, links, reached, text};
pub use crate::name::{CapabilityName, NameError, PluginCode, PluginCodeError, PluginName};
pub use crate::path::{
    LogicalPath, MAX_PATH_BYTES, MAX_SEGMENT_BYTES, MAX_SYMLINKS, Malformation, PathError, escaped,
    is_hidden, is_refused_in_a_name, json_shown,
};
pub use crate::pointer::{
    MAX_RECORD_BYTES, Mount, POINTER_TYPE, Pointer, PointerError, can_hold_pointer,
    holds_no_pointer, pointer, repinned,
};
pub use crate::record::{
    CONFIG_TYPE, CONFIG_V2_TYPE, CONFIG_V3_TYPE, Classified, Content, Kind, MANIFEST_TYPE,
    PLUGIN_TYPE, RESERVED_NAMESPACES, RecordType, RecordTypeError, Role, TYPES_DIRECTORY, classify,
    is_config_type, is_json_file,
};
pub use crate::refusal::{Lines, Next, Refusal, RefusalCode, Then};
pub use crate::repo::{
    IdentityError, MAX_REMOTE_SEGMENT_BYTES, REPO_TYPE, REPOSITORIES, REPOSITORY_TYPE, Remote,
    Repo, RepositoryError, RepositoryRecord, URI_SCHEME, github_remote, origin_identity,
    repo_identity, repository_schema, shown_remote,
};
pub use crate::stat::{Change, Stat};
pub use crate::time::{Placed, Wall, Zone, moment, utc, utc_seconds};
pub use crate::typing::{Glob, Reading, TypeName, Types, classify_in};

/// A map hashed with foldhash in place of the standard library's hasher,
/// for a snapshot's maps of one value per entry, which it fills and reads
/// tens of thousands of times a run. Its keys are the board's own paths and
/// blob ids, and nothing prints one in its iteration order, which differs
/// between runs as a `HashMap`'s does.
pub type FastMap<K, V> = std::collections::HashMap<K, V, FastState>;

/// What builds the hasher of a [`FastMap`] or a [`BlobSet`].
pub type FastState = foldhash::fast::RandomState;

/// A set of blobs, such as those known to hold no pointer, hashed as a
/// [`FastMap`] is.
pub type BlobSet = std::collections::HashSet<ObjectId, FastState>;

/// Implements `schemars::JsonSchema` for `$type` as an inline string schema
/// named `$name`, whose JSON is `$schema`, such as
/// `string_schema!(Date, "Date", {"type": "string", "format": "date"});`.
/// The calling crate depends on schemars.
#[macro_export]
macro_rules! string_schema {
    ($type:ty, $name:expr, $schema:tt) => {
        impl ::schemars::JsonSchema for $type {
            fn inline_schema() -> bool {
                true
            }

            fn schema_name() -> ::std::borrow::Cow<'static, str> {
                $name.into()
            }

            fn json_schema(_: &mut ::schemars::SchemaGenerator) -> ::schemars::Schema {
                ::schemars::json_schema!($schema)
            }
        }
    };
}
