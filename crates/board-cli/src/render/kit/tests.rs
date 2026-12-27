//! The printer the tests build for a command line of their own, and tests
//! of the codes the kit prints.

use super::*;

impl Printer {
    /// A printer for `words`, the command line after `board`, that prints
    /// JSON when `json` is set and has `budget` bytes.
    pub(crate) fn of(json: bool, budget: usize, words: &[&str]) -> Self {
        use clap::CommandFactory as _;
        let args = std::iter::once("board").chain(words.iter().copied());
        let view = crumbkit::Run::new_to(
            &mut Sink::new(std::io::sink(), std::io::sink()),
            crumbkit::ViewFlags::new().json(json),
            crumbkit::DryRun::default(),
            crate::run::Cli::command(),
            &tool(budget),
            args,
        )
        .expect("crumbkit refuses only --full without --json or --fields with --long or --full, and these flags set neither");
        Self { view }
    }
}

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
