# The calls that change one task. Each reads the task at the commit its mount
# pins, rewrites only the lines it changes, and expects the file it read, so
# Board refuses a write over a change made since. Each but `move` sets
# `reviewed` to the person's today. None syncs a repo; `sync` does.

load("context.star", context = "stored")
load("dates.star", "comes_back", "until")
load("lines.star", "with_body", "with_fields")
load("read.star", "grow", "owner", "placed", "same", "scan", "wrong")
load("repos.star", "TASK", "TASKS", "holder", "logical", "notes", "root_of", "within")

# The most refs a task holds.
MOST_REFS = 100

def held(path):
    """The task at `path`, with the root of its repo. It is refused when it
    is no task, and when it is in a mounted board that is no notes repo,
    whose tasks are written from that board."""
    record = board.get(path)
    root = root_of(path) if record != None else None
    if root == None:
        refuse(
            "tasks::task::not_found",
            "no file is at %s" % path,
            "list the tasks with `board tasks available`",
            fields = {"path": path},
        )
    if root != "/" and root not in notes():
        refuse(
            "tasks::repo::not_found",
            "%s is not in this board's own tree or a notes repo, a mount that holds notes-repo.json, so no call here writes it" % path,
            "give a path under one, as `board tasks available` lists them, or run the call in the board that holds the task",
            fields = {"path": path},
        )
    if not placed(root, record["path"]) or record["text"] == None:
        errors = ["it is not under a tasks/ folder"]
    elif record["type"] not in TASKS:
        errors = [record["degraded"] or "its type is %s" % record["type"]]
    else:
        errors = wrong(record["body"])
    if errors:
        refuse(
            "tasks::task::not_task",
            "%s is not a valid task: %s" % (path, ", ".join(errors)),
            "run `board check %s` to see what it holds" % (board.quote(path) or "<path>"),
            fields = {"path": path},
        )
    return {"root": root, "path": path, "body": record["body"], "text": record["text"], "blob": record["blob"]}

def opened(task):
    """`task`, refused unless it is open."""
    status = task["body"]["status"]
    if status != "open":
        refuse(
            "tasks::task::finished",
            "%s is %s, so it is left as it is" % (task["path"], status),
            "set `status: open` in it to reopen it first",
            fields = {"path": task["path"], "status": status},
        )
    return task

def put(task, values, text = None):
    """Queues the task with `values` set, and with `text` as its body when
    given, and gives its fields as written."""
    changed = with_fields(task["text"], values, task["path"])
    if text != None:
        changed = with_body(changed, text, task["path"])
    board.put(task["path"], text = changed, expect = task["blob"])
    return dict(task["body"], **values)

def stamped(task, values, text = None):
    """Queues the task with `values` and today's `reviewed`, and gives what
    the call answers."""
    values = dict(values, reviewed = board.clock()["today"])
    return written(task["root"], task["path"], put(task, values, text))

def written(root, path, body):
    return {
        "repo": root,
        "path": path,
        "status": body["status"],
        "defer": body.get("defer"),
        "owner": body.get("owner"),
        "reviewed": body.get("reviewed"),
    }

def claim(input):
    asker = owner(input)
    path = input["path"]
    if asker == None:
        refuse(
            "tasks::claim::no_owner",
            "claiming %s names nobody" % path,
            "give --session, --program, --person or --agent",
            fields = {"path": path},
        )
    task = opened(held(path))
    holds = task["body"].get("owner")
    if holds != None and not same(holds, asker):
        shown = ", ".join([holds[part] for part in ["program", "agent", "person", "session"] if holds.get(part) != None])
        refuse(
            "tasks::task::held",
            "%s is held by %s, so it is left as it is" % (path, shown),
            "leave it to its owner, or claim another task",
            fields = {"path": path, "owner": holds},
        )
    return stamped(task, {"owner": holds or asker})

def done(input):
    task = held(input["path"])
    body = task["body"]
    if body["status"] == "done":
        return dict(
            written(task["root"], task["path"], body),
            outcome = "already_done",
            line = "already done: %s is done" % task["path"],
        )
    opened(task)
    if body.get("repeat") != None:
        return stamped(task, {"defer": comes_back(body, board.clock()["today"])})
    return stamped(task, {"status": "done"})

def defer(input):
    return stamped(opened(held(input["path"])), {"defer": until(input["until"], board.clock()["today"])})

def drop(input):
    return stamped(opened(held(input["path"])), {"status": "dropped"})

def reviewed(input):
    return stamped(held(input["path"]), {})

def edit(input):
    if input.get("text") == None and input.get("context") == None:
        refuse(
            "tasks::edit::nothing",
            "editing %s changes nothing" % input["path"],
            "give --text for a new body, --context for each record it belongs to, or both",
            fields = {"path": input["path"]},
        )
    task = held(input["path"])
    values = {}
    if input.get("context") != None:
        values["context"] = context(input["context"], task["path"])
    answer = stamped(task, values, input.get("text"))
    kept = values.get("context") or task["body"].get("context") or []
    return dict(answer, context = [logical(task["root"], each) for each in kept])

def in_repo(found, root, path, call, fields):
    """`path` as a task of the repo at `root` stores it, refused when it is
    in another repo."""
    if holder(found, path) != root:
        refuse(
            "tasks::%s::cross_repo" % call,
            "%s is in another repo than %s, and a task's references stay in its repo" % (path, root),
            "name one in it",
            fields = fields,
        )
    return within(root, path)

def parented(root, parent, call, fields):
    """The trees of the repo at `root`, refused when `parent` is none of its
    tasks."""
    grown = grow(scan(), [root])
    if parent not in grown["tasks"]:
        refuse(
            "tasks::%s::parent_not_found" % call,
            "no task is at %s" % parent,
            "give the path of a task, as `board tasks tree --root true` lists them",
            fields = fields,
        )
    return grown

def move(input):
    path, parent = input["path"], input["parent"]
    task = held(path)
    fields = {"path": path, "parent": parent}
    value = None
    if parent != "none":
        value = in_repo(notes(), task["root"], parent, "move", fields)
        grown = parented(task["root"], parent, "move", fields)
        at = parent
        for _ in grown["tasks"]:
            if at == path:
                refuse(
                    "tasks::move::cycle",
                    "%s is %s or under it, so the move would make a loop" % (parent, path),
                    "give a task outside its tree",
                    fields = fields,
                )
            at = grown["parents"].get(at)
            if at == None:
                break
    put(task, {"parent": value})
    return {"repo": task["root"], "path": path, "parent": parent if value != None else None}

def local_ref(root, path):
    """`path` as a ref of a task in the repo at `root`, refused unless it is
    a record or file of that repo."""
    at = root_of(path)
    if at == None:
        refuse(
            "tasks::ref::missing",
            "no file is at %s; a ref names a record or file in the task's own repository" % path,
            "write it first",
            fields = {"ref": path},
        )
    if at != root:
        refuse(
            "tasks::ref::through_mount",
            "%s is in the board at %s, outside the task's own repository %s, and a record never names a path in another board" % (path, at, root),
            "name a record in another board with --context; a crossing between boards is an exchange message (docs/guide/exchange.md): send the request, then name your copy of it under /exchange/sent/",
            fields = {"ref": path, "mount": at},
        )
    return within(root, path)

def joined(what, refs, added, removed):
    """`refs` with each of `added` at the end, once, and without `removed`."""
    found = list(refs)
    for path in added:
        if path not in found:
            found.append(path)
    found = [path for path in found if path != removed]
    if len(found) > MOST_REFS:
        refuse(
            "tasks::ref::too_many",
            "%s would hold %d refs, and a task holds at most %d; nothing was written" % (what, len(found), MOST_REFS),
            "split the work into child tasks with `board tasks add --parent <task>`, each naming its own refs",
            fields = {"path": what, "refs": len(found)},
        )
    return found

def ref(input):
    path = input["path"]
    task = held(path)
    root = task["root"]
    if task["body"]["$type"] != TASK:
        refuse(
            "tasks::ref::not_v3",
            "%s is a tasks/task/v2 task, which holds no refs; only a tasks/task/v3 task does" % path,
            "a new task from `board tasks add` is v3 and takes refs; `board tasks migrate` lists the v2 tasks it would rewrite",
            fields = {"path": path},
        )
    before = task["body"].get("refs") or []
    added = [local_ref(root, input["add"])] if input.get("add") != None else []
    removed = within(root, input["remove"]) if input.get("remove") != None else None
    refs = joined(path, before, added, removed)
    if refs != before:
        stamped(task, {"refs": refs or None})
    return {
        "repo": root,
        "path": path,
        "refs": [logical(root, each) for each in refs],
        "unchanged": refs == before,
    }
