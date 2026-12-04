//! A board's own plugins with starlark code, each failing in one way, and
//! `fine`, which succeeds, one word apart from each; and a board's copy
//! customising the tasks plugin, which a run of refuses. No built-in plugin
//! ships starlark code, so `plugin copy` cannot meet a copy the board
//! already holds here; `plugin_starlark.rs` registers a shipped plugin for it.

use super::*;

/// Each plugin's name and the body of its one function `go`.
const PLUGINS: [(&str, &str); 10] = [
    ("fine", "    return {}"),
    ("broken", "    return {"),
    ("failing", "    fail('stopped')"),
    ("output", "    return {'s': 'x' * (17 << 20)}"),
    (
        "protecting",
        "    board.get('/effects/pending/a')\n    return {}",
    ),
    (
        "undeclared",
        "    board.put('/notes/n', {'$type': 'lr/note/v1'})\n    return {}",
    ),
    (
        "heavy",
        "    s = 'x' * (200 << 20)\n    return {'n': len(s)}",
    ),
    (
        "looping",
        "    n = 0\n    for i in range(2000000000):\n        n = i % 7\n    return {'n': n}",
    ),
    (
        "writing",
        "    for i in range(1001):\n        board.put('/plugins/writing/data/%d' % i, {'$type': 'lr/note/v1'})\n    return {}",
    ),
    (
        "deep",
        "    x = []\n    for i in range(1000):\n        x = [x]\n    return {'x': x}",
    ),
];

/// A plugin record offering `go`, which takes and returns an object.
const RECORD: &str = r#"{"$type": "board/plugin/v1", "summary": "Go once.", "capabilities": [{"name": "go", "description": "Go once.", "input": {"type": "object"}, "output": {"type": "object"}, "read_only": false}]}"#;

/// `plugin check` and `plugin run` of each failing plugin, beside the same
/// line naming `fine`, on one board of their own. No failing run writes,
/// and no hint leads to a command that does.
pub(super) fn starlark_plugins(starts: &mut Starts) {
    let board = board();
    identified(&board);
    for (name, body) in PLUGINS {
        board
            .write(&format!("plugins/{name}/plugin.json"), Item::File(RECORD))
            .write(
                &format!("plugins/{name}/main.star"),
                Item::File(&format!("def go(input):\n{body}\n")),
            );
    }
    let place = starts.keep(board).stdin("{}");
    let check = |name: &str| format!("plugin check --name {name}");
    let run = |name: &str| format!("plugin run --name {name} --capability go");
    let lines = [
        (Code::PluginCodeMissing, check("absent"), check("fine")),
        (Code::PluginCodeInvalid, check("broken"), check("fine")),
        (Code::PluginRunFailed, run("failing"), run("fine")),
        (Code::PluginRunOutput, run("output"), run("fine")),
        (Code::PluginProtected, run("protecting"), run("fine")),
        (Code::PluginUndeclaredWrite, run("undeclared"), run("fine")),
        (Code::PluginRunMemory, run("heavy"), run("fine")),
        (Code::PluginRunDeadline, run("looping"), run("fine")),
        (Code::PluginRunWrites, run("writing"), run("fine")),
        (Code::PluginRunDepth, run("deep"), run("fine")),
    ];
    for (code, refused, admitted) in lines {
        starts.add(&place, code, &refused);
        starts.pair(&place, code, &refused, &admitted);
    }
}

/// The board's copy customising the built-in tasks plugin, and the board's
/// own plugin `mine`, which offers `available`.
const COPY: &str =
    r#"{"$type": "board/plugin/v1", "summary": "Tasks, customised.", "customises": "tasks"}"#;
const MINE: &str = r#"{"$type": "board/plugin/v1", "summary": "Available once.", "capabilities": [{"name": "available", "description": "Available once.", "input": {"type": "object"}, "output": {"type": "object"}, "read_only": true}]}"#;

/// `plugin run` of the board's copy customising tasks, beside a run of the
/// board's own plugin.
pub(super) fn starlark_copies(starts: &mut Starts) {
    let board = board();
    identified(&board);
    board
        .write("plugins/tasks/plugin.json", Item::File(COPY))
        .write(
            "plugins/tasks/main.star",
            Item::File("def available(input):\n    return {}\n"),
        )
        .write("plugins/mine/plugin.json", Item::File(MINE))
        .write(
            "plugins/mine/main.star",
            Item::File("def available(input):\n    return {}\n"),
        );
    let place = starts.keep(board).stdin("{}");
    let (refused, admitted) = (
        "plugin run --name tasks --capability available",
        "plugin run --name mine --capability available",
    );
    starts.add(&place, Code::PluginRunCustomised, refused);
    starts.pair(&place, Code::PluginRunCustomised, refused, admitted);
}
