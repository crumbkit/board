//! Tests of the codes the kit prints.

use super::*;

#[test]
fn a_refusal_whose_code_crumbkit_cannot_hold_prints_board_output_unheld() {
    // A plugin name may end in a hyphen, which a crumbkit code segment may not.
    let printed = |plugin: &str| {
        let name: board_model::PluginName = plugin.parse().unwrap();
        let code = board_model::PluginCode::parse(&name, format!("{plugin}::area::reason"));
        let refusal = Refusal::plugin(code.unwrap(), "no".to_owned(), serde_json::Map::new());
        Spelling::COLONS.spell(Refused::new(refusal).code())
    };
    assert_eq!(printed("x-"), "board::output::unheld");
    assert_eq!(printed("x"), "x::area::reason");
}
