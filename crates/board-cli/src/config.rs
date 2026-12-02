//! The one module that reads the environment, once.

use std::ffi::OsString;
use std::io::IsTerminal as _;
use std::path::{Path, PathBuf};

use board_model::Refusal;
use board_ops::{Board, BuiltIn, KnownBoards, MountsAt, Prefix};
use board_plugin::Environment;

/// What the binary learns from its environment.
#[derive(Debug)]
pub(crate) struct Context {
    /// Where the search for a board starts.
    pub(crate) start: PathBuf,
    /// What a mount's `~/` means.
    pub(crate) home: Option<PathBuf>,
    /// Where the index and timing log are kept: `$XDG_CACHE_HOME`, or `~/.cache`.
    pub(crate) cache: Option<PathBuf>,
    /// Where plugins are installed: `$XDG_DATA_HOME/board/plugins`, or
    /// `~/.local/share/board/plugins`.
    pub(crate) plugins: Option<PathBuf>,
    /// The file naming the user's known boards:
    /// `$XDG_CONFIG_HOME/board/config.json`, or `~/.config/board/config.json`.
    pub(crate) boards: Option<PathBuf>,
    /// The program that signs an approval or an order:
    /// `.local/bin/board-sign` in the home the passwd entry names, which no
    /// variable moves, or `.local/bin/attention-sign` there while board-sign
    /// is not installed. A debug build, which every test runs, has none, so
    /// no test opens the owner's Touch ID window. `cargo install` makes a
    /// release build.
    pub(crate) signer: Option<OsString>,
    /// The allowed signers file an approval's or an order's signature must
    /// verify against: `.config/board/allowed_signers` in the same home.
    pub(crate) allowed_signers: Option<PathBuf>,
    /// The allowed signers file an order's signature is checked against when
    /// Board's own file does not admit its key, for one more release:
    /// `.config/attention/allowed_signers` in the same home.
    pub(crate) attention_allowed_signers: Option<PathBuf>,
    /// The owner's list of boards whose owner checks need signed rounds:
    /// `.config/board/signed-rounds.json` in the same home, beside the
    /// allowed signers file. Board never writes it.
    pub(crate) signed_rounds: Option<PathBuf>,
    /// What a called plugin inherits.
    pub(crate) environment: Environment,
    /// `BOARD_COMPLETE`, which names a shell to ask for completion.
    pub(crate) complete: Option<OsString>,
    /// Whether stdin is a terminal, which `call` does not wait to read.
    pub(crate) terminal: bool,
    /// `BROWSER`, the command `board ui open` opens a page with.
    pub(crate) browser: Option<OsString>,
    /// The running `board` binary, which `board ui open` starts the server with.
    pub(crate) binary: Option<PathBuf>,
    /// `_CLAP_COMPLETE_INDEX`: which word the bash or zsh cursor is on.
    /// `clap_complete` reads it, `_CLAP_IFS` and its other `_CLAP_*`
    /// variables from the environment itself, the one exception to this
    /// module owning the environment.
    pub(crate) cursor: Option<usize>,
    /// The plugins built into this binary, which the in-process tests leave
    /// out.
    pub(crate) built_in: BuiltIn,
}

impl Context {
    #[expect(
        clippy::disallowed_methods,
        reason = "this module reads the environment, once"
    )]
    pub(crate) fn read() -> Self {
        let home = std::env::home_dir();
        // The XDG base directory rule: a relative path is ignored.
        let base = |variable: &str, default: &str| {
            std::env::var_os(variable)
                .map(PathBuf::from)
                .filter(|path| path.is_absolute())
                .or_else(|| home.as_ref().map(|home| home.join(default)))
        };
        let cache = base("XDG_CACHE_HOME", ".cache");
        let plugins = base("XDG_DATA_HOME", ".local/share").map(|data| data.join("board/plugins"));
        let config = base("XDG_CONFIG_HOME", ".config").map(|config| config.join("board"));
        let boards = config.map(|config| config.join("config.json"));
        let (signer, allowed_signers, attention_allowed_signers, signed_rounds) =
            match owner_home().as_deref().map(trust) {
                Some(trusted) => (
                    Some(trusted.signer),
                    Some(trusted.allowed),
                    Some(trusted.attention_allowed),
                    Some(trusted.signed_rounds),
                ),
                None => (None, None, None, None),
            };
        let path = std::env::var_os("PATH");
        let current = std::env::current_dir().ok();
        let start = current.clone().unwrap_or_else(|| PathBuf::from("."));
        Self {
            start: start.clone(),
            home,
            cache,
            plugins,
            boards,
            signer: signer.filter(|_| cfg!(not(debug_assertions))),
            allowed_signers,
            attention_allowed_signers,
            signed_rounds,
            environment: Environment {
                path,
                home: std::env::var_os("HOME"),
                lang: std::env::var_os("LANG"),
                tz: std::env::var_os("TZ"),
                cache: std::env::var_os("XDG_CACHE_HOME"),
                data: std::env::var_os("XDG_DATA_HOME"),
                config: std::env::var_os("XDG_CONFIG_HOME"),
                depth: std::env::var_os("BOARD_CALL_DEPTH"),
                timings: std::env::var_os("BOARD_TIMINGS"),
                caller: current.map(PathBuf::into_os_string),
                day_start: None,
                utc_offset: utc_offset(),
                plugin: std::env::var_os(board_plugin::PLUGIN_VARIABLE),
                // A Board a plugin started keeps naming the Board that started the plugin.
                binary: std::env::var_os("BOARD_BIN")
                    .or_else(|| std::env::current_exe().ok().map(PathBuf::into_os_string)),
                inherited: std::env::vars_os().collect(),
                gitleaks: Some(board_ops::gitleaks::TRUSTED.into()),
            },
            complete: std::env::var_os("BOARD_COMPLETE"),
            terminal: std::io::stdin().is_terminal(),
            browser: std::env::var_os("BROWSER"),
            binary: std::env::current_exe().ok(),
            cursor: std::env::var("_CLAP_COMPLETE_INDEX")
                .ok()
                .and_then(|index| index.parse().ok()),
            built_in: board_plugins::BUILT_IN,
        }
    }

    /// The known boards the file `boards` names, none when there is no file.
    pub(crate) fn known(&self) -> Result<KnownBoards, Box<Refusal>> {
        let Some(file) = &self.boards else {
            return Ok(KnownBoards::default());
        };
        KnownBoards::parse(file, std::fs::read(file))
    }

    /// The root of the personal board the known boards file names.
    pub(crate) fn personal(&self) -> Result<PathBuf, Box<Refusal>> {
        self.known()?.personal(self.home.as_deref())
    }

    /// The board holding `start`, or else the one known board with a mount
    /// whose repository holds `start`, and `start`'s logical path in that
    /// board, opened as the build `run` declares, reading that mount `at` its pin or its
    /// checkout (`board --checkout`).
    pub(crate) fn open(
        &self,
        start: &Path,
        at: MountsAt,
    ) -> Result<(Board, Option<Prefix>), Box<Refusal>> {
        self.open_through(start, at, None)
    }

    /// [`Self::open`], reading only through the board whose root is
    /// `through` when one is named (`board --board`).
    pub(crate) fn open_through(
        &self,
        start: &Path,
        at: MountsAt,
        through: Option<&Path>,
    ) -> Result<(Board, Option<Prefix>), Box<Refusal>> {
        let (home, cache) = (self.home.as_deref(), self.cache.as_deref());
        let known = || self.known();
        let (mut board, prefix) = board_ops::open_at(start, home, cache, known, at, through)?;
        board.built_by(crate::timing::DECIDER);
        Ok((board, prefix))
    }
}

/// How many seconds the local clock runs ahead of UTC now, by the time
/// zone jiff reads from `TZ`, or else the system's; jiff reads an unknown
/// zone as UTC.
fn utc_offset() -> i32 {
    let zone = jiff::tz::TimeZone::system();
    zone.to_offset(jiff::Timestamp::now()).seconds()
}

/// The home directory the passwd entry of this process's user names.
/// `HOME` and the XDG variables are the caller's to set, so they never
/// decide what an approval trusts.
fn owner_home() -> Option<PathBuf> {
    let user = nix::unistd::User::from_uid(nix::unistd::getuid()).ok()??;
    Some(user.dir).filter(|dir| dir.is_absolute())
}

/// The allowed signers file for approvals and orders, relative to the
/// owner's home.
pub(crate) const ALLOWED_SIGNERS: &str = ".config/board/allowed_signers";

/// The allowed signers file orders were checked against before Board's own,
/// relative to the owner's home.
const ATTENTION_ALLOWED_SIGNERS: &str = ".config/attention/allowed_signers";

/// The owner's list of boards whose owner checks need signed rounds,
/// relative to the owner's home, beside [`ALLOWED_SIGNERS`].
const SIGNED_ROUNDS: &str = ".config/board/signed-rounds.json";

/// The signer, the two allowed signers files and the signed-rounds file in
/// the owner's home.
#[derive(Debug, PartialEq, Eq)]
struct Trusted {
    signer: OsString,
    allowed: PathBuf,
    attention_allowed: PathBuf,
    signed_rounds: PathBuf,
}

/// The signer, relative to the owner's home.
const SIGNER: &str = ".local/bin/board-sign";

/// The signer before board-sign, which Board runs until board-sign is
/// installed.
const ATTENTION_SIGNER: &str = ".local/bin/attention-sign";

/// The signer and the allowed signers files in the owner's `home`: board-sign
/// when it is a file there, and else attention-sign.
fn trust(home: &Path) -> Trusted {
    let signer = home.join(SIGNER);
    let signer = if signer.is_file() {
        signer
    } else {
        home.join(ATTENTION_SIGNER)
    };
    Trusted {
        signer: signer.into_os_string(),
        allowed: home.join(ALLOWED_SIGNERS),
        attention_allowed: home.join(ATTENTION_ALLOWED_SIGNERS),
        signed_rounds: home.join(SIGNED_ROUNDS),
    }
}

#[cfg(test)]
mod tests;
