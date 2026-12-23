//! Calling a capability (docs/plugins.md, Calling a capability).

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fmt;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use board_model::{
    CapabilityName, Code, Fields, JsonError, NameError, PluginName, Refusal, parse_json,
};
use board_validate::RecordError;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};

use crate::choose::Chosen;
use crate::installed::DiscoveryError;
use crate::manifest::{Manifest, ManifestError, Removed, VariableName};
use crate::process::{self, Limits, Scope, Spawned, Stopped};
use crate::protocol::{self, BadOutput, CALL_RESULT_TYPE, PluginFailure, RawCallResult, Reply};

mod switch;

/// The deepest nesting of calls: a call that arrives at this depth is refused.
pub const MAX_DEPTH: u32 = 8;

const DEPTH_VARIABLE: &str = "BOARD_CALL_DEPTH";
/// The variable set when a Board runs inside a check.
pub const CHECK_VARIABLE: &str = "BOARD_CHECK";
/// The variable naming the plugin a Board runs inside.
pub const PLUGIN_VARIABLE: &str = "BOARD_PLUGIN";

/// What a call names: a plugin's capability, or a capability alone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    Named {
        plugin: PluginName,
        capability: CapabilityName,
    },
    Capability(CapabilityName),
}

/// `<plugin>.<capability>`.
impl FromStr for Target {
    type Err = TargetError;

    fn from_str(text: &str) -> Result<Self, TargetError> {
        match text.split_once('.') {
            Some((plugin, capability)) if !plugin.is_empty() && !capability.is_empty() => {
                Ok(Self::Named {
                    plugin: plugin.parse()?,
                    capability: capability.parse()?,
                })
            }
            _ => Err(TargetError::Form {
                text: text.to_owned(),
            }),
        }
    }
}

/// Text that is not `<plugin>.<capability>`.
#[derive(Debug, thiserror::Error)]
pub enum TargetError {
    #[error("{text:?} is not <plugin>.<capability>, such as tasks.available")]
    Form { text: String },
    #[error(transparent)]
    Name(#[from] NameError),
}

/// The variables a plugin inherits, as Board's own environment holds them.
#[derive(Clone, Debug, Default)]
pub struct Environment {
    pub path: Option<OsString>,
    pub home: Option<OsString>,
    pub lang: Option<OsString>,
    /// `TZ`, so a plugin's local time is the caller's.
    pub tz: Option<OsString>,
    pub cache: Option<OsString>,
    pub data: Option<OsString>,
    /// `XDG_CONFIG_HOME`, so a Board the plugin runs finds the same
    /// personal board.
    pub config: Option<OsString>,
    /// `BOARD_CALL_DEPTH`.
    pub depth: Option<OsString>,
    /// `BOARD_TIMINGS`, so a run a plugin starts records as its caller does.
    pub timings: Option<OsString>,
    /// `BOARD_CALLER_DIR`: the directory Board was started in, which a
    /// plugin otherwise cannot see, since it runs in its own directory.
    pub caller: Option<OsString>,
    /// `BOARD_DAY_START`: when the person's day starts, such as `07:00`,
    /// from the known boards file.
    pub day_start: Option<OsString>,
    /// How many seconds the local clock runs ahead of UTC, by the time zone
    /// board-cli's config module read, which built-in plugins read in
    /// place of `TZ`; 0 when unread.
    pub utc_offset: i32,
    /// `BOARD_PLUGIN`, set when Board runs inside a plugin.
    pub plugin: Option<OsString>,
    /// `BOARD_BIN`: the Board executable a plugin runs, so a nested call
    /// runs the same build whatever `PATH` finds. It is the inherited
    /// `BOARD_BIN` when set, else this Board's own executable.
    pub binary: Option<OsString>,
    /// `BOARD_CHECK`, set to `1` for every call `board check` makes and for
    /// each Board a plugin starts during one, so that a call of a built-in
    /// plugin refuses the board's stale copies of its schemas where any
    /// other call would replace them with a commit. A Board takes it from its own
    /// environment only through [`Environment::inherited_check`].
    pub check: Option<OsString>,
    /// Every variable Board inherited, which a capability's `env` may name.
    pub inherited: Inherited,
    /// The gitleaks `board put` runs: `board_ops::gitleaks::TRUSTED` on the
    /// command line, which no variable moves, or a test's scratch program.
    /// No plugin inherits it.
    pub gitleaks: Option<OsString>,
}

/// Every variable of Board's own environment whose name is UTF-8. Its
/// `Debug` shows only the names, since the values may be secrets.
#[derive(Clone, Default)]
pub struct Inherited(BTreeMap<String, OsString>);

impl FromIterator<(OsString, OsString)> for Inherited {
    fn from_iter<I: IntoIterator<Item = (OsString, OsString)>>(variables: I) -> Self {
        Self(
            variables
                .into_iter()
                .filter_map(|(name, value)| Some((name.into_string().ok()?, value)))
                .collect(),
        )
    }
}

impl Inherited {
    /// Sets `name` to `value` unless Board inherited a value for it, so a
    /// default from the known boards file yields to the variable.
    pub fn or_insert(&mut self, name: &str, value: OsString) {
        self.0.entry(name.to_owned()).or_insert(value);
    }

    /// The value Board inherited for `name`, none when it inherited none.
    ///
    /// ```
    /// use std::ffi::OsString;
    /// let inherited: board_plugin::Inherited =
    ///     [(OsString::from("BOARD_TIMING_READY"), OsString::from("1"))]
    ///         .into_iter()
    ///         .collect();
    /// assert_eq!(inherited.get("BOARD_TIMING_READY"), Some(&OsString::from("1")));
    /// assert_eq!(inherited.get("BOARD_TIMINGS"), None);
    /// ```
    pub fn get(&self, name: &str) -> Option<&OsString> {
        self.0.get(name)
    }

    /// The names of the variables Board inherited.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.0.keys().map(String::as_str)
    }
}

impl fmt::Debug for Inherited {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_set().entries(self.0.keys()).finish()
    }
}

impl Environment {
    /// `check` as a Board reads it from the environment it started with:
    /// `1` when a plugin call started this Board, so that `BOARD_CALL_DEPTH`
    /// is set, and none otherwise. A value in a person's own environment,
    /// or any value but `1`, changes nothing.
    pub fn inherited_check(&self) -> Option<OsString> {
        (self.check.clone()).filter(|value| value == "1" && self.depth.is_some())
    }

    /// How deeply this call is nested; unset is 0.
    pub fn depth(&self) -> Result<u32, CallError> {
        let Some(text) = &self.depth else {
            return Ok(0);
        };
        let depth = text
            .to_str()
            .and_then(|text| text.parse::<u32>().ok())
            .ok_or_else(|| CallError::BadDepth { text: text.clone() })?;
        if depth >= MAX_DEPTH {
            return Err(CallError::TooDeep { depth });
        }
        Ok(depth)
    }
}

/// What a capability returned.
#[derive(Debug)]
pub struct CallReport {
    pub plugin: PluginName,
    pub capability: CapabilityName,
    pub output: Value,
    /// What a built-in plugin's walks passed over, one line each. A process
    /// plugin has no way to give any.
    pub warnings: Vec<String>,
    /// The lines of `warnings` that the call's puts gave, in the same order.
    /// Each was given once for each warning of a write, also when two read
    /// the same. A process plugin's report holds none.
    pub written: Vec<String>,
}

/// Where a call runs: the board's root and what the child inherits, and
/// where each process started is added.
#[derive(Debug)]
pub struct Context<'a> {
    pub root: &'a Path,
    pub environment: &'a Environment,
    pub limits: Limits,
    pub spawned: &'a RefCell<Vec<Spawned>>,
    /// Whether a plugin this call starts leads its own process group even
    /// when the call is nested: true when the call came from a built-in
    /// plugin in a Board that leads its plugins' groups, since no plugin
    /// process holds a group around it.
    pub leads: bool,
}

/// `bytes` read as the chosen capability's input, once its schema admits
/// them.
pub fn input(chosen: &Chosen, bytes: &[u8]) -> Result<Value, CallError> {
    let capability = chosen.capability();
    let input = parse_json(bytes).map_err(|source| CallError::InputJson {
        plugin: chosen.manifest.name.clone(),
        capability: capability.name.clone(),
        source,
    })?;
    (capability.input.listed(&input)).map_err(|source| CallError::Input {
        plugin: chosen.manifest.name.clone(),
        capability: capability.name.clone(),
        source,
    })?;
    Ok(input)
}

/// `output`, once the chosen capability's output schema admits it.
pub fn output(chosen: &Chosen, output: Value) -> Result<Value, BadOutput> {
    chosen
        .capability()
        .output
        .validate(&output)
        .map(|()| output)
        .map_err(|source| BadOutput::Output { source })
}

/// Runs the plugin in `directory` with one request holding `input`, which
/// [`input`] admitted, and checks its one reply.
pub fn invoke(
    chosen: &Chosen,
    directory: &Path,
    input: &Value,
    context: &Context<'_>,
) -> Result<CallReport, CallError> {
    let depth = context.environment.depth()?;
    let capability = chosen.capability();
    let request = protocol::request(&capability.name, input, context.root);
    let plugin = &chosen.manifest.name;
    let context = Context {
        limits: Limits {
            time: capability.timeout.unwrap_or(context.limits.time),
            ..context.limits
        },
        ..*context
    };
    let output = exchange(
        &chosen.manifest,
        directory,
        request,
        &context,
        Child {
            depth,
            pass: &capability.env,
        },
        CALL_RESULT_TYPE,
        |result: RawCallResult| output(chosen, result.output),
    )?;
    Ok(CallReport {
        plugin: plugin.clone(),
        capability: capability.name.clone(),
        output,
        warnings: Vec::new(),
        written: Vec::new(),
    })
}

/// Runs `manifest`'s plugin in `directory` at `depth` with one request and
/// reads its one reply: a result of type `expected` that `check` accepts, or
/// its own error.
///
/// # Panics
///
/// Never: an installed plugin's `run` is never empty.
pub(crate) fn exchange<T: DeserializeOwned, U>(
    manifest: &Manifest,
    directory: &Path,
    request: Vec<u8>,
    context: &Context<'_>,
    child: Child<'_>,
    expected: &'static str,
    check: impl FnOnce(T) -> Result<U, BadOutput>,
) -> Result<U, CallError> {
    let (program, arguments) = manifest
        .run
        .split_first()
        .expect("an installed plugin's run is never empty: Manifest::parse refuses an empty one");
    let program = if program.contains('/') {
        directory.join(program)
    } else {
        PathBuf::from(program)
    };
    let plugin = manifest.name.clone();
    // A nested Board leaves its plugin in the outermost plugin's group. A
    // new group there would escape the outermost Board's signals after they
    // stopped the nested Board that enforces this plugin's limits.
    let scope = if child.depth == 0 || context.leads {
        Scope::Group
    } else {
        Scope::Process
    };
    let (spawned, finished) = process::run(
        &program,
        arguments,
        directory,
        &environment(context.environment, child.pass, child.depth + 1, &plugin),
        request,
        context.limits,
        scope,
    );
    context.spawned.borrow_mut().extend(spawned);
    let finished = finished.map_err(|stopped| match stopped {
        // Soft limit: a signal forwarder that cannot start, and a wait, reap
        // or read that fails after the spawn, also land here, as not_started
        // without the stderr already read.
        Stopped::Io(source) => CallError::Start {
            plugin: plugin.clone(),
            source,
        },
        Stopped::Timeout(stderr) => CallError::Timeout {
            plugin: plugin.clone(),
            stderr,
        },
        Stopped::TooLarge(stderr) => CallError::TooLarge {
            plugin: plugin.clone(),
            stderr,
        },
    })?;
    let stderr = finished.stderr;
    let bad = |reason| CallError::BadOutput {
        plugin: plugin.clone(),
        reason,
        stderr: stderr.clone(),
    };
    let written = !finished.stdout.trim_ascii().is_empty();
    match (
        finished.code,
        protocol::reply::<T>(&plugin, &finished.stdout, expected),
    ) {
        (Some(0), Ok(Reply::Result(result))) => check(result).map_err(bad),
        (Some(1), Ok(Reply::Error(failure))) => Err(CallError::Plugin {
            plugin: plugin.clone(),
            failure,
            stderr,
        }),
        (Some(0), Ok(Reply::Error(_))) => Err(bad(BadOutput::Exit {
            exit: 0,
            written: "an error",
        })),
        (Some(1), Ok(Reply::Result(_))) => Err(bad(BadOutput::Exit {
            exit: 1,
            written: "a result",
        })),
        (Some(0), Err(reason)) => Err(bad(reason)),
        (Some(1), Err(reason)) if written => Err(bad(reason)),
        (exit, _) => Err(CallError::Failed {
            plugin: plugin.clone(),
            exit,
            stderr,
        }),
    }
}

/// Where a plugin runs: the depth of the call that runs it, and the variables
/// its capability's `env` names.
#[derive(Clone, Copy)]
pub(crate) struct Child<'a> {
    pub(crate) depth: u32,
    pub(crate) pass: &'a [VariableName],
}

/// The variables of the usage log (docs/architecture/usage-log.md) that a
/// plugin inherits when Board did, so a Board the plugin runs writes its
/// line to the same log. `BOARD_USAGE_LOG`, which turns it off, is passed
/// with every other tool's switch ([`switch::is_usage_log_switch`]).
const USAGE_LOG: [&str; 3] = ["XDG_STATE_HOME", "TRACEPARENT", "TRACESTATE"];

/// The only variables a plugin sees: those `pass` names, Board's own, and
/// every tool's usage-log switch ([`switch::is_usage_log_switch`]), once.
/// Board's own come last, so a name in `pass` cannot replace one.
/// `BOARD_PLUGIN` names the plugin, so a Board it
/// runs knows who asks, or keeps naming the outer plugin when this Board
/// already runs inside one, so a plugin cannot shed its name by calling
/// another. When this run is recorded, the trace variables name it as the
/// parent of a Board the plugin runs, in place of the inherited ones.
fn environment<'a>(
    inherited: &'a Environment,
    pass: &'a [VariableName],
    depth: u32,
    plugin: &PluginName,
) -> Vec<(&'a str, OsString)> {
    let passed = (pass.iter())
        .filter(|name| !switch::is_usage_log_switch(name.as_str()))
        .filter_map(|name| {
            let value = inherited.inherited.0.get(name.as_str())?;
            Some((name.as_str(), value.clone()))
        });
    let own = [
        ("PATH", &inherited.path),
        ("HOME", &inherited.home),
        ("LANG", &inherited.lang),
        ("TZ", &inherited.tz),
        ("XDG_CACHE_HOME", &inherited.cache),
        ("XDG_DATA_HOME", &inherited.data),
        ("XDG_CONFIG_HOME", &inherited.config),
        ("BOARD_TIMINGS", &inherited.timings),
        ("BOARD_CALLER_DIR", &inherited.caller),
        ("BOARD_DAY_START", &inherited.day_start),
        ("BOARD_BIN", &inherited.binary),
        (CHECK_VARIABLE, &inherited.check),
    ]
    .into_iter()
    .filter_map(|(key, value)| Some((key, value.clone()?)));
    let usage_log = USAGE_LOG.into_iter().filter_map(|name| {
        let value = inherited.inherited.0.get(name)?;
        Some((name, value.clone()))
    });
    let switches = (inherited.inherited.0.iter())
        .filter(|(name, _)| switch::is_usage_log_switch(name))
        .map(|(name, value)| (name.as_str(), value.clone()));
    let trace = (crumbkit::trace::child_env().into_iter())
        .map(|(name, value)| (name, OsString::from(value)));
    passed
        .chain(own)
        .chain(usage_log)
        .chain(switches)
        .chain(trace)
        .chain([
            (DEPTH_VARIABLE, OsString::from(depth.to_string())),
            (
                PLUGIN_VARIABLE,
                (inherited.plugin.clone()).unwrap_or_else(|| OsString::from(plugin.as_str())),
            ),
        ])
        .collect()
}

impl Environment {
    /// What a Board that a process plugin offering `chosen`'s capability
    /// starts in `directory` reads: the variables `board call` gives
    /// that plugin, one call deeper, with `directory` as where it started.
    /// The known boards file it reads is this one's, so `day_start` stays.
    pub fn nested(&self, chosen: &Chosen, directory: &Path) -> Result<Self, CallError> {
        self.nested_as(&chosen.capability().env, &chosen.manifest.name, directory)
    }

    /// [`Environment::nested`] for the plugin `plugin` passing `pass`, as
    /// a plugin's starlark code, which has no manifest of its own, runs.
    pub fn nested_as(
        &self,
        pass: &[VariableName],
        plugin: &PluginName,
        directory: &Path,
    ) -> Result<Self, CallError> {
        let depth = self.depth()?;
        let given = environment(self, pass, depth + 1, plugin);
        // The last of a name is the one a process sees.
        let get = |name: &str| {
            (given.iter().rev())
                .find(|(given, _)| *given == name)
                .map(|(_, value)| value.clone())
        };
        Ok(Self {
            path: get("PATH"),
            home: get("HOME"),
            lang: get("LANG"),
            tz: get("TZ"),
            cache: get("XDG_CACHE_HOME"),
            data: get("XDG_DATA_HOME"),
            config: get("XDG_CONFIG_HOME"),
            depth: get(DEPTH_VARIABLE),
            timings: get("BOARD_TIMINGS"),
            caller: Some(directory.as_os_str().to_owned()),
            day_start: self.day_start.clone(),
            utc_offset: self.utc_offset,
            plugin: get(PLUGIN_VARIABLE),
            binary: get("BOARD_BIN"),
            check: get(CHECK_VARIABLE),
            inherited: (given.into_iter())
                .map(|(name, value)| (OsString::from(name), value))
                .collect(),
            gitleaks: self.gitleaks.clone(),
        })
    }
}

/// The variables a process plugin offering `chosen`'s capability would see,
/// for a built-in plugin to pass on to a child it starts, such as an agent.
pub fn passed(
    chosen: &Chosen,
    inherited: &Environment,
) -> Result<Vec<(String, OsString)>, CallError> {
    passed_as(&chosen.capability().env, &chosen.manifest.name, inherited)
}

/// [`passed`] for the plugin `plugin` passing `pass`, as a plugin's
/// starlark code, which has no manifest of its own, runs.
pub fn passed_as(
    pass: &[VariableName],
    plugin: &PluginName,
    inherited: &Environment,
) -> Result<Vec<(String, OsString)>, CallError> {
    let depth = inherited.depth()?;
    Ok(
        (environment(inherited, pass, depth + 1, plugin).into_iter())
            .map(|(name, value)| (name.to_owned(), value))
            .collect(),
    )
}

/// A call Board refuses, or the plugin's own refusal.
#[derive(Debug, thiserror::Error)]
pub enum CallError {
    #[error(transparent)]
    Discovery { source: DiscoveryError },
    #[error("BOARD_CALL_DEPTH {text:?} is not a whole number")]
    BadDepth { text: OsString },
    #[error("this call is nested {depth} deep, and calls nest at most {MAX_DEPTH} deep")]
    TooDeep { depth: u32 },
    #[error("plugin {plugin} is not installed")]
    NotInstalled { plugin: PluginName },
    #[error(
        "plugin {plugin} has no capability {capability}; it offers {}",
        list(offered)
    )]
    NoCapability {
        plugin: PluginName,
        capability: CapabilityName,
        offered: Vec<CapabilityName>,
    },
    #[error(
        "{}.{capability} was removed in release {}; plugin {plugin} has no capability {capability}",
        gone.former, gone.release
    )]
    Removed {
        plugin: PluginName,
        capability: CapabilityName,
        gone: Box<Removed>,
        offered: Vec<CapabilityName>,
    },
    #[error(
        "no installed plugin offers capability {capability}{}",
        nearest.as_ref().map_or_else(String::new, |nearest| format!("; the nearest is {nearest}"))
    )]
    NotOffered {
        capability: CapabilityName,
        nearest: Option<CapabilityName>,
    },
    #[error("plugin {plugin} has a bad manifest: {source}")]
    BadManifest {
        plugin: PluginName,
        source: ManifestError,
    },
    #[error("plugin {plugin} is installed but this board does not enable it")]
    NotEnabled { plugin: PluginName },
    #[error("plugin {plugin} is built into Board and also installed at {}", directory.display())]
    Duplicate {
        plugin: PluginName,
        directory: PathBuf,
    },
    #[error(
        "capability {capability} is offered by more than one enabled plugin: {}",
        list(plugins)
    )]
    Ambiguous {
        capability: CapabilityName,
        plugins: Vec<PluginName>,
    },
    #[error(
        "{name} names more than one plugin, as a former name or a name: {}",
        list(plugins)
    )]
    FormerNameTaken {
        name: PluginName,
        capability: CapabilityName,
        plugins: Vec<PluginName>,
    },
    #[error("the input is not one strict JSON document: {source}")]
    InputJson {
        plugin: PluginName,
        capability: CapabilityName,
        source: JsonError,
    },
    #[error("the input to capability {capability} {source}")]
    Input {
        plugin: PluginName,
        capability: CapabilityName,
        source: RecordError,
    },
    #[error("plugin {plugin} cannot be run: {source}")]
    Start {
        plugin: PluginName,
        source: std::io::Error,
    },
    #[error("plugin {plugin} took longer than its time limit and was stopped")]
    Timeout { plugin: PluginName, stderr: Vec<u8> },
    #[error("plugin {plugin} wrote more stdout than its limit and was stopped")]
    TooLarge { plugin: PluginName, stderr: Vec<u8> },
    #[error("plugin {plugin} gave a bad answer: {reason}")]
    BadOutput {
        plugin: PluginName,
        reason: BadOutput,
        stderr: Vec<u8>,
    },
    #[error("plugin {plugin} failed with exit {} and no error document", exit_text(*exit))]
    Failed {
        plugin: PluginName,
        exit: Option<i32>,
        stderr: Vec<u8>,
    },
    #[error("{}", failure.message)]
    Plugin {
        plugin: PluginName,
        failure: Box<PluginFailure>,
        stderr: Vec<u8>,
    },
}

fn list<T: fmt::Display>(names: &[T]) -> String {
    if names.is_empty() {
        return "none".to_owned();
    }
    names
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(", ")
}

fn exit_text(exit: Option<i32>) -> String {
    exit.map_or_else(|| "by signal".to_owned(), |code| code.to_string())
}

impl CallError {
    /// The end of the plugin's stderr, when it ran.
    fn stderr(&self) -> Option<&Vec<u8>> {
        match self {
            Self::Timeout { stderr, .. }
            | Self::TooLarge { stderr, .. }
            | Self::BadOutput { stderr, .. }
            | Self::Failed { stderr, .. }
            | Self::Plugin { stderr, .. } => Some(stderr),
            _ => None,
        }
    }

    /// This error as Board reports it, with the end of the
    /// plugin's stderr when it ran, also under `stderr` in its fields. The
    /// plugin's own refusal keeps its code and fields, with `plugin` and
    /// `stderr` added, and the plugin's own hint when it gave one.
    pub fn refusal(&self) -> Refusal {
        let stderr = self.stderr();
        let (mut extra, mut first, mut at) = (Map::new(), None, None);
        let (mut faults, mut lines) = (Vec::new(), None);
        if let Some(stderr) = stderr {
            extra.insert("stderr".to_owned(), json!(String::from_utf8_lossy(stderr)));
        }
        let (code, plugin, capability) = match self {
            Self::Plugin {
                plugin, failure, ..
            } => return own_refusal(plugin, failure, extra, stderr),
            Self::Discovery { source } => (source.code(), None, None),
            Self::BadDepth { .. } | Self::TooDeep { .. } => (Code::PluginTooDeep, None, None),
            Self::NotInstalled { plugin } => (Code::PluginNotInstalled, Some(plugin), None),
            Self::NoCapability {
                plugin,
                capability,
                offered,
            }
            | Self::Removed {
                plugin,
                capability,
                offered,
                ..
            } => {
                extra.insert("offered".to_owned(), json!(offered));
                (Code::PluginNoCapability, Some(plugin), Some(capability))
            }
            Self::NotOffered {
                capability,
                nearest,
            } => {
                if let Some(nearest) = nearest {
                    extra.insert("nearest".to_owned(), json!(nearest));
                }
                (Code::PluginNoCapability, None, Some(capability))
            }
            Self::BadManifest { plugin, .. } => (Code::PluginBadManifest, Some(plugin), None),
            Self::NotEnabled { plugin } => (Code::PluginNotEnabled, Some(plugin), None),
            Self::Duplicate { plugin, .. } => (Code::PluginDuplicate, Some(plugin), None),
            Self::Ambiguous {
                capability,
                plugins,
            }
            | Self::FormerNameTaken {
                capability,
                plugins,
                ..
            } => {
                extra.insert("plugins".to_owned(), json!(plugins));
                first = plugins.first();
                (Code::PluginAmbiguous, None, Some(capability))
            }
            Self::InputJson {
                plugin, capability, ..
            } => (Code::PluginBadInput, Some(plugin), Some(capability)),
            Self::Input {
                plugin,
                capability,
                source,
            } => {
                let (RecordError::Invalid { pointer, .. }
                | RecordError::MalformedReference { pointer, .. }) = source;
                at = Some(pointer.clone());
                faults = source.fields().faults;
                // Text prints each fault the schema lists on its own line.
                let (said, rest) = source.lines();
                lines = Some((format!("the input to capability {capability} {said}"), rest));
                (Code::PluginBadInput, Some(plugin), Some(capability))
            }
            Self::Failed { plugin, .. } => (Code::PluginFailed, Some(plugin), None),
            Self::Start { plugin, .. } => (Code::PluginNotStarted, Some(plugin), None),
            Self::Timeout { plugin, .. } => (Code::PluginTimeout, Some(plugin), None),
            Self::TooLarge { plugin, .. } => (Code::PluginTooLarge, Some(plugin), None),
            Self::BadOutput { plugin, .. } => (Code::PluginBadOutput, Some(plugin), None),
        };
        let fields = Fields {
            plugin: plugin.cloned(),
            capability: capability.cloned(),
            pointer: at,
            faults,
            ..Fields::default()
        };
        let mut json = fields.json();
        json.extend(extra);
        // An ambiguous capability's hint shows a call naming the first plugin.
        let hinted = Fields {
            plugin: first.cloned().or(fields.plugin),
            ..fields
        };
        let mut refusal = Refusal {
            fields: json,
            stderr: stderr.map(|stderr| stderr.as_slice().into()),
            ..Refusal::new(code, self, &hinted)
        };
        // A removed capability's manifest says what replaces it.
        if let Self::Removed { gone, .. } = self {
            refusal.hint = Some(gone.instead.clone());
        }
        match lines {
            Some((said, rest)) => refusal.with_lines(said, rest),
            None => refusal,
        }
    }
}

/// A plugin's own refusal: its code, message, hint and fields, with
/// `plugin` and Board's `extra` fields added.
fn own_refusal(
    plugin: &PluginName,
    failure: &PluginFailure,
    extra: Map<String, Value>,
    stderr: Option<&Vec<u8>>,
) -> Refusal {
    let mut fields = failure.fields.clone();
    fields.insert("plugin".to_owned(), json!(plugin));
    fields.extend(extra);
    let (code, message) = (failure.code.clone(), failure.message.clone());
    Refusal {
        hint: failure.hint.clone(),
        stderr: stderr.map(|stderr| stderr.as_slice().into()),
        ..Refusal::plugin(code, message, fields)
    }
}

#[cfg(test)]
mod tests;
