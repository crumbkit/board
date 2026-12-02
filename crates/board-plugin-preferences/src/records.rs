//! The record type the plugin ships. Its schema is generated from these
//! structs; the file under `types/` is that schema, committed.

use std::borrow::Cow;
use std::marker::PhantomData;

use board_plugin::shape::{BoardId, Date, PathKey, Prose, Record, Ref, Repository, Slug, Tag};
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// The most characters a preference's `description` holds.
pub const MOST_DESCRIPTION: usize = 500;

/// `preferences/preference/v1`: the frontmatter of a Markdown preference
/// at `/preferences/<name>.md`, whose body is its full text. `when` says
/// where it applies; left out, it applies wherever its board is read.
/// `refines` names the preference it narrows, which stays as it is.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PreferenceRecord {
    /// The record's type.
    #[serde(rename = "$type")]
    pub tag: Tag<Self>,
    /// The preference's name, equal to its file's stem.
    #[schemars(with = "Slug")]
    pub name: String,
    /// The rule in one line.
    #[schemars(with = "Prose", length(min = 1, max = MOST_DESCRIPTION))]
    pub description: String,
    /// The day the owner stated or last changed it.
    #[schemars(with = "Date")]
    pub date: String,
    /// The conditions under which it applies; left out, it applies
    /// wherever its board is read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when: Option<When>,
    /// The preference this one narrows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<Ref<PreferenceRecord>>")]
    pub refines: Option<String>,
    /// high sorts it before the others.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub priority: Option<Priority>,
    /// The roles it binds, such as lead; left out, it binds every session.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[schemars(schema_with = "slugs")]
    pub roles: Vec<String>,
}

impl Record for PreferenceRecord {
    const TYPE: &'static str = "preferences/preference/v1";
}

/// How high a preference sorts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Priority {
    High,
}

/// The facets a session start supplies. A preference applies when every
/// facet it sets matches; a facet with a list matches any of its values.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct When {
    /// The id of the board the session reads, as `board id show` prints
    /// it. A board that holds no id matches no value.
    #[serde(default, skip_serializing_if = "Values::is_empty")]
    #[schemars(with = "Option<Values<BoardId>>")]
    pub board: Values<BoardId>,
    /// The repository the session is in, as owner/name.
    #[serde(default, skip_serializing_if = "Values::is_empty")]
    #[schemars(with = "Option<Values<Repository>>")]
    pub repo: Values<Repository>,
    /// The owner of the repository the session is in, lowercase.
    #[serde(default, skip_serializing_if = "Values::is_empty")]
    #[schemars(with = "Option<Values<Slug>>")]
    pub org: Values<Slug>,
    /// A logical path the session's directory is at or under.
    #[serde(default, skip_serializing_if = "Values::is_empty")]
    #[schemars(with = "Option<Values<PathKey>>")]
    pub path: Values<PathKey>,
}

/// A facet's values, read from one value or a list and written as a list.
/// Empty means the facet is not set.
pub struct Values<S>(pub Vec<String>, PhantomData<fn() -> S>);

impl<S> Values<S> {
    pub fn of(values: Vec<String>) -> Self {
        Self(values, PhantomData)
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl<S> Default for Values<S> {
    fn default() -> Self {
        Self::of(Vec::new())
    }
}

impl<S> Clone for Values<S> {
    fn clone(&self) -> Self {
        Self::of(self.0.clone())
    }
}

impl<S> PartialEq for Values<S> {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}

impl<S> Eq for Values<S> {}

impl<S> std::fmt::Debug for Values<S> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(formatter)
    }
}

impl<S> Serialize for Values<S> {
    fn serialize<Z: Serializer>(&self, serializer: Z) -> Result<Z::Ok, Z::Error> {
        self.0.serialize(serializer)
    }
}

impl<'de, S> Deserialize<'de> for Values<S> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Given {
            One(String),
            Many(Vec<String>),
        }
        Ok(match Given::deserialize(deserializer)? {
            Given::One(one) => Self::of(vec![one]),
            Given::Many(many) => Self::of(many),
        })
    }
}

impl<S: JsonSchema> JsonSchema for Values<S> {
    fn inline_schema() -> bool {
        true
    }

    fn schema_name() -> Cow<'static, str> {
        "Values".into()
    }

    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        let one = S::json_schema(generator);
        json_schema!({
            "anyOf": [
                one,
                {"type": "array", "items": one, "minItems": 1, "uniqueItems": true},
            ],
        })
    }
}

/// `roles`: distinct slugs.
fn slugs(generator: &mut SchemaGenerator) -> Schema {
    let slug = Slug::json_schema(generator);
    json_schema!({"type": "array", "items": slug, "uniqueItems": true})
}
