# The workflow plugin: workflows at /workflows/<name>, each a list of steps
# with the brief an agent gets, and changes at /changes/<name> that move
# through them (plugins/workflow/README.md).

WORKFLOW = "workflow/workflow/v1"
CHANGE = "changes/change/v3"
FINISHED = ["done", "dropped"]

# A reference that does not resolve degrades a record without making its
# other fields wrong, so such a record is still listed.
DANGLING = "board::ref::"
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

def _here(record, path):
    """`path`, which `record` names from the root of the board that holds
    it, from this board's root."""
    return path if record["board"] in ("/", None) else record["board"] + path

def _actor(workflow, step):
    """Who acts on `step` of `workflow`, a person by their path here; None
    without a step."""
    if step == None:
        return None
    actor = step["actor"]
    return _here(workflow, actor) if actor.startswith("/") else actor

def _workflow(path, capability):
    """The workflow at `path`, refusing when none reads there."""
    found = _row(path)
    if found == None or found["type"] != WORKFLOW or found["body"] == None:
        _refuse(capability, "no_workflow", "no %s is at %s" % (WORKFLOW, path), "name a workflow such as /workflows/<name>; `board workflow list --workflows` lists them", fields = {"workflow": path})
    return found

def _read_change(path, capability):
    """The change at `path`, refusing when none reads there."""
    found = _row(path)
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
    return {"change": path, "step": names[0], "actor": _actor(workflow, _step(workflow, names[0]))}

def _fill(template, values):
    """`template` with each `{key}` that names a key of `values` replaced by
    that value as one shell word, since agents run the commands a brief
    names, and the keys whose value it left out, in the order they first
    appear. A value that cannot be one word, or that starts with `-`, which
    the program would read as an option where the template puts it as an
    operand, leaves `<key>`, which the brief's Links list names. The fill
    reads the template once, left to right, and never searches text it has
    put in, so a value that holds another `{key}` stays as written."""
    parts = []
    left = []
    rest = template
    for _ in range(len(template)):
        start = rest.find("{")
        if start < 0:
            break
        end = rest.find("}", start + 1)
        if end < 0:
            break
        key = rest[start + 1:end]
        if key in values:
            parts.append(rest[:start])
            value = values[key]
            word = None if value.startswith("-") else board.quote(value)
            parts.append(word or "<" + key + ">")
            if not word and key not in left:
                left.append(key)
            rest = rest[end + 1:]
        else:
            parts.append(rest[:start + 1])
            rest = rest[start + 1:]
    parts.append(rest)
    return "".join(parts), left

def brief(input):
    path = input["change"]
    found = _read_change(path, "brief")
    change = found["body"]
    name = input.get("step") or change["step"]
    if name in FINISHED:
        _refuse("brief", "finished", "%s is %s, so no step has a brief" % (path, name), "start a new change with `board workflow start`", fields = {"change": path})
    workflow = _workflow(_here(found, change["workflow"]), "brief")
    step = _step(workflow, name)
    if step == None:
        names = _step_names(workflow)
        _refuse("brief", "no_step", "%s has no step %s; its steps are %s" % (workflow["path"], name, _named(names)), "move the change to one with `board workflow next --change %s --to <step>`" % (board.quote(path) or "<change>"), fields = {"change": path, "step": name})
    links = change.get("links", {})
    task = _here(found, change["task"])
    values = {"task": task, "change": path, "step": name}
    values.update(links)
    text, left = _fill(step["brief"], values)
    line = "board-brief: " + path
    parts = [line, text, "Task: %s, %s" % (task, change["title"])]
    if links:
        parts.append("Links:\n" + "\n".join(["- %s: %s" % (key, links[key]) for key in sorted(links)]))
    for key in left:
        parts.append("The value of <%s> was left out of the commands above and must not be put in by hand." % key)
    notes = [note for note in change.get("notes", []) if note["step"] == name]
    if notes:
        parts.append(("Notes at %s:\n" % name) + "\n".join(["- %s %s" % (note["at"], note["text"]) for note in notes]))
    parts.append("When the step is done, run: board workflow next --change " + (board.quote(path) or "<change>"))
    return {
        "brief_line": line,
        "change": path,
        "step": name,
        "actor": _actor(workflow, step),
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
    workflow = _workflow(_here(found, change["workflow"]), "next")
    names = _step_names(workflow)
    to = input.get("to")
    stay = input.get("stay", False)
    if stay and to != None:
        _refuse("next", "stay_and_to", "--stay keeps the change at %s, so it takes no --to" % here, "leave out --to or --stay", fields = {"change": path})
    if stay:
        to = here
    elif to == None:
        if here not in names:
            _refuse("next", "no_step", "%s has no step %s, so it has no next step; its steps are %s" % (workflow["path"], here, _named(names)), "move the change with `board workflow next --change %s --to <step>`" % (board.quote(path) or "<change>"), fields = {"change": path, "step": here})
        at = names.index(here)
        to = names[at + 1] if at + 1 < len(names) else "done"
    elif to not in names and to not in FINISHED:
        _refuse("next", "no_step", "%s has no step %s; give %s or dropped" % (workflow["path"], to, _named(names + ["done"])), "name one of the workflow's steps with --to", fields = {"change": path, "step": to})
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
    return {"change": path, "from": here, "step": to, "actor": _actor(workflow, _step(workflow, to))}

def next(input):
    return _move(_read_change(input["change"], "next"), input)

def _located(path):
    """The real path of `path`, which replaces each link by what it leads
    to, also when nothing is there yet; `path` itself when Board cannot
    follow it, such as into a mount whose commit is missing, and in a
    board's copy of this plugin, which declares no programs."""
    program = getattr(programs, "refs", None)
    if program == None:
        return path
    out, err = board.run(program, path = path)
    if err != None:
        _refuse("list", "not_resolved", "Board cannot find where %s leads: %s" % (path, err["message"]), err["hint"], fields = {"path": path})
    for found in json.decode(out["stdout"] or "{}").get("data", []):
        return (found["missing"] or found["location"])["display"]
    return path

def _real(path, resolves, known):
    """The real path of `path`, kept in `known`. `board.refs` gives it for a
    path that `resolves` and ends the call for any other."""
    if path not in known:
        known[path] = board.refs(path)["path"] if resolves else _located(path)
    return known[path]

def _referenced(record, context, known, under, pointer = ""):
    """Whether a reference `record` holds at a pointer that starts with
    `pointer` leads to `context`, a real path, or with `under` to a path
    under it. A record names paths from the root of the board that holds it,
    and a target outside that board through a foreign ref, whose `at` is the
    target's path here."""
    root = "" if record["board"] in ("/", None) else record["board"]
    for out in board.refs(record["path"])["from"]:
        if not out["pointer"].startswith(pointer):
            continue
        places = [_real(root + out["target"], out["resolves"] and record["board"] != None, known)]
        if out["foreign"] != None and out["foreign"]["at"] != None:
            places.append(_real(out["foreign"]["at"], False, known))
        for place in places:
            if place == context or (under and place.startswith(context + "/")):
                return True
    return False

def _holder(change):
    notes = [note for note in change.get("notes", []) if note["step"] == change["step"]]
    if not notes:
        return None
    last = notes[-1]
    return {"at": last["at"], "by": last.get("by"), "text": last["text"]}

def _refused(found):
    """Whether the schema of the record `found` refuses it, so it may lack
    any field."""
    degraded = found["degraded"]
    return found["body"] == None or (degraded != None and not degraded.startswith(DANGLING))

def _warnings(records):
    """A warning for each of `records`, which their schemas refuse."""
    return [{
        "path": each["path"],
        "message": "Board cannot read it as a %s (%s), so it is left out; `board check %s` says why" % (each["type"], each["degraded"], board.quote(each["path"]) or "<path>"),
    } for each in records]

def _changes(context):
    """The open changes of `context`, and a warning for each change, and
    each workflow of an open one, that its schema refuses."""
    rows = []
    workflows = {}
    known = {}
    refused = []
    for found in board.records(type = CHANGE):
        if _refused(found):
            refused.append(found)
            continue
        change = found["body"]
        if change["step"] in FINISHED:
            continue
        task = _here(found, change["task"])
        if context != None:
            row = _row(task)
            at = row["path"] if row != None else _real(task, False, known)
            if at != context and not at.startswith(context + "/"):
                if row == None or not _referenced(row, context, known, True):
                    continue
        path = _here(found, change["workflow"])
        if path not in workflows:
            workflow = _row(path)
            if workflow != None and _refused(workflow):
                refused.append(workflow)
                workflow = None
            workflows[path] = workflow
        workflow = workflows[path]
        step = _step(workflow, change["step"]) if workflow != None else None
        rows.append({
            "path": found["path"],
            "title": change["title"],
            "workflow": path,
            "task": task,
            "step": change["step"],
            "actor": _actor(workflow, step),
            "holder": _holder(change),
        })
    return rows, _warnings(refused)

def _rank(found, context):
    """Where a workflow comes in the execute order: the board's own first,
    then a mounted board's, the context's own when it is one, then one
    stored under the context."""
    if found["board"] == "/":
        return 0
    if found["board"] != context and found["path"].startswith(context + "/"):
        return 2
    return 1

def _workflows(context):
    """The workflows of `context`, and a warning for each one that its
    schema refuses."""
    stored = board.records(type = WORKFLOW)
    warnings = _warnings([each for each in stored if _refused(each)])
    found = [each for each in stored if not _refused(each)]
    if context == None:
        return [{
            "path": each["path"],
            "title": each["body"]["title"],
            "steps": _step_names(each),
            "execute": each["body"].get("execute", False),
        } for each in found], warnings
    kept = []
    known = {}
    for each in found:
        if each["path"].startswith(context + "/") or _referenced(each, context, known, False, "/applies_to/"):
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
    return rows, warnings

def list(input):
    context = input.get("context")
    if context != None:
        context = _located(context.rstrip("/") or "/")
    if input.get("workflows", False):
        workflows, warnings = _workflows(context)
        return {"changes": None, "workflows": workflows, "warnings": warnings}
    changes, warnings = _changes(context)
    return {"changes": changes, "workflows": None, "warnings": warnings}
