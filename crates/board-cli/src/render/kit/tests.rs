use super::*;

#[test]
fn a_refusal_whose_code_crumbkit_cannot_hold_prints_board_output_unheld() {
    assert_eq!(UNHELD.as_str(), "board::output::unheld");
}
