//! Running gh, the GitHub CLI, which every capability that reaches GitHub
//! goes through.

use std::path::Path;
use std::time::Duration;

use board_ops::{Host, PluginError, Run};
use board_plugin::child::Exited;
use serde_json::{Map, Value};

use crate::git::{MODEL_VARIABLES, tail, unfinished};

/// How long gh may run.
pub(crate) const TIMEOUT: Duration = Duration::from_secs(20);
/// The code of every failure of gh.
const FAILED: &str = "github::gh::failed";
/// What gh prints on stderr when GitHub answers 404.
const NOT_FOUND: &str = "(HTTP 404)";
/// What a failure says to do when gh itself failed.
const CHECK_GH: &str = "check gh on PATH and `gh auth status`";

/// The variables gh reads for its account and configuration, which Board
/// passes a capability that runs gh.
pub(crate) const ENV: [&str; 3] = ["GH_TOKEN", "GITHUB_TOKEN", "GH_CONFIG_DIR"];

/// The JSON object `gh api <endpoint>` prints, or none when GitHub answers
/// 404. Anything else that is not an object is `github::gh::failed`, whose
/// message carries the end of gh's stderr.
pub(crate) fn api(
    host: &dyn Host,
    endpoint: &str,
) -> Result<Option<Map<String, Value>>, PluginError> {
    let arguments = ["api".to_owned(), endpoint.to_owned()];
    let ran = host.run(&Run {
        program: "gh",
        arguments: &arguments,
        directory: None,
        input: b"",
        deadline: TIMEOUT,
        added: &[],
    });
    let exited = ran.map_err(|error| failed(endpoint, &unfinished(&error, TIMEOUT), CHECK_GH))?;
    let stderr = String::from_utf8_lossy(&exited.stderr);
    let stderr = stderr.trim();
    if exited.code != Some(0) {
        if stderr.contains(NOT_FOUND) {
            return Ok(None);
        }
        return Err(failed(endpoint, &exited_with(&exited, stderr), CHECK_GH));
    }
    match serde_json::from_slice(&exited.stdout) {
        Ok(Value::Object(answer)) => Ok(Some(answer)),
        _ => Err(failed(endpoint, "printed no JSON object", CHECK_GH)),
    }
}

/// How long a read of every page of a list may run.
const PAGES_TIMEOUT: Duration = Duration::from_mins(1);

/// Each line `gh api --paginate --jq <jq> <endpoint>` prints, reading every
/// page of the list at `endpoint`. A failure, GitHub's 404 included, is
/// `github::gh::failed`, whose message carries the end of gh's stderr.
pub(crate) fn lines(host: &dyn Host, endpoint: &str, jq: &str) -> Result<Vec<String>, PluginError> {
    let arguments = ["api", "--paginate", "--jq", jq, endpoint].map(str::to_owned);
    let ran = host.run(&Run {
        program: "gh",
        arguments: &arguments,
        directory: None,
        input: b"",
        deadline: PAGES_TIMEOUT,
        added: &[],
    });
    let exited =
        ran.map_err(|error| failed(endpoint, &unfinished(&error, PAGES_TIMEOUT), CHECK_GH))?;
    if exited.code != Some(0) {
        let stderr = String::from_utf8_lossy(&exited.stderr);
        return Err(failed(
            endpoint,
            &exited_with(&exited, stderr.trim()),
            CHECK_GH,
        ));
    }
    let printed = String::from_utf8_lossy(&exited.stdout);
    Ok(printed.lines().map(str::to_owned).collect())
}

/// How gh exited, and the end of `stderr`, as a phrase after its name.
fn exited_with(exited: &Exited, stderr: &str) -> String {
    let code = exited
        .code
        .map_or_else(|| "on a signal".to_owned(), |code| code.to_string());
    format!("exited {code}: {}", tail(stderr))
}

/// `github::gh::failed` for `gh api <endpoint>`, saying `why` and what to
/// do `then`.
pub(crate) fn failed(endpoint: &str, why: &str, then: &str) -> PluginError {
    let mut fields = Map::new();
    fields.insert("endpoint".to_owned(), Value::from(endpoint));
    PluginError {
        code: FAILED.to_owned(),
        message: format!("`gh api {endpoint}` {why}; {then}"),
        fields,
        hint: None,
    }
}

/// What a failure to send says, since gh may have sent the content before
/// it failed.
const UNSURE: &str = "it may have been sent, so look on GitHub before you run it again";

/// What `gh <arguments>` prints in `at` after reading `stdin`, or
/// `github::gh::failed` naming `named`. gh never sees the model
/// credentials.
pub(crate) fn send(
    host: &dyn Host,
    arguments: &[String],
    stdin: &str,
    named: &str,
    at: Option<&Path>,
) -> Result<String, PluginError> {
    send_within(host, arguments, stdin, named, at, TIMEOUT)
}

/// [`send`] given `deadline` in place of 20 seconds.
pub(crate) fn send_within(
    host: &dyn Host,
    arguments: &[String],
    stdin: &str,
    named: &str,
    at: Option<&Path>,
    deadline: Duration,
) -> Result<String, PluginError> {
    let exited = exit(host, arguments, stdin, named, at, deadline)?;
    if exited.code != Some(0) {
        let stderr = String::from_utf8_lossy(&exited.stderr);
        return Err(unsent(named, &exited_with(&exited, stderr.trim())));
    }
    Ok(String::from_utf8_lossy(&exited.stdout).into_owned())
}

/// How `gh <arguments>` exited in `at` after reading `stdin`, whatever its
/// code, or `github::gh::failed` naming `named` when it did not finish
/// within `deadline`. gh never sees the model credentials.
pub(crate) fn exit(
    host: &dyn Host,
    arguments: &[String],
    stdin: &str,
    named: &str,
    at: Option<&Path>,
    deadline: Duration,
) -> Result<Exited, PluginError> {
    let run = Run {
        program: "gh",
        arguments,
        directory: at,
        input: stdin.as_bytes(),
        deadline,
        added: &[],
    };
    (host.run_hiding(&run, &MODEL_VARIABLES))
        .map_err(|error| unsent(named, &unfinished(&error, deadline)))
}

/// The object GitHub answers `gh api --method POST <endpoint>` with `body`,
/// or none when gh fails saying `refused`, such as "Reference already
/// exists". Any other failure carries the end of gh's stderr, which holds
/// GitHub's message.
pub(crate) fn post(
    host: &dyn Host,
    endpoint: &str,
    body: &Value,
    refused: Option<&str>,
) -> Result<Option<Map<String, Value>>, PluginError> {
    let named = format!("gh api --method POST {endpoint}");
    let arguments = ["api", "--method", "POST", endpoint, "--input", "-"].map(str::to_owned);
    let exited = exit(host, &arguments, &body.to_string(), &named, None, TIMEOUT)?;
    let stderr = String::from_utf8_lossy(&exited.stderr);
    let stderr = stderr.trim();
    if exited.code != Some(0) {
        if refused.is_some_and(|refused| stderr.contains(refused)) {
            return Ok(None);
        }
        return Err(unsent(&named, &exited_with(&exited, stderr)));
    }
    match serde_json::from_slice(&exited.stdout) {
        Ok(Value::Object(answer)) => Ok(Some(answer)),
        _ => Err(unsent(&named, "answered with no JSON object")),
    }
}

/// What gh prints on stderr when GitHub refuses a request as invalid.
const UNPROCESSABLE: &str = "(HTTP 422)";

/// The object GitHub answers `gh api --method POST <endpoint>` with `body`,
/// or GitHub's message, with each error it lists, when it answers 422, which
/// means it took nothing. Any other failure is `github::gh::failed`.
pub(crate) fn post_or_rejected(
    host: &dyn Host,
    endpoint: &str,
    body: &Value,
) -> Result<Result<Map<String, Value>, String>, PluginError> {
    let named = format!("gh api --method POST {endpoint}");
    let arguments = ["api", "--method", "POST", endpoint, "--input", "-"].map(str::to_owned);
    let exited = exit(host, &arguments, &body.to_string(), &named, None, TIMEOUT)?;
    let stderr = String::from_utf8_lossy(&exited.stderr);
    let stderr = stderr.trim();
    let answer = serde_json::from_slice::<Value>(&exited.stdout).ok();
    if exited.code != Some(0) {
        if !stderr.contains(UNPROCESSABLE) {
            return Err(unsent(&named, &exited_with(&exited, stderr)));
        }
        let said = |key: &str| answer.as_ref().and_then(|answer| answer.get(key)).cloned();
        let message = said("message")
            .and_then(|message| message.as_str().map(str::to_owned))
            .unwrap_or_else(|| tail(stderr));
        let errors: Vec<String> = (said("errors").and_then(|errors| errors.as_array().cloned()))
            .unwrap_or_default()
            .iter()
            .map(|error| {
                error
                    .as_str()
                    .map_or_else(|| error.to_string(), str::to_owned)
            })
            .collect();
        return Ok(Err(if errors.is_empty() {
            message
        } else {
            format!("{message}: {}", errors.join("; "))
        }));
    }
    match answer {
        Some(Value::Object(answer)) => Ok(Ok(answer)),
        _ => Err(unsent(&named, "answered with no JSON object")),
    }
}

/// The object GitHub answers `gh api --method <method> <endpoint>` with
/// `body`, which holds an https `html_url`.
pub(crate) fn send_json(
    host: &dyn Host,
    method: &str,
    endpoint: &str,
    body: &Value,
) -> Result<(Map<String, Value>, String), PluginError> {
    let named = format!("gh api --method {method} {endpoint}");
    let arguments = ["api", "--method", method, endpoint, "--input", "-"].map(str::to_owned);
    let printed = send(host, &arguments, &body.to_string(), &named, None)?;
    match serde_json::from_str(&printed) {
        Ok(Value::Object(answer)) => {
            let url = (answer.get("html_url").and_then(Value::as_str))
                .filter(|url| url.starts_with("https://"))
                .map(str::to_owned);
            match url {
                Some(url) => Ok((answer, url)),
                None => Err(unsent(&named, "answered without an https html_url")),
            }
        }
        _ => Err(unsent(&named, "answered without an https html_url")),
    }
}

/// `github::gh::failed` for a command that sends content, which may have
/// reached GitHub before it failed.
pub(crate) fn unsent(named: &str, why: &str) -> PluginError {
    let mut fields = Map::new();
    fields.insert("command".to_owned(), Value::from(named));
    PluginError {
        code: FAILED.to_owned(),
        message: format!("`{named}` {why}; {UNSURE}, and {CHECK_GH}"),
        fields,
        hint: None,
    }
}
