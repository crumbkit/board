//! What `-h` of a grafted command prints: its help flag, which `-h` does
//! not list, its one example, and the scan of the schema text that example
//! quotes.

use clap::{Arg, ArgAction};

use super::Grafted;

/// The help flag of a grafted command, as clap's own, which `-h` does not
/// list, so its page names the required flags and no `Options:` section.
/// `--help` lists it last, after the global flags, as clap lists its own.
pub(super) fn help_flag() -> Arg {
    Arg::new("help")
        .short('h')
        .long("help")
        .action(ArgAction::Help)
        .display_order(usize::MAX)
        .help("Print help (see more with '--help')")
        .long_help("Print help (see a summary with '-h')")
        .hide_short_help(true)
}

/// `page`, what `-h` of a grafted command printed, without the
/// `Examples:` section crumbkit adds after the command's own `Example:`
/// section, which gives the same example. Board knows the page as the one
/// whose line sends the reader to `--help`; any other page is left as it is.
pub(crate) fn one_example(found: Option<&Grafted>, page: &mut Vec<u8>) {
    let Some(grafted) = found.filter(|grafted| grafted.offered.is_some()) else {
        return;
    };
    let Ok(text) = std::str::from_utf8(page) else {
        return;
    };
    let every = format!("`board call {} --help` lists every flag.", grafted.name);
    if !text.lines().any(|line| line == every) {
        return;
    }
    let mut kept = String::with_capacity(text.len());
    let mut lines = text.split_inclusive('\n').peekable();
    while let Some(line) = lines.next() {
        if line.trim_end() != "Examples:" {
            kept.push_str(line);
            continue;
        }
        while lines.next_if(|line| line.starts_with("  ")).is_some() {}
        lines.next_if(|line| line.trim().is_empty());
    }
    *page = kept.into_bytes();
}

impl Grafted {
    /// Whether a plugin offers this command, so that its help gives an
    /// example from the plugin's input schema.
    pub(crate) fn is_offered(&self) -> bool {
        self.offered.is_some()
    }

    /// This graft, its required flags under their own heading when
    /// `headed`, as `-h` alone lists them.
    pub(super) fn headed(mut self, headed: bool) -> Self {
        self.short.headed = headed;
        self
    }

    /// The grafted command with each text its help's example takes from the
    /// input schema shown as `redact` shows it, as a refusal's faults are:
    /// each span gitleaks finds a credential in as `*`. When the scan
    /// cannot finish, the example gives no text from the schema.
    pub(crate) fn shown<E>(&mut self, redact: impl FnOnce(&mut [String]) -> Result<bool, E>) {
        shown(std::slice::from_mut(self), redact);
    }
}

/// Each of `grafted` as [`Grafted::shown`] shows it, read by one scan, as
/// `board commands list` prints their examples.
pub(crate) fn shown<E>(
    grafted: &mut [Grafted],
    redact: impl FnOnce(&mut [String]) -> Result<bool, E>,
) {
    let mut texts = Vec::new();
    for each in grafted.iter_mut() {
        each.short.texts(&mut |text| texts.push(text.clone()));
    }
    if texts.is_empty() {
        return;
    }
    if redact(&mut texts).is_err() {
        for each in grafted.iter_mut() {
            each.short.unscanned();
        }
        return;
    }
    let mut shown = texts.into_iter();
    for each in grafted.iter_mut() {
        each.short.texts(&mut |text| {
            if let Some(next) = shown.next() {
                *text = next;
            }
        });
    }
}
