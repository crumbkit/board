//! Structural CLI checks against crumbkit's declarations.

use clap::CommandFactory;

use board_cli::run::Cli;

#[test]
fn cli_declarations_match_the_command_tree() {
    let command = Cli::command();
    let tool = board_cli::render::TOOL;
    crumbkit_test::check_mounts(&command, &tool);
    crumbkit_test::check_names(&command);
    crumbkit_test::check_listings(&command, &[]);
    // `put`, `rm`, and `mount add` intentionally share `board/put-report/v3`,
    // so `check_document_ids` (unique document ids per leaf) is omitted.
}
