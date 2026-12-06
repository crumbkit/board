//! Board's pure types and decisions. Nothing here performs I/O.

mod app;
mod attachment;
mod code;
mod conflict;
mod fields;
mod flow;
mod foreign;
mod frontmatter;
mod glob;
mod id;
mod json;
mod location;
mod markdown;
mod moved;
mod name;
mod path;
mod pointer;
mod record;
mod refusal;
mod repo;
mod stage;
mod stat;
mod time;
mod typing;

pub use crate::app::{BINARY_NAME, DISPLAY_NAME};
pub use crate::attachment::{ATTACHMENT_TYPE, Attachment, Digest, media_type};
pub use crate::code::Code;
pub use crate::conflict::{
    CONFLICT_TYPE, CONFLICTS_DIRECTORY, Conflict, ConflictKind, Side, Version,
};
pub use crate::fields::{Fields, Found, Known, Lined};
pub use crate::flow::flow_version;
pub use crate::foreign::{
    BoardUri, FOREIGN, FOREIGN_TYPE, ForeignError, ForeignRecord, UriError, foreign_path,
    foreign_schema, slug,
};
pub use crate::frontmatter::{
    Feature, FrontmatterError, frontmatter, frontmatter_prose, frontmatter_with_id,
    frontmatter_without_id, render_frontmatter,
};
pub use crate::glob::glob;
pub use crate::id::{
    BOARD_ID_KEY, BoardId, BoardIdError, ID_CHARS, ID_KEY, IdError, RecordId, record_without_id,
    take_id, takes_id, with_id,
};
pub use crate::json::{Canonical, JsonError, canonical_json, parse_json};
pub use crate::location::{Board, Location, Object, ObjectId, Source};
pub use crate::markdown::{TEXT_BYTES, Text, links, reached, text};
pub use crate::moved::{Moved, swapped};
pub use crate::name::{CapabilityName, NameError, PluginCode, PluginCodeError, PluginName};
pub use crate::path::{
    LogicalPath, MAX_PATH_BYTES, MAX_SEGMENT_BYTES, MAX_SYMLINKS, Malformation, PathError, escaped,
    is_hidden,
};
pub use crate::pointer::{
    MAX_RECORD_BYTES, Mount, POINTER_TYPE, Pointer, PointerError, can_hold_pointer,
    holds_no_pointer, pointer, repinned,
};
pub use crate::record::{
    CONFIG_TYPE, Classified, Content, Kind, MANIFEST_TYPE, PLUGIN_TYPE, RESERVED_NAMESPACES,
    RecordType, RecordTypeError, Role, TYPES_DIRECTORY, classify, is_json_file,
};
pub use crate::refusal::{Refusal, RefusalCode};
pub use crate::repo::{
    IdentityError, MAX_REMOTE_SEGMENT_BYTES, REPO_TYPE, REPOSITORIES, REPOSITORY_TYPE, Remote,
    Repo, RepositoryError, RepositoryRecord, URI_SCHEME, github_remote, origin_identity,
    record_uri, repo_identity, repository_schema, shown_remote,
};
pub use crate::stage::{AgentKind, Stage, UnknownName};
pub use crate::stat::{Change, Stat};
pub use crate::time::{Placed, Wall, Zone, moment, utc, utc_seconds};
pub use crate::typing::{Glob, Reading, TypeName, Types, classify_in};
