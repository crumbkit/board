//! A board's own plugins with starlark code, each failing in one way, and
//! `fine`, which succeeds, one word apart from each; and a board's copy of
//! the schedules plugin, which a copy or a run of refuses.

use super::*;

/// Each plugin's name and the body of its one function `go`.
const PLUGINS: [(&str, &str); 12] = [
    ("fine", "    return {}"),
    ("broken", "    return {"),
    (
        "nested",
        "    return -----------------------------------------------------------------------------------------------------1",
    ),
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
    ("calling", "    board.call('tasks.add', {})\n    return {}"),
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
        (Code::PluginCodeDeep, check("nested"), check("fine")),
        (Code::PluginRunFailed, run("failing"), run("fine")),
        (Code::PluginRunOutput, run("output"), run("fine")),
        (Code::PluginProtected, run("protecting"), run("fine")),
        (Code::PluginUndeclaredWrite, run("undeclared"), run("fine")),
        (Code::PluginWriteCall, run("calling"), run("fine")),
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

/// The board's copy of the built-in schedules plugin, defining each of its
/// capabilities, and the board's own plugin `mine`, which offers `due`.
const COPY: &str = r#"{"$type": "board/plugin/v1", "summary": "Schedules, customised.", "customises": "schedules"}"#;
const COPY_SOURCE: &str = "def add(input):\n    return {}\n\ndef ran(input):\n    return {}\n\ndef due(input):\n    return {}\n";
const MINE: &str = r#"{"$type": "board/plugin/v1", "summary": "Due once.", "capabilities": [{"name": "due", "description": "Due once.", "input": {"type": "object"}, "output": {"type": "object"}, "read_only": true}]}"#;

/// Why `plugin copy` into a board that holds a copy has no twin here.
const CODE_EXISTS: &str = "the board's copy refuses the copy, and no word of the line names it; \
     plugin_starlark.rs copies into a board with no copy, then into the same board again";

/// `plugin copy` of schedules into a board that holds a copy, and `plugin
/// run` of the copy, beside a run of the board's own plugin.
pub(super) fn starlark_copies(starts: &mut Starts) {
    let board = board();
    identified(&board);
    board
        .write("plugins/schedules/plugin.json", Item::File(COPY))
        .write("plugins/schedules/main.star", Item::File(COPY_SOURCE))
        .write("plugins/mine/plugin.json", Item::File(MINE))
        .write(
            "plugins/mine/main.star",
            Item::File("def due(input):\n    return {}\n"),
        );
    let place = starts.keep(board).stdin("{}");
    let copy = "plugin copy --name schedules";
    starts.add(&place, Code::PluginCodeExists, copy);
    starts.untwinned(&place, Code::PluginCodeExists, copy, CODE_EXISTS);
    let (refused, admitted) = (
        "plugin run --name schedules --capability due",
        "plugin run --name mine --capability due",
    );
    starts.add(&place, Code::PluginRunCustomised, refused);
    starts.pair(&place, Code::PluginRunCustomised, refused, admitted);
}
