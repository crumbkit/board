//! `board plugin list`'s blobs, and `board plugin copy`, `check` and `run`
//! (docs/plugins/starlark.md, Commands).

use board_model::{Code, PluginName, Refusal};
use board_plugin::{CallError, Target};
use board_plugin_runtime::{CodeError, Limits, Runtime, function_name};
use serde_json::{Value, json};

use super::hosting::Hosting;
use super::load::{
    Loaded, Origin, Shipped, in_board, module_path, record_path, refused, shipped_code, source_path,
};
use super::record::copied;
use crate::plugins::{CallFailed, Plugins};
use crate::{Board, Host, Limit};

/// One plugin with starlark code, as `board plugin list` shows it.
#[derive(Debug)]
pub struct StarlarkPlugin {
    pub name: String,
    pub origin: Origin,
    /// The blob of its code manifest: the board's copy's, else the shipped
    /// code's; none when the copy does not parse.
    pub blob: Option<String>,
    /// The built-in plugin it customises.
    pub customises: Option<String>,
    /// Why its code cannot be read.
    pub problem: Option<Box<Refusal>>,
}

/// What `board plugin copy` wrote.
#[derive(Debug)]
pub struct Copied {
    pub name: String,
    pub record: String,
    pub source: String,
}

/// What `board plugin check` found: each function, defined.
#[derive(Debug)]
pub struct CodeChecked {
    pub name: String,
    pub functions: Vec<String>,
}

/// What `board plugin run` returned.
#[derive(Debug)]
pub struct CodeRan {
    pub name: String,
    pub capability: String,
    pub output: Value,
}

/// Each plugin record at `/plugins/<name>/plugin`.
const PLUGIN_ROWS: &str = "SELECT logical FROM records \
     WHERE type = 'board/plugin/v1' AND logical GLOB '/plugins/*/plugin' \
     AND logical NOT GLOB '/plugins/*/*/*' ORDER BY logical";

/// The name `board plugin list` reads the board as: `plugin`, after the
/// `board plugin` commands.
fn lister() -> PluginName {
    "plugin"
        .parse()
        .expect("plugin is a plugin name; a test lists a board's plugins")
}

/// The board's plugin at `/plugins/<name>/`, or none when the board holds
/// no record there. A record at the path of a built-in plugin, one of
/// `built_in`, is a copy of that plugin, whatever else its record says, so
/// one that does not customise that same plugin is
/// `board::plugin::code_invalid`.
fn in_board_as(
    host: &dyn Host,
    name: &str,
    built_in: &[String],
) -> Result<Option<Loaded>, Box<Refusal>> {
    let code = in_board(host, name)?;
    let built = built_in.iter().any(|each| each == name);
    if let Some(code) = &code
        && built
        && code.record.customises.as_deref() != Some(name)
    {
        return Err(Box::new(refused(
            Code::PluginCodeInvalid,
            format!(
                "the record at {} must say \"customises\": \"{name}\", because {name} is a built-in plugin",
                record_path(name)
            ),
            &[("name", json!(name)), ("path", json!(record_path(name)))],
            Some("a board's own plugin needs a name that no built-in plugin has"),
        )));
    }
    Ok(code)
}

/// The board's copy of `name`, refused as missing when the board holds
/// none.
fn held(host: &dyn Host, name: &str, built_in: &[String]) -> Result<Loaded, Box<Refusal>> {
    in_board_as(host, name, built_in)?.ok_or_else(|| {
        refused(
            Code::PluginCodeMissing,
            format!("this board holds no plugin at {}", record_path(name)),
            &[("name", json!(name))],
            None,
        )
        .into()
    })
}

/// The board's copy of `name`, else the shipped code of that name.
fn found(
    (shipped, built_in): (&[&Shipped], &[String]),
    host: &dyn Host,
    name: &str,
) -> Result<Loaded, Box<Refusal>> {
    if let Some(copy) = in_board_as(host, name, built_in)? {
        return Ok(copy);
    }
    match shipped.iter().find(|each| each.plugin == name) {
        Some(each) => Ok(shipped_code(each)),
        None => held(host, name, built_in),
    }
}

/// The functions `code` must define: one for each capability it customises
/// or offers.
fn functions(shipped: &[&Shipped], code: &Loaded) -> Result<Vec<String>, Box<Refusal>> {
    let names: Vec<String> = match &code.record.customises {
        Some(customised) => {
            let each =
                (shipped.iter().find(|each| each.plugin == customised)).ok_or_else(|| {
                    refused(
                    Code::PluginCodeInvalid,
                    format!("{} customises {customised}, which ships no starlark code", code.name),
                    &[("name", json!(code.name))],
                    Some("name in customises a plugin that `board plugin list` shows with a blob"),
                )
                })?;
            each.capabilities
                .iter()
                .map(|name| (*name).to_owned())
                .collect()
        }
        None => (code.record.capabilities.iter())
            .map(|each| each.name.clone())
            .collect(),
    };
    Ok(names.iter().map(|name| function_name(name)).collect())
}

/// The first of `paths` the board holds a file or a record at.
fn held_any(host: &dyn Host, paths: &[&str]) -> Result<Option<String>, Box<Refusal>> {
    let logical = (paths.iter())
        .map(|path| super::load::path(path))
        .collect::<Result<Vec<_>, _>>()?;
    let read = (host.get_each(&logical)).map_err(|error| Box::new(error.refusal("get")))?;
    for (path, each) in paths.iter().zip(read) {
        match each {
            Err(error) if error.code() == Code::PathNotFound => {}
            Ok(_) | Err(crate::ReadError::NotARecord { .. }) => {
                return Ok(Some((*path).to_owned()));
            }
            Err(error) => return Err(Box::new(error.refusal("get"))),
        }
    }
    Ok(None)
}

/// Why the board's copy of `name` lists no blob: its code does not parse,
/// so the modules it loads are unknown.
fn unparsed(name: &str, error: &CodeError) -> Refusal {
    let fields = [("name", json!(name)), ("line", json!(error.line()))];
    refused(error.code(), error.to_string(), &fields, None)
}

fn compile_schema(
    schema: &serde_json::Map<String, Value>,
    code: Code,
    what: &str,
) -> Result<board_validate::Schema, Box<Refusal>> {
    board_validate::Schema::compile(Value::Object(schema.clone())).map_err(|error| {
        Box::new(refused(
            code,
            format!("the {what} schema does not compile: {error}"),
            &[],
            None,
        ))
    })
}

/// `value` checked against `schema`, or refused with `PluginBadInput`.
fn admitted_input(
    schema: &serde_json::Map<String, Value>,
    value: &Value,
) -> Result<(), Box<Refusal>> {
    let compiled = compile_schema(schema, Code::PluginBadInput, "input")?;
    compiled.listed(value).map_err(|error| {
        let error = error.with_smallest(&compiled);
        let fields = error.fields().json();
        let named: Vec<(&str, Value)> = fields
            .iter()
            .map(|(k, v)| (k.as_str(), v.clone()))
            .collect();
        let (first, rest) = error.lines();
        let msg = format!("the input is refused by its schema: {error}");
        let refusal = refused(Code::PluginBadInput, msg, &named, None);
        Box::new(refusal.with_lines(format!("the input is refused by its schema: {first}"), rest))
    })
}

impl Board {
    /// The starlark code each built-in plugin ships.
    pub fn shipped(&self) -> Vec<&'static Shipped> {
        (self.built_in.0.iter())
            .filter_map(|plugin| plugin.starlark())
            .collect()
    }

    /// Each plugin with starlark code: the board's own and its copies, then
    /// each shipped one the board holds no copy of.
    pub fn starlark_plugins(
        &self,
        plugins: &Plugins<'_>,
    ) -> Result<Vec<StarlarkPlugin>, Box<Refusal>> {
        let shipped = self.shipped();
        let built_in = self.built_in.names();
        let listing = |host: &dyn Host| {
            let report =
                (host.query(PLUGIN_ROWS, Limit::ALL)).map_err(|error| Box::new(error.refusal()))?;
            let mut rows = Vec::new();
            for logical in report.rows.iter().filter_map(|row| row.first()?.as_str()) {
                let name = (logical.strip_prefix("/plugins/"))
                    .and_then(|rest| rest.strip_suffix("/plugin"))
                    .unwrap_or_default();
                let (blob, customises, problem) = match in_board_as(host, name, &built_in) {
                    Ok(Some(copy)) => match super::load::program(host, &copy, &Limits::default()) {
                        Ok(p) => (Some(p.blob.to_string()), copy.record.customises, None),
                        Err(e) => (
                            None,
                            copy.record.customises,
                            Some(Box::new(unparsed(name, &e))),
                        ),
                    },
                    Ok(None) => continue,
                    Err(problem) => (None, None, Some(problem)),
                };
                rows.push(StarlarkPlugin {
                    name: name.to_owned(),
                    origin: Origin::Board,
                    blob,
                    customises,
                    problem,
                });
            }
            Ok::<_, Box<Refusal>>(rows)
        };
        let mut rows = self.hosting(plugins, &lister(), listing)?.returned?;
        for each in &shipped {
            if !rows.iter().any(|row| row.name == each.plugin) {
                let blob =
                    super::load::shipped_blob(each, &|bytes| self.repository().blob_id(bytes));
                rows.push(StarlarkPlugin {
                    name: each.plugin.to_owned(),
                    origin: Origin::Shipped,
                    blob: blob.map(|blob| blob.to_string()),
                    customises: Some(each.plugin.to_owned()),
                    problem: None,
                });
            }
        }
        rows.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(rows)
    }

    /// Copies the starlark code the built-in plugin `name` ships into
    /// `/plugins/<name>/`, refusing when Board ships none of that name or
    /// the board already holds a copy.
    pub fn plugin_copy(
        &self,
        plugins: &Plugins<'_>,
        name: &PluginName,
    ) -> Result<Copied, Box<Refusal>> {
        let shipped = self.shipped();
        let Some(each) = shipped.iter().find(|each| each.plugin == name.as_str()) else {
            let names: Vec<&str> = shipped.iter().map(|each| each.plugin).collect();
            let shipping = if names.is_empty() {
                "none".to_owned()
            } else {
                names.join(", ")
            };
            let msg =
                format!("Board ships no starlark code for {name}; it ships it for {shipping}");
            return Err(
                refused(Code::PluginCodeMissing, msg, &[("name", json!(name))], None).into(),
            );
        };
        let (record, source) = (record_path(name.as_str()), source_path(name.as_str()));
        let mut lines = vec![
            json!({"path": record, "expect": "none", "record": copied(each.summary, each.plugin)}),
            json!({"path": source, "expect": "none", "text": each.source}),
        ];
        for (file, text) in each.modules {
            let at = module_path(name.as_str(), file);
            lines.push(json!({"path": at, "expect": "none", "text": text}));
        }
        let paths: Vec<&str> = lines
            .iter()
            .filter_map(|line| line["path"].as_str())
            .collect();
        if let Some(path) = self
            .hosting(plugins, name, |host| held_any(host, &paths))?
            .returned?
        {
            let msg = format!("this board already holds {path}, which the copy of {name} writes");
            let fields = [("name", json!(name)), ("path", json!(path))];
            return Err(refused(Code::PluginCodeExists, msg, &fields, None).into());
        }
        let text = lines
            .iter()
            .map(Value::to_string)
            .collect::<Vec<_>>()
            .join("\n");
        (self.put_batch(&mut text.as_bytes())).map_err(|error| Box::new(error.refusal()))?;
        Ok(Copied {
            name: name.to_string(),
            record,
            source,
        })
    }

    /// Parses the plugin `name`'s starlark code, the board's copy or else
    /// the shipped code, and checks that it defines a function for each
    /// capability it offers or customises.
    pub fn plugin_check(
        &self,
        plugins: &Plugins<'_>,
        name: &PluginName,
    ) -> Result<CodeChecked, Box<Refusal>> {
        let shipped = self.shipped();
        let built_in = self.built_in.names();
        let checking = |host: &dyn Host| {
            let code = found((&shipped, &built_in), host, name.as_str())?;
            let wanted = functions(&shipped, &code)?;
            let limits = Limits::default();
            let refusal = |code: Code, message: String, line: Option<usize>| {
                refused(
                    code,
                    message,
                    &[("name", json!(name)), ("line", json!(line))],
                    None,
                )
                .into()
            };
            let invalid = |message, line| refusal(Code::PluginCodeInvalid, message, line);
            // Source that nests too deep keeps its own code, so its hint
            // says to split the expression rather than to fix a typo.
            let program = super::load::program(host, &code, &limits)
                .map(|parsed| parsed.program)
                .map_err(|error| refusal(error.code(), error.to_string(), error.line()))?;
            let names: Vec<&str> = wanted.iter().map(String::as_str).collect();
            let missing = (Runtime::shared_board().missing(&program, &names, &limits))
                .map_err(|error| invalid(error.to_string(), error.line()))?;
            if !missing.is_empty() {
                let message = format!("{name} defines no function {}", missing.join(", "));
                return Err(invalid(message, None));
            }
            Ok(CodeChecked {
                name: name.to_string(),
                functions: wanted,
            })
        };
        self.hosting(plugins, name, checking)?.returned
    }

    /// Runs the capability `capability` of the board's own plugin `name`
    /// with `input`, checked against the capability's input and output
    /// schemas, and gives the warnings it printed. A board's copy of a
    /// built-in plugin's code runs only here, and only while the board
    /// enables that plugin: its input and output are checked against the
    /// built-in plugin's schemas, and the plugins it calls run their built-in
    /// code.
    pub fn plugin_run(
        &self,
        plugins: &Plugins<'_>,
        (name, capability): (&PluginName, &str),
        input: &Value,
    ) -> Result<Hosting<CodeRan>, Box<Refusal>> {
        let shipped = self.shipped();
        let built_in = self.built_in.names();
        let running = |host: &dyn Host| {
            let code = held(host, name.as_str(), &built_in)?;
            if let Some(customised) = &code.record.customises {
                // A copy of a plugin that ships no code is refused as
                // `plugin check` refuses it.
                functions(&shipped, &code)?;
                let copy = (&code, customised.as_str(), shipped.as_slice());
                return self.run_copy(host, plugins, copy, capability, input);
            }
            let offered = (code.record.capabilities.iter())
                .find(|each| each.name == capability)
                .ok_or_else(|| {
                    refused(
                        Code::PluginNoCapability,
                        format!("{name} offers no capability {capability}"),
                        &[("name", json!(name)), ("capability", json!(capability))],
                        Some(
                            "run a capability the plugin's record at /plugins/<name>/plugin lists",
                        ),
                    )
                })?;
            admitted_input(&offered.input, input)?;
            let output_schema = compile_schema(&offered.output, Code::PluginBadOutput, "output")?;
            let checks = super::Offered {
                output: Some(&output_schema),
                ..super::Offered::default()
            };
            let ran = super::run(host, (&code, &shipped), (capability, input), checks)?;
            Ok(CodeRan {
                name: name.to_string(),
                capability: capability.to_owned(),
                output: ran.output,
            })
        };
        let mut hosted = self.hosting(plugins, name, running)?;
        self.shown_warnings(&mut hosted.warnings);
        Ok(Hosting {
            returned: hosted.returned?,
            warnings: hosted.warnings,
        })
    }

    /// Runs `code`, a board's copy of the built-in plugin `customised`, as
    /// that plugin's `capability`: refused as `board call` refuses it when
    /// the board does not enable the plugin or the plugin offers no such
    /// capability, with `input` checked against the built-in capability's
    /// input schema and the output against its output schema, within its
    /// timeout. A copy runs no programs.
    fn run_copy(
        &self,
        host: &dyn Host,
        plugins: &Plugins<'_>,
        (code, customised, shipped): (&Loaded, &str, &[&Shipped]),
        capability: &str,
        input: &Value,
    ) -> Result<CodeRan, Box<Refusal>> {
        let refusal = |error: CallError| Box::new(CallFailed::from(error).refusal());
        let target = Target::Named {
            plugin: (customised.parse()).map_err(|error: board_model::NameError| {
                refused(
                    Code::PluginCodeInvalid,
                    format!(
                        "{} customises {customised}, which is not a plugin name: {error}",
                        code.name
                    ),
                    &[("name", json!(code.name))],
                    None,
                )
            })?,
            capability: (capability.parse()).map_err(|error: board_model::NameError| {
                refused(
                    Code::PluginNoCapability,
                    format!("{capability} is not a capability name: {error}"),
                    &[
                        ("name", json!(code.name)),
                        ("capability", json!(capability)),
                    ],
                    None,
                )
            })?,
        };
        let offered = (self.offered(plugins.directory))
            .map_err(|source| refusal(CallError::Discovery { source }))?;
        let chosen =
            board_plugin::choose(offered, &self.config().plugins, &target).map_err(refusal)?;
        if let Some(directory) = chosen.origin.shadows() {
            return Err(refusal(CallError::Duplicate {
                plugin: chosen.manifest.name.clone(),
                directory: directory.to_path_buf(),
            }));
        }
        let bytes = serde_json::to_vec(input).unwrap_or_default();
        board_plugin::input(&chosen, &bytes).map_err(refusal)?;
        let offered = chosen.capability();
        let checks = super::Offered {
            timeout: offered.timeout,
            output: Some(&offered.output),
            programs: None,
        };
        let ran = super::run(host, (code, shipped), (capability, input), checks)?;
        Ok(CodeRan {
            name: code.name.clone(),
            capability: capability.to_owned(),
            output: ran.output,
        })
    }
}
