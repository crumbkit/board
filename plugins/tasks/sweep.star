# What `available`, `tree` and `next` list.

load("context.star", "belonging")
load("dates.star", "deferred", "opened", "plus")
load("mounts.star", "listed", "missing", "readable", "scope")
load("read.star", "NOT_TASK", "SHOWN", "grow", "owner", "same", "scan", "shown_refs", "subtasks", "tree_path", "unreadable", "waited", "whole")
load("repos.star", "holder", "logical", "notes")

# A task due within this many days is due soon, and one not reviewed for
# this many is stale.
DUE_SOON = 7
STALE = 14

# The most tasks without a context that `available` names.
SHOWN_WITHOUT = 20

QUEUE = "/queue"

# The code of a reference into a mount that Board cannot read.
UNREAD = "board::ref::unreadable"

def free(grown, path, clock):
    """Whether someone can start the task now: it waits on nothing and
    neither `defer` nor `from_hour` hides it."""
    body = grown["tasks"][path]
    return not waited(grown, path) and not deferred(body, clock) and opened(body.get("from_hour"), clock)

def _scoped_scan(name):
    """When `--repo` names `/` or a known notes repo, scans only that repo."""
    if name == None:
        return None, None, None
    at = name.rstrip("/") or "/"
    if at == "/":
        return scan(repo = "worktree"), {}, ["/"]
    found = notes()
    if at in found:
        return scan(repo = found[at]["commit"], under = at), found, [at]
    return None, None, None

def available(input):
    scanned, repos, roots = _scoped_scan(input.get("repo"))
    if scanned == None:
        scanned = scan()
        repos = listed(scanned)
        roots = scope(repos, input.get("repo"), input.get("remote"))
    grown = grow(scanned, roots)
    tasks = grown["tasks"]
    clock = board.clock()
    open = [path for path, body in tasks.items() if body["status"] == "open"]
    waiting = {}
    for path in open:
        for target in waited(grown, path):
            waiting[target] = waiting.get(target, 0) + 1
    if input.get("tag") != None:
        open = [path for path in open if input["tag"] in (tasks[path].get("tags") or [])]
    if input.get("context") != None:
        kept = belonging({path: tasks[path] for path in open}, grown["boards"], input["context"])
        open = [path for path in open if path in kept]
    asker = owner(input)
    sections = {"available": [], "due_soon": [], "stale": [], "held": []}
    without = []
    soon = plus(clock["today"], DUE_SOON)
    old = plus(clock["today"], -STALE)
    for path in sorted(open, key = lambda each: (grown["boards"][each], tasks[each]["title"], each)):
        body = tasks[path]
        holds = body.get("owner")
        if asker != None and holds != None and not same(holds, asker):
            continue
        ready = free(grown, path, clock)
        if ready:
            sections["available"].append(path)
        elif asker != None and holds != None:
            sections["held"].append(path)
        if body.get("due") != None and body["due"] <= soon:
            sections["due_soon"].append(path)
        if not ready and not deferred(body, clock) and (body.get("reviewed") or "") < old:
            sections["stale"].append(path)
        if not body.get("context"):
            without.append(path)
    found = {
        name: {"tasks": [swept(grown, waiting, path) for path in paths[:SHOWN]], "total": len(paths)}
        for name, paths in sections.items()
    }
    found["without_context"] = {
        "tasks": [{"path": path, "title": tasks[path]["title"]} for path in without[:SHOWN_WITHOUT]],
        "total": len(without),
    }
    found["unreadable"] = unreadable(sorted(grown["unreadable"].items()))
    found["repos"] = roots
    found["unreadable_repos"] = missing(repos, input.get("repo"), input.get("remote"))
    found["cross_repo"] = grown["crossing"]
    return found

def swept(grown, waiting, path):
    body = grown["tasks"][path]
    mount = grown["boards"][path]
    refs, refs_total = shown_refs(mount, body)
    return {
        "repo": mount,
        "path": path,
        "title": body["title"],
        "due": body.get("due"),
        "defer": body.get("defer"),
        "reviewed": body.get("reviewed"),
        "context": [logical(mount, each) for each in body.get("context") or []],
        "tags": body.get("tags") or [],
        "owner": body.get("owner"),
        "blocked_by": waited(grown, path),
        "waiting": waiting.get(path, 0),
        "parent": grown["parents"].get(path),
        "subtasks": subtasks(grown, path),
        "tree_path": tree_path(grown, path),
        "refs": refs,
        "refs_total": refs_total,
    }

def tree(input):
    path = input.get("path")
    every = input.get("root") == True
    if (path == None) != every:
        refuse(
            "tasks::tree::path_or_root",
            "give either --path <task> for one task's tree or --root true for every top-level tree, not both",
            fields = {"path": path, "root": input.get("root")},
        )
    if every:
        scanned, found, roots = _scoped_scan(input.get("repo"))
        if scanned == None:
            scanned = scan()
            found = listed(scanned)
            roots = scope(found, input.get("repo"), input.get("remote"))
    else:
        scanned = scan()
        found = listed(scanned)
        roots = [holder(found, path)]
    grown = grow(scanned, roots)
    tasks = grown["tasks"]
    if not every and path not in tasks:
        readable(found, path)
        refuse(
            "tasks::task::not_found",
            "no task is at %s" % path,
            "list the trees with `board tasks tree --root true`",
            fields = {"path": path},
        )
    tops = [each for each in tasks if each not in grown["parents"]] if every else []
    tops = sorted(tops, key = lambda each: (tasks[each]["status"] != "open", tasks[each]["title"], each))
    nodes = {}
    wanted = {each: True for each in (tops[:SHOWN] if every else [path])}
    for each in grown["order"]:
        if grown["parents"].get(each) in wanted:
            wanted[each] = True
    for each in reversed(grown["order"]):
        if each in wanted:
            nodes[each] = node(grown, nodes, each)
    return {
        "tree": None if every else nodes[path],
        "roots": [nodes[each] for each in tops[:SHOWN]],
        "total": len(tops),
        "repos": roots,
        "unreadable_repos": missing(found, input.get("repo"), input.get("remote")) if every else [],
        "cycles": grown["cycles"],
        "cross_repo": grown["crossing"],
        "unreadable": unreadable(sorted(grown["unreadable"].items())),
    }

def node(grown, nodes, path):
    body = grown["tasks"][path]
    mount = grown["boards"][path]
    refs, refs_total = shown_refs(mount, body)
    return {
        "path": path,
        "title": body["title"],
        "status": body["status"],
        "kind": body.get("kind") or "task",
        "brief": logical(mount, body["brief"]) if body.get("brief") != None else None,
        "owner": body.get("owner"),
        "blocked_by": waited(grown, path),
        "subtasks": subtasks(grown, path),
        "tree_path": tree_path(grown, path),
        "refs": refs,
        "refs_total": refs_total,
        "children": [nodes[child] for child in grown["children"].get(path, [])],
    }

def next(input):
    # `records` says whether the queue passes its schema, and `get` does not.
    # `get` finds a file that is no record, such as one that does not parse,
    # and ends the call at a link to nothing, which Board's refusal names.
    found = list(board.records(glob = QUEUE))
    queue = found[0] if found else board.get(QUEUE)
    if queue == None:
        refuse(
            "tasks::next::no_queue",
            "this board ranks no tasks: nothing is at %s" % QUEUE,
            "write the ranked tasks as a tasks/queue/v1 record with `board put %s`, or list every task with `board tasks available`" % QUEUE,
        )
    if not found or queue["type"] != "tasks/queue/v1" or not whole(queue["degraded"]):
        refuse(
            "tasks::next::invalid_queue",
            "%s is not a tasks/queue/v1 record that Board can read" % QUEUE,
            "run `board check %s` to see what is wrong" % QUEUE,
            fields = {"type": queue["type"], "code": queue["degraded"]},
        )
    scanned = scan()
    rows = dict(scanned.broken, **scanned.rows)

    # `get` ends the call at a link to nothing, which `refs` names.
    refs = board.refs(QUEUE)["from"] if queue["degraded"] != None else []
    broken = {each["target"]: each["code"] for each in refs if not each["resolves"]}
    entries = []
    for entry in queue["body"]["entries"]:
        path = entry["task"]
        code = NOT_TASK
        if path in broken:
            code = broken[path] if broken[path] == UNREAD else "tasks::task::not_found"
        elif path not in rows:
            held = board.get(path)
            code = "tasks::task::not_found" if held == None else held["degraded"] or NOT_TASK
            path = held["path"] if held != None else path
        entries.append((entry, path, code))
    roots = {rows[path]["board"]: True for _, path, _ in entries if path in rows}
    grown = grow(scanned, roots)
    tasks = grown["tasks"]
    clock = board.clock()
    kept = None
    if input.get("context") != None:
        kept = belonging({path: tasks[path] for _, path, _ in entries if path in tasks}, grown["boards"], input["context"])
    skipped = {"finished": 0, "held": 0, "blocked": 0, "deferred": 0, "unreadable": 0, "other_context": 0}
    codes = []
    found = []
    for rank, (entry, path, code) in enumerate(entries, 1):
        body = tasks.get(path)
        if body == None:
            skipped["unreadable"] += 1
            codes.append((path, grown["unreadable"].get(path, code)))
        elif kept != None and path not in kept:
            skipped["other_context"] += 1
        elif body["status"] != "open":
            skipped["finished"] += 1
        elif body.get("owner") != None:
            skipped["held"] += 1
        elif waited(grown, path):
            skipped["blocked"] += 1
        elif not free(grown, path, clock):
            skipped["deferred"] += 1
        else:
            found.append({
                "rank": rank,
                "path": path,
                "title": body["title"],
                "goal": entry["goal"],
                "why": entry["why"],
                "due": body.get("due"),
            })
    return {
        "tasks": found[:input.get("limit") or 5],
        "total": len(found),
        "skipped": skipped,
        "unreadable": unreadable(codes),
        "unreadable_repos": missing(notes(), None, None),
    }
