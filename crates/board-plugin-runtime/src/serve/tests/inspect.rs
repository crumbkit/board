//! Tests for `board.locate`, `board.query`, `board.log` and `board.capabilities`.

use board_model::Code;
use serde_json::json;

use super::*;

#[test]
fn locate_returns_location_or_error_and_checks_reach_on_both_asked_and_display() {
    let result = output(
        r#"
def f(_):
    ok, err = board.locate('/docs/a.md')
    miss, err2 = board.locate('/docs/new.md', missing = True)
    none, failed = board.locate('/broken/x')
    return {'ok': ok, 'err': err, 'miss': miss, 'err2': err2, 'none': none, 'failed': failed}
"#,
    );
    assert_eq!(result["ok"]["display"], "/docs/a.md");
    assert_eq!(result["ok"]["exists"], true);
    assert_eq!(result["err"], Value::Null);
    assert_eq!(result["miss"]["exists"], false);
    assert_eq!(result["err2"], Value::Null);
    assert_eq!(result["none"], Value::Null);
    assert_eq!(result["failed"]["code"], "board::mount::commit_missing");

    // Protected asked path ends the run before asking the host.
    let (ended, asked) = serve(
        "def f(_):\n    return board.locate('/effects/a')\n",
        &Limits::default(),
    );
    assert_eq!(
        ended.unwrap_err().code(),
        Code::PluginProtected.as_str()
    );
    assert!(asked.is_empty());

    // Link resolving to a protected display path also ends the run.
    let (ended, _) = serve(
        "def f(_):\n    return board.locate('/link/to-effect')\n",
        &Limits::default(),
    );
    assert_eq!(
        ended.unwrap_err().code(),
        Code::PluginProtected.as_str()
    );
}

#[test]
fn query_log_and_capabilities_return_answers_or_errors_and_check_reach() {
    let result = output(
        r#"
def f(_):
    rows, qerr = board.query('SELECT 1')
    bad_rows, bad_err = board.query('BAD SQL')
    hist, lerr = board.log('/docs/a.md')
    no_hist, missing_err = board.log('/missing')
    caps = board.capabilities()
    return {
        'rows': rows, 'qerr': qerr,
        'bad_rows': bad_rows, 'bad_err': bad_err,
        'hist': hist, 'lerr': lerr,
        'no_hist': no_hist, 'missing_err': missing_err,
        'caps': caps,
    }
"#,
    );
    assert_eq!(result["rows"], json!([["SELECT 1"]]));
    assert_eq!(result["qerr"], Value::Null);
    assert_eq!(result["bad_rows"], Value::Null);
    assert_eq!(result["bad_err"]["code"], "board::query::syntax");
    assert_eq!(result["hist"]["complete"], true);
    assert_eq!(result["hist"]["entries"][0]["blob"], "0123");
    assert_eq!(result["lerr"], Value::Null);
    assert_eq!(result["no_hist"], Value::Null);
    assert_eq!(result["missing_err"]["code"], "board::path::not_found");
    assert_eq!(result["caps"]["lint.handoffs"]["read_only"], true);
    assert_eq!(result["caps"]["projects.new"]["read_only"], false);

    // Log checks reach on both asked path and resolved display path.
    for path in ["/effects/a", "/link/to-effect"] {
        let source = format!("def f(_):\n    return board.log('{path}')\n");
        let (ended, _) = serve(&source, &Limits::default());
        assert_eq!(
            ended.unwrap_err().code(),
            Code::PluginProtected.as_str(),
            "{path}"
        );
    }
}
