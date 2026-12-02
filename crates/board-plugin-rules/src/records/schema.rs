//! The schema of a rule's checker: one `$defs` entry for each kind of
//! rule, applied through `allOf`.

use std::borrow::Cow;
use std::collections::BTreeMap;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde_json::{Value, json};

use super::{Budget, Check, Checker, Contains, Exists, Judged, Pattern, Tree, Version, Zero};

/// A rule's schema: `check` names its kind, and each kind's `$defs` entry
/// holds that kind's fields, which it requires when `check` names the kind
/// and refuses otherwise. The kinds are applied through `allOf`, where
/// Board searches the pattern file and the rubric as references; it
/// searches none under `oneOf` or `then`. `unevaluatedProperties` refuses a
/// field no kind names. A field two kinds name, such as `unit`, is refused
/// by neither kind's `else`; one more `allOf` entry refuses it when `check`
/// names neither. Both kinds' `properties` apply to such a field whatever
/// `check` names, so the kinds give it one schema: a tree rule's `unit`
/// admits `lines` as a budget's does.
impl JsonSchema for Checker {
    fn schema_name() -> Cow<'static, str> {
        "Checker".into()
    }

    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        let kinds = [
            fields_of::<Budget>(generator, Check::Budget),
            fields_of::<Pattern>(generator, Check::Pattern),
            fields_of::<Judged>(generator, Check::Judged),
            fields_of::<Version>(generator, Check::Version),
            fields_of::<Zero>(generator, Check::Zero),
            fields_of::<Tree>(generator, Check::Tree),
            fields_of::<Exists>(generator, Check::Exists),
            fields_of::<Contains>(generator, Check::Contains),
        ];
        let kinds = all_of(generator, &kinds);
        let mut check = generator.subschema_for::<Check>();
        check.insert(
            "description".to_owned(),
            json!("The kind of rule, which decides its other fields."),
        );
        json_schema!({
            "type": "object",
            "description": "What a program checks: a budget, a pattern file, a judged rubric, a version floor, measures a suite's latest run must report as 0, a budget for each level of a docs tree, a file that must exist, or expressions the files must contain, named by `check`.",
            "properties": {"check": check},
            "required": ["check"],
            "allOf": kinds,
            "unevaluatedProperties": false,
        })
    }
}

/// One kind of rule: its `check`, its `$defs` name and schema, and the
/// names of its fields.
struct KindSchema {
    check: Check,
    name: String,
    schema: Schema,
    fields: Vec<String>,
}

/// `T`'s schema as one kind of rule, without its type and closure.
fn fields_of<T: JsonSchema>(generator: &mut SchemaGenerator, check: Check) -> KindSchema {
    let mut schema = T::json_schema(generator);
    schema.remove("type");
    schema.remove("additionalProperties");
    let fields = (schema.get("properties").and_then(Value::as_object))
        .into_iter()
        .flat_map(|properties| properties.keys().cloned())
        .collect();
    KindSchema {
        check,
        name: T::schema_name().into_owned(),
        schema,
        fields,
    }
}

/// Each kind with fields as a `$defs` entry that requires its fields when
/// `check` names it and refuses those no other kind names when it does
/// not, and a reference to each, then one entry for each field several
/// kinds name, which refuses it when `check` names none of them. A kind
/// with no field, such as `exists`, needs no entry: `check` admits its
/// name, and the other kinds refuse their fields beside it.
fn all_of(generator: &mut SchemaGenerator, kinds: &[KindSchema]) -> Vec<Value> {
    let owners = |field: &str| -> Vec<&'static str> {
        (kinds.iter())
            .filter(|kind| kind.fields.iter().any(|name| name == field))
            .map(|kind| kind.check.name())
            .collect()
    };
    let mut shared: BTreeMap<String, Vec<&'static str>> = BTreeMap::new();
    let mut references = Vec::new();
    for kind in kinds.iter().filter(|kind| !kind.fields.is_empty()) {
        let mut schema = kind.schema.clone();
        let required = schema.remove("required").unwrap_or_else(|| json!([]));
        let mut own = Vec::new();
        for field in &kind.fields {
            match owners(field) {
                checks if checks.len() > 1 => {
                    shared.insert(field.clone(), checks);
                }
                _ => own.push(json!({"required": [field]})),
            }
        }
        schema.insert(
            "if".to_owned(),
            json!({"properties": {"check": {"const": kind.check.name()}}, "required": ["check"]}),
        );
        schema.insert("then".to_owned(), json!({"required": required}));
        if !own.is_empty() {
            schema.insert("else".to_owned(), json!({"not": {"anyOf": own}}));
        }
        references.push(json!({"$ref": format!("#/$defs/{}", kind.name)}));
        generator
            .definitions_mut()
            .insert(kind.name.clone(), schema.into());
    }
    references.extend(shared.into_iter().map(|(field, checks)| {
        // Not (the field is present and `check` names none of its kinds).
        json!({"not": {"required": [field], "not": {"properties": {"check": {"enum": checks}}}}})
    }));
    references
}

/// A rule as an output repeats it, or null for a control without one.
pub(crate) fn rule_output_schema(generator: &mut SchemaGenerator) -> Schema {
    // Null widens the object's type. A `oneOf` with null would hide the
    // board-ref fields inside it, and Board checks no reference there.
    let mut rule = <Checker as JsonSchema>::json_schema(generator);
    rule.insert("type".to_owned(), json!(["object", "null"]));
    rule
}
