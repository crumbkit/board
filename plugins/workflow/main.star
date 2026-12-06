# The workflow plugin: workflows at /workflows/<name>, each a list of steps
# with the brief an agent gets, and changes at /changes/<name> that move
# through them (plugins/workflow/README.md).

WORKFLOW = "workflow/workflow/v1"
CHANGE = "changes/change/v3"
FINISHED = ["done", "dropped"]
NAME_LENGTH = 60

def _refuse(capability, reason, message, hint = None, fields = None):
    refuse("workflow::" + capability + "::" + reason, message, hint, fields = fields)

def _now():
    return board.clock()["now"]

def _by():
    """Who acts, as an Actor: the session when Board knows it, else None."""
    session = board.context()["session"]
    if session == None:
        return None
    return {"session": session}

def _slug(text):
    """`text` in lower case with each run of other characters as one `-`,
    cut to NAME_LENGTH characters."""
    out = []
    dash = False
    for c in text.lower().elems():
        if (c >= "a" and c <= "z") or (c >= "0" and c <= "9"):
            out.append(c)
            dash = False
        elif out and not dash:
            out.append("-")
            dash = True
    return "".join(out)[:NAME_LENGTH].strip("-")

def _is_slug(text):
    return text != "" and _slug(text) == text

def _links(given, capability):
    """Each `<key>=<value>` of `given` as a dict, refusing one that is not."""
    links = {}
    for link in given:
        key, sep, value = link.partition("=")
        if sep == "" or not _is_slug(key) or value.strip() == "":
            _refuse(capability, "bad_link", "the link %r is not <key>=<value> with a key such as branch or pr" % link, "give each link as --link <key>=<value>", fields = {"link": link})
        links[key] = value
    return links

def _step_names(workflow):
    return [step["name"] for step in workflow["body"].get("steps", [])]

def _named(names):
    return ", ".join(names)

def _workflow(path, capability):
    """The workflow at `path`, refusing when none reads there."""
    found = board.get(path)
    if found == None or found["type"] != WORKFLOW or found["body"] == None:
        _refuse(capability, "no_workflow", "no %s is at %s" % (WORKFLOW, path), "name a workflow such as /workflows/<name>; `board workflow list --workflows` lists them", fields = {"workflow": path})
    return found

def _read_change(path, capability):
    """The change at `path` as `board.get` gives it, refusing when none
    reads there."""
    found = board.get(path)
    if found == None or found["type"] != CHANGE or found["body"] == None:
        _refuse(capability, "no_change", "no %s is at %s" % (CHANGE, path), "list the open changes with `board workflow list`", fields = {"change": path})
    return found

def _step(workflow, name):
    for step in workflow["body"].get("steps", []):
        if step["name"] == name:
            return step
    return None

def start(input):
    task = board.get(input["task"])
    if task == None:
        _refuse("start", "no_task", "no task is at %s" % input["task"], "name the task by its board path, such as /tasks/<name>.md", fields = {"task": input["task"]})
    workflow = _workflow(input["workflow"], "start")
    names = _step_names(workflow)
    if not names or len(names) != len({name: None for name in names}) or [name for name in names if name in FINISHED]:
        _refuse("start", "bad_workflow", "%s must list at least one step, no step name twice and no step named done or dropped; it lists %s" % (input["workflow"], _named(names) or "none"), "fix the workflow's steps", fields = {"workflow": input["workflow"]})
    title = (task["body"] or {}).get("title") or input["task"].rpartition("/")[2]
    name = input.get("name") or _slug(title)
    path = "/changes/" + name
    if board.get(path) != None:
        _refuse("start", "exists", "a record is already at %s" % path, "pass --name with another name", fields = {"change": path})
    record = {
        "$type": CHANGE,
        "title": title,
        "workflow": input["workflow"],
        "task": input["task"],
        "step": names[0],
        "started": _now(),
    }
    links = _links(input.get("link", []), "start")
    if links:
        record["links"] = links
    board.put(path, record, expect = "none")
    return {"change": path, "step": names[0], "actor": _step(workflow, names[0])["actor"]}

def brief(input):
    path = input["change"]
    found = _read_change(path, "brief")
    change = found["body"]
    name = input.get("step") or change["step"]
    if name in FINISHED:
        _refuse("brief", "finished", "%s is %s, so no step has a brief" % (path, name), "start a new change with `board workflow start`", fields = {"change": path})
    workflow = _workflow(change["workflow"], "brief")
    step = _step(workflow, name)
    if step == None:
        names = _step_names(workflow)
        _refuse("brief", "no_step", "%s has no step %s; its steps are %s" % (change["workflow"], name, _named(names)), "move the change to one with `board workflow next --change %s --to <step>`" % path, fields = {"change": path, "step": name})
    links = change.get("links", {})
    values = {"task": change["task"], "change": path, "step": name}
    values.update(links)
    text = step["brief"]
    for key, value in values.items():
        text = text.replace("{" + key + "}", value)
    line = "board-brief: " + path
    parts = [line, text, "Task: %s, %s" % (change["task"], change["title"])]
    if links:
        parts.append("Links:\n" + "\n".join(["- %s: %s" % (key, links[key]) for key in sorted(links)]))
    notes = [note for note in change.get("notes", []) if note["step"] == name]
    if notes:
        parts.append(("Notes at %s:\n" % name) + "\n".join(["- %s %s" % (note["at"], note["text"]) for note in notes]))
    parts.append("When the step is done, run: board workflow next --change " + path)
    return {
        "brief_line": line,
        "change": path,
        "step": name,
        "actor": step["actor"],
        "brief": "\n\n".join(parts) + "\n",
    }

def _move(found, input):
    """Writes the move `input` asks of the change `found`, expecting the blob
    it was read at, so a move another call wrote first refuses this one."""
    path = found["path"]
    change = dict(found["body"])
    here = change["step"]
    if here in FINISHED:
        _refuse("next", "finished", "%s is %s and moves no further" % (path, here), "start a new change with `board workflow start`", fields = {"change": path})
    workflow = _workflow(change["workflow"], "next")
    names = _step_names(workflow)
    to = input.get("to")
    stay = input.get("stay", False)
    if stay and to != None:
        _refuse("next", "stay_and_to", "--stay keeps the change at %s, so it takes no --to" % here, "leave out --to or --stay", fields = {"change": path})
    if stay:
        to = here
    elif to == None:
        if here not in names:
            _refuse("next", "no_step", "%s has no step %s, so it has no next step; its steps are %s" % (change["workflow"], here, _named(names)), "move the change with `board workflow next --change %s --to <step>`" % path, fields = {"change": path, "step": here})
        at = names.index(here)
        to = names[at + 1] if at + 1 < len(names) else "done"
    elif to not in names and to not in FINISHED:
        _refuse("next", "no_step", "%s has no step %s; give %s or dropped" % (change["workflow"], to, _named(names + ["done"])), "name one of the workflow's steps with --to", fields = {"change": path, "step": to})
    links = _links(input.get("link", []), "next")
    if links:
        merged = dict(change.get("links", {}))
        merged.update(links)
        change["links"] = merged
    if input.get("note"):
        note = {"at": _now(), "step": here, "text": input["note"]}
        by = _by()
        if by != None:
            note["by"] = by
        change["notes"] = change.get("notes", []) + [note]
    change["step"] = to
    board.put(path, change, expect = found["blob"])
    step = _step(workflow, to)
    return {"change": path, "from": here, "step": to, "actor": step["actor"] if step != None else None}

def next(input):
    return _move(_read_change(input["change"], "next"), input)

def _referenced(record, context, under, pointer = ""):
    """Whether a reference `record` holds at a pointer that starts with
    `pointer` names `context`, or with `under` sits under it. A record names
    paths from the root of the board that holds it, and a target outside
    that board through a foreign ref, whose `at` is the target's path here."""
    root = "" if record["board"] in ("/", None) else record["board"]
    for out in board.refs(record["path"])["from"]:
        if not out["pointer"].startswith(pointer):
            continue
        places = [root + out["target"]]
        if out["foreign"] != None and out["foreign"]["at"] != None:
            places.append(out["foreign"]["at"])
        for place in places:
            if place == context or (under and place.startswith(context + "/")):
                return True
    return False

def _row(path):
    """The record at `path` as `board.records` gives it, with the `board`
    that `board.get` leaves out, or None."""
    found = board.get(path)
    if found == None:
        return None
    literal = "".join(["[" + c + "]" if c in "*?[" else c for c in found["path"].elems()])
    for row in board.records(glob = literal):
        return row
    return None

def _holder(change):
    notes = [note for note in change.get("notes", []) if note["step"] == change["step"]]
    if not notes:
        return None
    last = notes[-1]
    return {"at": last["at"], "by": last.get("by"), "text": last["text"]}

def _changes(context):
    rows = []
    workflows = {}
    for found in board.records(type = CHANGE):
        change = found["body"]
        if change == None or change["step"] in FINISHED:
            continue
        task = change["task"]
        if context != None and task != context and not task.startswith(context + "/"):
            row = _row(task)
            if row == None or not _referenced(row, context, True):
                continue
        if change["workflow"] not in workflows:
            workflows[change["workflow"]] = board.get(change["workflow"])
        workflow = workflows[change["workflow"]]
        step = _step(workflow, change["step"]) if workflow != None and workflow["body"] != None else None
        rows.append({
            "path": found["path"],
            "title": change["title"],
            "workflow": change["workflow"],
            "task": task,
            "step": change["step"],
            "actor": step["actor"] if step != None else None,
            "holder": _holder(change),
        })
    return rows

def _rank(found, context):
    """Where a workflow comes in the execute order: the board's own first,
    then a mounted board's, then one stored under the context."""
    if found["board"] == "/":
        return 0
    if found["path"].startswith(context + "/"):
        return 2
    return 1

def _workflows(context):
    found = [each for each in board.records(type = WORKFLOW) if each["body"] != None]
    if context == None:
        return [{
            "path": each["path"],
            "title": each["body"]["title"],
            "steps": _step_names(each),
            "execute": each["body"].get("execute", False),
        } for each in found]
    kept = []
    for each in found:
        stored = each["path"].startswith(context + "/")
        if stored or _referenced(each, context, False, "/applies_to/"):
            kept.append((_rank(each, context), each["path"], each))
    kept = sorted(kept, key = lambda row: (row[0], row[1]))
    marked = None
    for _, path, each in kept:
        if marked == None and each["body"].get("execute", False):
            marked = path
    rows = [{
        "path": path,
        "title": each["body"]["title"],
        "steps": _step_names(each),
        "execute": path == marked,
    } for _, path, each in kept]
    if marked != None:
        rows = [row for row in rows if row["execute"]] + [row for row in rows if not row["execute"]]
    return rows

def list(input):
    context = input.get("context")
    if context != None:
        context = context.rstrip("/") or "/"
    if input.get("workflows", False):
        return {"changes": None, "workflows": _workflows(context)}
    return {"changes": _changes(context), "workflows": None}
