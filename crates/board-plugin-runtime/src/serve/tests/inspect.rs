//! Tests for `board.locate`, `board.entries`, `board.log` and `board.capabilities`.

use board_model::Code;
use serde_json::json;

use super::*;

#[test]
fn locate_returns_location_or_error_and_checks_reach_on_both_asked_and_display() {
    let result = output(
        r"
def f(_):
    ok, err = board.locate('/docs/a.md')
    miss, err2 = board.locate('/docs/new.md', missing = True)
    none, failed = board.locate('/broken/x')
    return {'ok': ok, 'err': err, 'miss': miss, 'err2': err2, 'none': none, 'failed': failed}
",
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
    assert_eq!(ended.unwrap_err().code(), Code::PluginProtected.as_str());
    assert_eq!(asked, []);

    // Link resolving to a protected display path also ends the run.
    let (ended, _) = serve(
        "def f(_):\n    return board.locate('/link/to-effect')\n",
        &Limits::default(),
    );
    assert_eq!(ended.unwrap_err().code(), Code::PluginProtected.as_str());
}

#[test]
fn entries_filters_protected_paths_and_refuses_protected_under() {
    let mut with_mount = setup();
    with_mount.reach.mounts = vec!["/repos/sub".to_owned()];
    let limits = Limits::default();
    let run = |source: &str| {
        let program = Program::parse("code.star", source, &limits).expect("parses");
        let mut host = Memory::default();
        let result = Runtime::board().serve(
            &program,
            "f",
            &json!({}),
            with_mount.clone(),
            &limits,
            &mut host,
        );
        (result, host.asked)
    };

    // Every `.board/`, `/effects/`, `/orders/`, and mounted `effects/`/`orders/`
    // row is dropped before returning to Starlark.
    let (finished, asked) = run(r"
def f(_):
    rows = board.entries(under = '/', glob = '/*', recursive = False, text = True)
    return {'paths': [r['path'] for r in rows], 'text': rows[0]['text']}
");
    let out = finished.expect("runs").output;
    assert_eq!(
        out["paths"],
        json!(["/projects/a/handoff.md", "/repos/sub/notes/ok.md"])
    );
    assert_eq!(out["text"], "# Hi\n");
    assert_eq!(
        asked,
        vec![Ask::Entries {
            under: Some("/".to_owned()),
            glob: Some("/*".to_owned()),
            recursive: false,
            text: true,
        }]
    );

    // Returned list is frozen.
    let (ended, _) = run("def f(_):\n    board.entries()[0]['path'] = '/x'\n    return {}\n");
    assert_eq!(ended.unwrap_err().code(), "board::plugin::run_failed");

    // Protected `under` paths end the run before asking the host.
    for under in [
        "/effects",
        "/effects/pending",
        "/orders",
        "/.board",
        "/repos/sub/.board",
        "/repos/sub/effects",
        "/repos/sub/orders",
    ] {
        let source =
            format!("def f(_):\n    return {{'rows': board.entries(under = '{under}')}}\n");
        let (ended, asked) = run(&source);
        assert_eq!(
            ended.unwrap_err().code(),
            Code::PluginProtected.as_str(),
            "{under}"
        );
        assert_eq!(asked, [], "{under}");
    }
}

#[test]
fn log_and_capabilities_return_answers_or_errors_and_check_reach() {
    let result = output(
        r"
def f(_):
    hist, lerr = board.log('/docs/a.md')
    no_hist, missing_err = board.log('/missing')
    caps = board.capabilities()
    return {
        'hist': hist, 'lerr': lerr,
        'no_hist': no_hist, 'missing_err': missing_err,
        'caps': caps,
    }
",
    );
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
