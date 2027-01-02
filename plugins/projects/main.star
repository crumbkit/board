# The projects plugin (plugins/projects/README.md). A project is the
# Markdown record /projects/<name>.md whose frontmatter is a
# projects/project/v1 and whose body is its brief. A record belongs to it
# when it sits under /projects/<name>/ or when any of its references names
# the project.

load("read.star", "TYPE", "find", "lineage", "logical", "ordered", "projects")
load("belongs.star", "counts", "gather", "prefetch", "records_by_paths", "scan")
load("write.star", "free", "parent", "project_path", "reason", "repositories", "root_tasks")

def summary(found, held):
    body = held["body"]
    return {
        "path": held["path"],
        "name": held["name"],
        "board": held["board"],
        "title": body["title"],
        "status": body["status"],
        "reason": body.get("reason"),
        "parent": held["parent"],
        "realm": lineage(found["projects"], held["path"])[1],
        "repositories": [logical(held["board"], each) for each in body.get("repositories", [])],
    }

def list(input):
    local = input.get("local", False)
    mount = input.get("board")
    if local and mount != None:
        refuse(
            "projects::list::conflicting_scope",
            "--local cannot be combined with --board %s" % mount,
            "pass either --local or --board <mount>",
            fields = {"board": mount},
        )
    scope = "/" if local else mount
    found = projects(mount = scope)
    if not found["projects"]:
        return {"projects": [], "unreadable": found["unreadable"]}
    scanned = scan(for_list = True, mount = scope)
    order = ordered(found)
    prefetched = prefetch(scanned, [found["projects"][path] for path, _ in order], for_list = True)
    rows = []
    for path, depth in order:
        held = found["projects"][path]
        gathered = gather(scanned, held, prefetched = prefetched, for_list = True)
        row = summary(found, held)
        row["depth"] = depth
        row["counts"] = counts(gathered, len(found["children"].get(path, [])))
        row["last_activity"] = gathered["last_activity"]
        rows.append(row)
    return {"projects": rows, "unreadable": found["unreadable"]}

def show(input):
    found = projects()
    held = find(found, input["path"])
    scanned = scan()
    gathered = gather(scanned, held)
    shown = summary(found, held)
    ancestors, _ = lineage(found["projects"], held["path"])
    shown["ancestors"] = [
        {"path": each, "name": found["projects"][each]["name"], "title": found["projects"][each]["body"]["title"]}
        for each in ancestors
    ]
    shown["tasks"] = [path for path, _ in gathered["listed"]]
    record = board.get(held["path"])
    shown["body"] = (record["prose"] if record != None else None) or ""
    children = []
    child_projects = [found["projects"][path] for path in found["children"].get(held["path"], [])]
    child_prefetched = prefetch(scanned, child_projects, for_list = True) if child_projects else None
    for child in child_projects:
        tallied = counts(gather(scanned, child, prefetched = child_prefetched, for_list = True), 0)
        children.append({
            "path": child["path"],
            "name": child["name"],
            "title": child["body"]["title"],
            "status": child["body"]["status"],
            "tasks_open": tallied["tasks_open"],
            "questions": tallied["questions"],
        })
    return {
        "project": shown,
        "children": children,
        "repositories": repository_rows(held, gathered["outgoing"]),
        "tasks": gathered["tasks"],
        "questions": gathered["questions"],
        "decisions": gathered["decisions"],
        "answers": gathered["answers"],
        "records": gathered["records"],
        "counts": counts(gathered, len(children)),
        "last_activity": gathered["last_activity"],
    }

def repository_rows(held, outgoing):
    """Each repository the project names, with the remote its record holds,
    or a null remote and the reference's code when it cannot be read."""
    rows = []
    for index, stored in enumerate(held["body"].get("repositories", [])):
        path = logical(held["board"], stored)
        out = outgoing.get("/repositories/%d" % index)
        code = out["code"] if out != None else None
        record = board.get(path) if code == None else None
        remote = record["body"].get("remote") if record != None and type(record["body"]) == "dict" else None
        rows.append({"path": path, "remote": remote, "code": code})
    return rows

def new(input):
    name = input["name"]
    title = input["title"]
    free(name)
    found = projects()
    record = {"$type": TYPE, "title": title, "status": "active"}
    if input.get("parent") != None:
        record["parent"] = parent(found, input["parent"], None)
    for key in ["repositories", "tasks"]:
        paths = input.get(key, [])
        if key == "repositories":
            repositories(paths)
        else:
            root_tasks(found, paths, None)
        if paths:
            record[key] = paths
    path = project_path(name)
    brief = input.get("brief") or "# " + title
    board.put(path, record, text = "\n" + brief.rstrip() + "\n", expect = "none")
    return {"path": path}

def edit(input):
    found = projects()
    held = find(found, input["path"])
    path = held["path"]
    if held["board"] != "/":
        refuse(
            "projects::project::not_local",
            "%s is a project of the board mounted at %s; edit it there" % (path, held["board"]),
            fields = {"path": path},
        )
    stored = held["body"]
    status = input.get("status") or stored["status"]
    kept = input.get("reason")
    if kept == None and status in ["paused", "dropped"]:
        kept = stored.get("reason")
    kept = reason(status, kept)
    record = board.get(path)
    edited = dict(record["body"])
    if input.get("title") != None:
        edited["title"] = input["title"]
    edited["status"] = status
    set_key(edited, "reason", kept)
    if input.get("parent") != None:
        edited["parent"] = parent(found, input["parent"], path)
    if input.get("repositories") != None:
        repositories(input["repositories"])
        set_key(edited, "repositories", input["repositories"] or None)
    if input.get("tasks") != None:
        root_tasks(found, input["tasks"], path)
        set_key(edited, "tasks", input["tasks"] or None)
    changed = edited != record["body"]
    if changed:
        board.put(path, edited, text = record["prose"] or "", expect = record["blob"])
    return {"path": path, "changed": changed}

def set_key(record, key, value):
    if value == None:
        record.pop(key, None)
    else:
        record[key] = value

def check(input):
    found = projects()
    held = found["projects"]
    listing = {}
    for path in sorted(held):
        for task in held[path]["body"].get("tasks", []):
            listing.setdefault(logical(held[path]["board"], task), []).append(path)
    parented = []
    listed_tasks = records_by_paths(listing.keys(), ["parent"]) if listing else {}
    for task in sorted(listing):
        record = listed_tasks.get(task)
        if record == None:
            record = board.get(task)
        if record != None and type(record["body"]) == "dict" and "parent" in record["body"]:
            parented.extend([{"project": project, "task": task} for project in listing[task]])
    findings = {
        "folders": folders(held),
        "project_tasks": [
            row["path"]
            for row in board.records(type = "tasks/task/v2", fields = ["kind"])
            if type(row["body"]) == "dict" and row["body"].get("kind") == "project"
        ],
        "parented": parented,
        "shared": [{"task": task, "projects": listing[task]} for task in sorted(listing) if len(listing[task]) > 1],
        "cycles": [path for path in sorted(held) if cycles(held, path)],
    }
    found_any = [key for key in sorted(findings) if findings[key]]
    if not found_any:
        return dict(findings, clean = True)
    refuse(
        "projects::check::found",
        "the projects check found %s" % ", ".join(["%d %s" % (len(findings[key]), key.replace("_", " ")) for key in found_any]),
        "run `board projects edit` for a project's parent or tasks, and `board projects new` for a folder that has no project record",
        fields = findings,
    )

def folders(held):
    """The folders under /projects/ in this board's own tree that hold a
    record and have no project record."""
    names = {}
    for row in board.records(under = "/projects", fields = []):
        rest = row["path"][len("/projects/"):]
        if row["repo"] == "worktree" and "/" in rest:
            names[rest.split("/")[0]] = True
    return ["/projects/" + name for name in sorted(names) if project_path(name) not in held]

def cycles(held, path):
    """Whether the parents of the project at `path` lead back to it."""
    seen = {}
    at = held[path]["parent"]
    for _ in range(len(held) + 1):
        if at == None or at in seen:
            return False
        if at == path:
            return True
        seen[at] = True
        at = held[at]["parent"] if at in held else None
    return False
