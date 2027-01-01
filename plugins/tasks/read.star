# The tasks of the repos in scope, read in one pass: each task's fields, what
# it waits on, and the trees that `parent` links make.

load("dates.star", "defers", "start")
load("repos.star", "TASKS", "logical", "pointers")

STATUSES = ["open", "done", "dropped"]
ACTOR = ["agent", "person", "program", "session"]

# The most entries a listing shows, and the most refs of one task.
SHOWN = 100
SHOWN_REFS = 10

# The most tasks that cannot be read a listing names, and the code of one
# that Board reads and this plugin does not.
SHOWN_UNREADABLE = 20
NOT_TASK = "tasks::task::not_task"

def whole(code):
    return code == None or code in TREE_CODES

def strings(value):
    return type(value) == "list" and all([type(each) == "string" for each in value])

def actor(value):
    """Whether `value` names an owner: some of an actor's parts, each a
    text."""
    return type(value) == "dict" and len(value) > 0 and all([key in ACTOR and type(value[key]) == "string" for key in value])

def wrong(body):
    """The fields of `body` that this plugin cannot read as a task's. A
    mounted repo checks a task against its own copy of the schema, which may
    be older than this plugin's."""
    if type(body) != "dict":
        return ["$type"]
    found = []
    if type(body.get("title")) != "string":
        found.append("title")
    if body.get("status") not in STATUSES:
        found.append("status")
    for key in ["due", "reviewed"]:
        if body.get(key) != None and start(body[key]) == None:
            found.append(key)
    if body.get("defer") != None and not defers(body["defer"]):
        found.append("defer")
    for key in ["parent", "brief", "repeat"]:
        if body.get(key) != None and type(body[key]) != "string":
            found.append(key)
    for key in ["after", "tags", "context", "refs"]:
        if body.get(key) != None and not strings(body[key]):
            found.append(key)
    if body.get("owner") != None and not actor(body["owner"]):
        found.append("owner")
    hour = body.get("from_hour")
    if hour != None and (type(hour) not in ("int", "float") or hour < 0 or hour > 23):
        found.append("from_hour")
    return found

def placed(mount, path):
    """Whether `path` is a Markdown file under a `tasks/` folder of the
    board at `mount`, where a task is."""
    return mount != None and path.endswith(".md") and "/tasks/" in path[0 if mount == "/" else len(mount):]

def scan(repo = None, under = None):
    """The records of a task type in this board and its mounts (or scoped to
    `repo`/`under`), by path, as the rows `board.records` gives: in `rows`
    each that Board reads whole, and in `broken` the others; and in `pointers`
    what `pointers` gives (loaded lazily for a scoped scan)."""
    scoped = repo != None or under != None
    found = struct(
        rows = {},
        broken = {},
        pointers = None if scoped else pointers(),
        scoped = scoped,
        repo = repo,
    )
    for row in board.records(type = TASKS, under = under, repo = repo):
        kept = found.rows if whole(row["degraded"]) and type(row["body"]) == "dict" else found.broken
        kept[row["path"]] = row
    return found

def unreadable(codes):
    """What a listing says of the tasks it could not read, given as pairs of
    a path and the code that says why."""
    return {
        "tasks": [{"path": path, "code": code} for path, code in codes[:SHOWN_UNREADABLE]],
        "total": len(codes),
    }

# The folders that plugin code never reads.
HIDDEN = [".board", "effects", "orders"]

def _pointers_of(scanned, looked):
    if scanned.pointers != None:
        return scanned.pointers
    if "value" not in looked.pointers:
        looked.pointers["value"] = pointers(repo = "worktree" if scanned.repo == "worktree" else None)
    return looked.pointers["value"]

def _task_at(path, looked):
    if path not in looked.extra:
        matched = None
        for row in board.records(paths = [path]):
            if row["type"] in TASKS and whole(row["degraded"]) and type(row["body"]) == "dict":
                matched = row
                break
        looked.extra[path] = matched
    return looked.extra[path]

def _prefetch_missing(scanned, roots):
    """For a scoped scan, fetches direct cross-repo `after`/`parent` targets
    in one batched query so `resolved` avoids calling `board.refs` on them."""
    if not scanned.scoped:
        return {}
    rows = scanned.rows
    missing = {}
    for path, row in rows.items():
        if row["board"] not in roots or not placed(row["board"], path):
            continue
        body = row["body"]
        if wrong(body):
            continue
        refs = list(body.get("after") or [])
        if body.get("parent") != None:
            refs.append(body["parent"])
        for stored in refs:
            target = logical(row["board"], stored)
            if target not in rows and not any([part in HIDDEN for part in target.lower().split("/")]):
                missing[target] = True
    if not missing:
        return {}
    extra = {}
    for row in board.records(paths = sorted(missing)):
        if row["type"] in TASKS and whole(row["degraded"]) and type(row["body"]) == "dict":
            extra[row["path"]] = row
    return extra

def resolved(scanned, row, stored, looked):
    """The task that the task of `row` names as `stored`: its row, or None
    when the path holds no task this plugin reads. A path outside the rows
    that leads to one goes through a link or another name of a mount."""
    path = logical(row["board"], stored)
    if path in scanned.rows:
        return scanned.rows[path]
    if path in looked.extra:
        return looked.extra[path]
    if any([part in HIDDEN for part in path.lower().split("/")]) or not leads(scanned, row, path, stored, looked):
        return None
    if path not in looked.found:
        held = board.get(path)
        target = scanned.rows.get(held["path"]) if held != None else None
        if target == None and held != None and scanned.scoped:
            target = _task_at(held["path"], looked)
        looked.found[path] = target
    return looked.found[path]

def leads(scanned, row, path, stored, looked):
    """Whether `board.get` can read `path`, which the task of `row` names as
    `stored`. It ends the call at a link whose target is gone, at a mount
    that Board cannot read and at a relative path or one with an empty, `.`
    or `..` part. A task that is not degraded proves nothing, since a repo's
    own copy of the schema may not check references. The pointer that
    `path` goes through says it, and `board.refs` only when there may be a
    second one behind that, since it takes as long as the rest of a
    listing."""
    if not path.startswith("/") or any([part in ("", ".", "..") for part in path.split("/")[1:]]):
        return False
    ptrs = _pointers_of(scanned, looked)
    at = path
    for _ in range(path.count("/")):
        if at in ptrs:
            break
        at = at.rpartition("/")[0]
    through = ptrs.get(at)
    if through == None or through["degraded"] != None:
        return False
    if at == path:
        return True
    if not looked.boards:
        looked.boards.update({each["board"]: True for each in scanned.rows.values()})
    if at in looked.boards:
        # The tasks of this mount have their rows under this name of it.
        return False
    if row["path"] not in looked.refs:
        looked.refs[row["path"]] = {each["target"]: each["resolves"] for each in board.refs(row["path"])["from"]}
    return looked.refs[row["path"]].get(stored) == True

def grow(scanned, roots):
    """The tasks of `roots` among those `scan` gave, with their links:

    - `tasks`: each one's body by path;
    - `unreadable`: the code of each that Board or this plugin cannot read,
      by path;
    - `blocked`: the `after` targets of each that are not done, by path;
    - `crossing`: each `after` or `parent` that names a task in another
      board, which is not followed;
    - `parents`, `children` by title, `order` with each task before those
      under it, and `cycles`, the tasks where a loop of parents was cut;
    - `waits`: the open tasks nearest under each task;
    - `open` and `total`: how many tasks are under each, open and in every
      status."""
    grown = {"tasks": {}, "boards": {}, "blocked": {}, "crossing": [], "parents": {}}
    rows = scanned.rows
    codes = {
        path: row["degraded"] or NOT_TASK
        for path, row in scanned.broken.items()
        if row["board"] in roots and placed(row["board"], path)
    }
    looked = struct(found = {}, refs = {}, boards = {}, pointers = {}, extra = _prefetch_missing(scanned, roots))
    for path in sorted(rows):
        row = rows[path]
        body = row["body"]
        if row["board"] not in roots or not placed(row["board"], path):
            continue
        if wrong(body):
            codes[path] = NOT_TASK
            continue
        grown["tasks"][path] = body
        grown["boards"][path] = row["board"]
        for stored in body.get("after") or []:
            target = resolved(scanned, row, stored, looked)
            if target != None and target["board"] != row["board"]:
                grown["crossing"].append({"path": path, "after": stored})
                continue
            at = target["path"] if target != None else logical(row["board"], stored)
            waits = grown["blocked"].setdefault(path, [])
            if (target == None or target["body"].get("status") != "done") and at not in waits:
                waits.append(at)
        stored = body.get("parent")
        if stored != None:
            target = resolved(scanned, row, stored, looked)
            if target != None and target["board"] != row["board"]:
                grown["crossing"].append({"path": path, "parent": stored})
            elif target != None:
                grown["parents"][path] = target["path"]
    grown["unreadable"] = codes
    link(grown)
    return grown

def link(grown):
    tasks = grown["tasks"]
    parents = {path: above for path, above in grown["parents"].items() if above in tasks}
    cycles = []
    settled = {}
    for first in tasks:
        passed = {}
        at = first
        for _ in range(len(tasks) + 1):
            if at == None or at in settled or at in passed:
                break
            passed[at] = True
            at = parents.get(at)
        if at != None and at in passed:
            chain = list(passed)
            cut = min(chain[chain.index(at):])
            parents.pop(cut)
            cycles.append(cut)
        settled.update(passed)
    children = {}
    for path in sorted(parents, key = lambda each: (tasks[each]["title"], each)):
        children.setdefault(parents[path], []).append(path)
    order = [path for path in tasks if path not in parents]
    for path in order_under(order, children, len(tasks)):
        order.append(path)
    waits = {}
    counts = {path: [0, 0] for path in tasks}
    for path in reversed(order):
        waits[path] = []
        for child in children.get(path, []):
            finished = tasks[child]["status"] != "open"
            counts[path][0] += counts[child][0] + (0 if finished else 1)
            counts[path][1] += counts[child][1] + 1
            waits[path].extend(waits[child] if finished else [child])
    grown.update(
        parents = parents,
        children = children,
        order = order,
        cycles = sorted(cycles),
        waits = waits,
        counts = counts,
    )

def order_under(roots, children, most):
    """Every task under `roots`, each level before the next."""
    found = []
    level = roots
    for _ in range(most):
        level = [child for path in level for child in children.get(path, [])]
        if not level:
            break
        found.extend(level)
    return found

def waited(grown, path):
    """What a task waits on: its `after` targets that are not done, then the
    open tasks nearest under it."""
    after = grown["blocked"].get(path, [])
    return after + [child for child in grown["waits"][path] if child not in after]

def subtasks(grown, path):
    return {"open": grown["counts"][path][0], "total": grown["counts"][path][1]}

def tree_path(grown, path):
    """The file names without `.md` from the task's root to the task, joined
    by `/`."""
    names = []
    for _ in grown["tasks"]:
        names.append(path.rpartition("/")[2].removesuffix(".md"))
        path = grown["parents"].get(path)
        if path == None:
            break
    return "/".join(reversed(names))

def shown_refs(mount, body):
    """The first refs of a task, as paths in this board, and how many it
    has."""
    refs = body.get("refs") or []
    return [logical(mount, each) for each in refs[:SHOWN_REFS]], len(refs)

def same(one, other):
    """Whether two owners are one: the same session when both name one, and
    otherwise every part equal."""
    if one.get("session") != None and other.get("session") != None:
        return one["session"] == other["session"]
    return all([one.get(part) == other.get(part) for part in ACTOR])

def owner(input):
    """The owner that --session, --program, --person and --agent name, or
    None."""
    return {part: input[part] for part in ACTOR if input.get(part) != None} or None
