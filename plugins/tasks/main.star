# The tasks plugin: tasks as Markdown records under `tasks/`, in this board
# and the notes repos it mounts, and the owner's focus and the ranked queue
# (plugins/tasks/README.md). Each function is a capability of plugin.json.

load("add.star", _add = "add")
load("dated.star", _dated = "dated")
load("migrate.star", _migrate = "migrate")
load("sweep.star", _available = "available", _next = "next", _tree = "tree")
load("sync.star", _sync = "sync")
load("write.star", _claim = "claim", _defer = "defer", _done = "done", _drop = "drop", _edit = "edit", _move = "move", _ref = "ref", _reviewed = "reviewed")

available = _available
dated = _dated
next = _next
tree = _tree
add = _add
edit = _edit
claim = _claim
done = _done
defer = _defer
drop = _drop
reviewed = _reviewed
move = _move
ref = _ref
sync = _sync
migrate = _migrate
