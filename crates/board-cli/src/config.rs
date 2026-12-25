//! The one module that reads the environment, once.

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
    /// Where the index is kept: `$XDG_CACHE_HOME`, or `~/.cache`.
    pub(crate) cache: Option<PathBuf>,
    /// Where plugins are installed: `$XDG_DATA_HOME/board/plugins`, or
    /// `~/.local/share/board/plugins`.
    pub(crate) plugins: Option<PathBuf>,
    /// The file naming the user's known boards:
    /// `$XDG_CONFIG_HOME/board/config.json`, or `~/.config/board/config.json`.
    pub(crate) boards: Option<PathBuf>,
    /// What a called plugin inherits.
    pub(crate) environment: Environment,
    /// Whether stdin is a terminal, which `call` does not wait to read.
    pub(crate) terminal: bool,
    /// Whether stdout is a terminal, where a call prints text (STANDARDS.md 26).
    pub(crate) shows_person: bool,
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
        let path = std::env::var_os("PATH");
        let current = std::env::current_dir().ok();
        let start = current.clone().unwrap_or_else(|| PathBuf::from("."));
        Self {
            start: start.clone(),
            home,
            cache,
            plugins,
            boards,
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
                check: std::env::var_os(board_plugin::CHECK_VARIABLE),
                inherited: std::env::vars_os().collect(),
                gitleaks: Some(board_ops::gitleaks::TRUSTED.into()),
            },
            terminal: std::io::stdin().is_terminal(),
            shows_person: std::io::stdout().is_terminal(),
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
        let (mut board, prefix) =
            board_ops::open_at(start, home, cache, known, at, through, self.built_in)?;
        board.built_by(crate::version::DECIDER);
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
