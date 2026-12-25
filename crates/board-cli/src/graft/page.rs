//! What `-h` of a grafted command prints around its short help: its help
//! flag, which `-h` does not list, and the page without the `Examples:`
//! section that repeats the short help's one example.

use clap::{Arg, ArgAction, Command};

use super::short::Short;
use super::{Grafted, PRINTS, STDIN_FLAG};

/// The heading under which `-h` lists the flags whose properties the input
/// schema requires.
const REQUIRED: &str = "Required";

impl Grafted {
    /// Whether this command line's `-h` page was built.
    pub(crate) fn built_short(&self) -> bool {
        self.short.is_some()
    }

    /// Whether a plugin offers this command, so that `-h` prints its short
    /// help.
    pub(crate) fn is_offered(&self) -> bool {
        self.offered.is_some()
    }
}

impl Short {
    /// `leaf`, a grafted command whose help on stdin is `stdin`, as `-h`
    /// prints it: the usage line, the required flags under their own
    /// heading, no other flag, the text after them and what prints where. Its `--help` still
    /// lists every flag and how stdin is read.
    pub(super) fn page(&self, leaf: Command, stdin: &str) -> Command {
        let mut leaf = (leaf.after_help(format!("{}\n\n{PRINTS}", self.after)))
            .after_long_help(stdin.to_owned())
            .disable_help_flag(true)
            .mut_arg(STDIN_FLAG, |arg| arg.hide_short_help(true))
            .arg(help_flag());
        if let Some(usage) = &self.usage {
            leaf = leaf.override_usage(usage.clone());
        }
        let names: Vec<String> = (leaf.get_arguments())
            .filter(|arg| arg.get_long().is_some() && arg.get_id() != STDIN_FLAG)
            .filter(|arg| arg.get_id() != "help")
            .map(|arg| arg.get_id().to_string())
            .collect();
        names.into_iter().fold(leaf, |leaf, name| {
            let required = self.required.contains(&name);
            leaf.mut_arg(name, |arg| {
                if required {
                    arg.help_heading(REQUIRED)
                } else {
                    arg.hide_short_help(true)
                }
            })
        })
    }
}

/// The help flag of a grafted command, as clap's own, which `-h` does not
/// list, so its page names the required flags and no `Options:` section.
fn help_flag() -> Arg {
    Arg::new("help")
        .short('h')
        .long("help")
        .action(ArgAction::Help)
        .help("Print help (see more with '--help')")
        .long_help("Print help (see a summary with '-h')")
        .hide_short_help(true)
}

/// `page`, what `-h` of `found` printed, without the `Examples:` section
/// crumbkit adds after the command's own text, which gives the same example
/// as the short help's `Example:` section. Board knows the page as the one
/// whose line sends the reader to `--help`, and removes only the first
/// `Examples:` section after the last such line, so an `Examples:` section
/// in the command's description stays, even when the description holds the
/// same line; any other page is left as it is.
pub(crate) fn one_example(found: Option<&Grafted>, page: &mut Vec<u8>) {
    let Some(grafted) = found.filter(|grafted| grafted.short.is_some()) else {
        return;
    };
    let Ok(text) = std::str::from_utf8(page) else {
        return;
    };
    let every = format!("`board call {} --help` lists every flag.", grafted.name);
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    // crumbkit adds its line after the command's own text, so the last such
    // line is crumbkit's, even when the description holds the same line.
    let Some(at) = lines.iter().rposition(|line| line.trim_end() == every) else {
        return;
    };
    let mut kept: String = lines[..=at].concat();
    let mut rest = lines[at + 1..].iter().copied().peekable();
    let mut removed = false;
    while let Some(line) = rest.next() {
        if removed || line.trim_end() != "Examples:" {
            kept.push_str(line);
            continue;
        }
        removed = true;
        while rest.next_if(|line| line.starts_with("  ")).is_some() {}
        rest.next_if(|line| line.trim().is_empty());
    }
    *page = kept.into_bytes();
}
