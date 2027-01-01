//! What the builtins ask the host while a plugin runs, and the shapes of
//! a served run's setup, result and refusal.

use serde_json::Value;

use crate::reach::Reach;
use crate::run::RunError;

/// How `board.get` answers a symbolic link to nothing: `dangling = False`
/// or `dangling = True`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dangling {
    /// The call ends with the link's refusal.
    Refuse,
    /// The link is answered as a degraded element.
    Answer,
}

/// How `board.get` answers a folder that holds no record: `folder = False`
/// or `folder = True`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Folder {
    /// The folder is answered as null.
    Ignore,
    /// The folder is answered as a degraded element, and every element
    /// also says in `board` which other board that enables the plugin
    /// holds the path.
    Answer,
}

/// What the builtins ask the host while the plugin runs.
#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    /// `board.records`: the records of `record_type` (or any of `record_types`),
    /// under the folder `under`, from `repo` (source), whose logical path
    /// matches the SQLite GLOB `glob` and is one of `paths`, each one given.
    /// Answered with an array of `{path, type, repo, degraded, body, blob}` in
    /// path order; `blob` is what `board.put`'s `expect` takes.
    Records {
        record_type: Option<String>,
        record_types: Option<Vec<String>>,
        under: Option<String>,
        glob: Option<String>,
        paths: Option<Vec<String>>,
        repo: Option<String>,
        fields: Option<Vec<String>>,
    },
    /// `board.get`: one record, answered as one element of `Records`, or
    /// null when nothing is at the path. `dangling` says how a symbolic
    /// link to nothing is answered, and `folder` how a folder is.
    Get {
        path: String,
        dangling: Dangling,
        folder: Folder,
    },
    /// `board.locate`: where `path` resolves through any link or mount, or
    /// where a file written there would be when `missing` is set. Answered
    /// with `{display, path, repository, mounts, exists}`, or null when
    /// nothing is there.
    Locate { path: String, missing: bool },
    /// `board.entries`: indexed entries under `under` (recursively unless
    /// `recursive` is false), whose logical path matches the SQLite GLOB
    /// `glob`, each one given. Answered with an array of `{path, file, size}`
    /// in path order, plus `text` when `text` is set.
    Entries {
        under: Option<String>,
        glob: Option<String>,
        recursive: bool,
        text: bool,
    },
    /// `board.log`: commits that changed `path`, newest first, from HEAD.
    /// Answered with `{path, entries: [{blob}], complete}`.
    Log { path: String },
    /// `board.capabilities`: each enabled plugin's capabilities as a map
    /// from `<plugin>.<capability>` to `{read_only}`.
    Capabilities,
    /// `board.refs`: the references of the record at `path`, resolved with
    /// Board's mount rules, answered as `board refs` reports them.
    Refs { path: String },
    /// `board.call`: answered with the capability's output, or with the
    /// refusal as the error.
    Call { target: String, input: Value },
    /// `board.run`: the declared program whose attribute is `program`, with
    /// the placeholders the code filled and its `stdin`. Answered with
    /// `[out, err]`, which the code receives as a pair: `out` is `{exit,
    /// stdout, stderr}`, or `err` is `{code, message, hint}` when the
    /// program could not start or ran past its timeout. A refusal ends the
    /// run, as a call that fills a placeholder wrongly does.
    Run {
        program: String,
        arguments: serde_json::Map<String, Value>,
        stdin: Option<String>,
    },
    /// `board.run_each`: the declared program whose attribute is `program`,
    /// once for each map of placeholders in `inputs`, with no stdin.
    /// Answered with one `[out, err]` per input, in their order, as `Run`
    /// answers one. A refusal of any input ends the run before any program
    /// starts.
    RunEach {
        program: String,
        inputs: Vec<serde_json::Map<String, Value>>,
    },
    /// `board.foreign`: what a record at `into` stores to name `target`.
    /// Answered with `{path, foreign, written, line}`, where `line` is the
    /// `put --batch` line of the foreign ref to write, or null.
    Foreign { target: String, into: String },
    /// `board.context()` without `name`, which the run adds:
    /// `machine`, `session` and `remote`. It is asked only when the code
    /// calls `board.context()`, since finding the machine may run a program.
    Context,
}

/// A refusal with Board's or the plugin's own code.
#[derive(Clone, Debug, Default, PartialEq, Eq, thiserror::Error)]
#[error("{message}")]
pub struct Refusal {
    pub code: String,
    pub message: String,
    pub hint: Option<String>,
    /// The 1-based line of the plugin's source that refused, when it was the
    /// plugin's own `refuse`.
    pub line: Option<usize>,
    /// The fields the plugin's own `refuse` named, such as the input
    /// field at fault.
    pub fields: serde_json::Map<String, Value>,
}

/// The host's side of a run: it answers each ask on the calling thread.
pub trait Serve {
    /// The answer to `ask`, or Board's refusal of it.
    fn answer(&mut self, ask: Ask) -> Result<Value, Refusal>;
}

/// What the plugin sees of the board without asking: who it is, its
/// declared types, and the clock pinned when the call started.
#[derive(Clone, Debug)]
pub struct Setup {
    pub reach: Reach,
    /// `board.clock()`: `now`, `utc_offset`, `day_start` and `today`.
    pub clock: Value,
}

/// A run that returned: its output, what it printed, and the batch lines of
/// each write it queued, in order, for the host to commit as one.
#[derive(Clone, Debug, PartialEq)]
pub struct Finished {
    pub output: Value,
    pub printed: Vec<String>,
    pub writes: Vec<Value>,
}

/// Why a run returned nothing and queued writes are dropped.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Ended {
    #[error(transparent)]
    Run(#[from] RunError),
    /// The plugin's own `refuse`, or Board's refusal of an ask.
    #[error(transparent)]
    Refused(Refusal),
}

impl Ended {
    pub fn code(&self) -> &str {
        match self {
            Self::Run(error) => error.code().as_str(),
            Self::Refused(refusal) => &refusal.code,
        }
    }

    pub fn hint(&self) -> Option<&str> {
        match self {
            Self::Run(RunError::Reach { hint, .. }) => Some(hint),
            Self::Run(_) => None,
            Self::Refused(refusal) => refusal.hint.as_deref(),
        }
    }

    /// The 1-based line of the plugin's source, when there is one.
    pub fn line(&self) -> Option<usize> {
        match self {
            Self::Run(error) => error.line(),
            Self::Refused(refusal) => refusal.line,
        }
    }
}
