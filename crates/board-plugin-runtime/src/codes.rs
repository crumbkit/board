//! `TREE_CODES`, a global every board plugin sees (docs/plugins/starlark/builtins.md).

use board_model::Code;
use starlark::environment::GlobalsBuilder;

/// The codes of a record that Board reads whole although one of its
/// references is broken, such as a task whose change was deleted.
const TREE_CODES: [Code; 4] = [
    Code::RefDangling,
    Code::RefUnreadable,
    Code::RefWrongType,
    Code::RefThroughMount,
];

/// Adds `TREE_CODES` to `builder` as a frozen list of the codes' spellings.
pub(crate) fn builtins(builder: &mut GlobalsBuilder) {
    builder.set("TREE_CODES", TREE_CODES.map(Code::as_str).to_vec());
}
