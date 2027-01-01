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

def _steps(workflow):
    """Normalized steps of `workflow`: top-level `skill` expands to one agent
    step named `run`, and each step defaults its `actor` to `agent`."""
    body = workflow["body"]
    steps = body.get("steps")
    if steps == None and body.get("skill") != None:
        return [{"name": "run", "actor": "agent", "skill": body["skill"]}]
    out = []
    for step in (steps or []):
        copy = dict(step)
        if "actor" not in copy:
            copy["actor"] = "agent"
        out.append(copy)
    return out

def _step_names(workflow):
    return [step["name"] for step in _steps(workflow)]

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
    for step in _steps(workflow):
        if step["name"] == name:
            return step
    return None

def start(input):
    task = board.get(input["task"])
    if task == None:
        _refuse("start", "no_task", "no task is at %s" % input["task"], "name the task by its board path, such as /tasks/<name>.md", fields = {"task": input["task"]})
    wf_path = input.get("workflow")
    if wf_path == None:
        wf_path = _resolve(input["task"])["workflow"]
    workflow = _workflow(wf_path, "start")
    names = _step_names(workflow)
    if not names or len(names) != len({name: None for name in names}) or [name for name in names if name in FINISHED]:
        _refuse("start", "bad_workflow", "%s must list at least one step, no step name twice and no step named done or dropped; it lists %s" % (wf_path, _named(names) or "none"), "fix the workflow's steps", fields = {"workflow": wf_path})
    title = (task["body"] or {}).get("title") or input["task"].rpartition("/")[2]
    name = input.get("name") or _slug(title)
    path = "/changes/" + name
    if board.get(path) != None:
        _refuse("start", "exists", "a record is already at %s" % path, "pass --name with another name", fields = {"change": path})
    record = {
        "$type": CHANGE,
        "title": title,
        "workflow": wf_path,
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
    line = "board-brief: " + path
    parts = [line]
    left = []
    if step.get("skill") != None:
        skill_path = _here(workflow, step["skill"])
        skill_file = board.get(skill_path)
        if skill_file == None or skill_file.get("text") == None:
            _refuse("brief", "no_skill", "no readable skill is at %s" % skill_path, "put a UTF-8 Markdown skill file at %s" % skill_path, fields = {"change": path, "skill": skill_path})
        skill_text, skill_left = _fill(skill_file["text"].strip(), values)
        parts.append("Skill: %s\n\n%s" % (skill_path, skill_text))
        for key in skill_left:
            if key not in left:
                left.append(key)
    if step.get("brief") != None:
        text, brief_left = _fill(step["brief"], values)
        parts.append(text)
        for key in brief_left:
            if key not in left:
                left.append(key)
    parts.append("Task: %s, %s" % (task, change["title"]))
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
    follow it, such as into a mount whose commit is missing."""
    found, _ = board.locate(path, missing = True)
    return found["display"] if found != None else path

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

def _mounts():
    """The paths of all mounted boards (not links)."""
    return [row["path"] for row in board.records(type = "board/mount/v1") if row["body"] == None]

def _mount_of(path, mounts):
    """The deepest mount path enclosing `path` (or equal to `path`), or None."""
    best = None
    for mount in mounts:
        if path == mount or path.startswith(mount + "/"):
            if best == None or len(mount) > len(best):
                best = mount
    return best

def _add_target(targets, path, mounts):
    norm = _located(path.rstrip("/") or "/")
    if norm not in targets:
        targets.append(norm)
    mount = _mount_of(norm, mounts)
    if mount != None and mount not in targets:
        targets.append(mount)
    return norm

def _resolve_tiers(asked):
    """Normalized target paths grouped in strict priority order:
    1. `asked` itself and its enclosing mount (if any),
    2. its explicit `context` targets and their enclosing mounts,
    3. its `refs` targets and their enclosing mounts as a fallback."""
    mounts = _mounts()
    tier_a = []
    tier_b = []
    tier_c = []
    first = _add_target(tier_a, asked, mounts)
    row = _row(first)
    if row != None:
        if row["board"] not in ("/", None) and row["board"] not in tier_a:
            tier_a.append(row["board"])
        body = row["body"] if type(row["body"]) == "dict" else {}
        ctx = body.get("context")
        ctx_refs = [ctx] if type(ctx) == "string" else ([x for x in ctx if type(x) == "string"] if type(ctx) == "list" else [])
        for ref in ctx_refs:
            if ref.startswith("/"):
                _add_target(tier_b, _here(row, ref), mounts)
        if type(body.get("refs")) == "list":
            for ref in body["refs"]:
                if type(ref) == "string" and ref.startswith("/"):
                    _add_target(tier_c, _here(row, ref), mounts)
        root = "" if row["board"] in ("/", None) else row["board"]
        for out in board.refs(row["path"])["from"]:
            if out["link"]:
                continue
            ptr = out["pointer"]
            if ptr == "/context" or ptr.startswith("/context/"):
                bucket = tier_b
            elif ptr == "/refs" or ptr.startswith("/refs/"):
                bucket = tier_c
            else:
                continue
            if out["target"].startswith("/"):
                _add_target(bucket, root + out["target"], mounts)
            if out["foreign"] != None and out["foreign"]["at"] != None:
                _add_target(bucket, out["foreign"]["at"], mounts)
    return [tier for tier in (tier_a, tier_b, tier_c) if tier]

def _applies_match(wf, targets):
    for ref in wf["body"].get("applies_to", []):
        here = _here(wf, ref).rstrip("/") or "/"
        if here in targets or _located(here) in targets:
            return True
    return False

def _in_mount(board_path, targets):
    if board_path in ("/", None):
        return False
    return any([t == board_path or t.startswith(board_path + "/") for t in targets])

def _repo_match(wf, targets, allow_default):
    if _applies_match(wf, targets):
        return True
    return allow_default and wf["body"].get("default", False) and _in_mount(wf["board"], targets)

def _resolved(wf, layer, overridden):
    return {
        "workflow": wf["path"],
        "source_layer": layer,
        "overridden": overridden,
        "title": wf["body"]["title"],
        "steps": [{
            "name": step["name"],
            "actor": _actor(wf, step),
            "skill": _here(wf, step["skill"]) if step.get("skill") != None else None,
            "has_brief": step.get("brief") != None,
        } for step in _steps(wf)],
    }

def _resolve_for_targets(targets, stored, by_path):
    # 1. personal-overlay (explicit/scoped scope before default-backed override)
    for allow_default in (False, True):
        for wf in stored:
            if wf["board"] != "/" or wf["body"].get("overrides") == None:
                continue
            ref = _located(_here(wf, wf["body"]["overrides"]).rstrip("/") or "/")
            base = by_path.get(ref)
            if wf["body"].get("applies_to"):
                matched = not allow_default and _applies_match(wf, targets)
            else:
                matched = base != None and _repo_match(base, targets, allow_default)
            if matched:
                return _resolved(wf, "personal-overlay", base["path"] if base != None else ref)
    # 2. personal
    for wf in stored:
        if wf["board"] == "/" and wf["body"].get("overrides") == None and _applies_match(wf, targets):
            return _resolved(wf, "personal", None)
    # 3. repo (explicit applies_to before repo default)
    for allow_default in (False, True):
        for wf in stored:
            if wf["board"] not in ("/", None) and _repo_match(wf, targets, allow_default):
                return _resolved(wf, "repo", None)
    return None

def _board_rel(wf):
    """`wf["path"]` relative to the board holding it (always starting with `/`)."""
    board_root = wf.get("board") or "/"
    path = wf["path"]
    if board_root != "/" and path.startswith(board_root + "/"):
        return path[len(board_root):]
    return path

def _resolve(for_path):
    tiers = _resolve_tiers(for_path)
    # Ignore eval fixtures/evidence stored under /evals/, and prefer canonical
    # /workflows/ records ahead of stray workflow records elsewhere in a board.
    stored = sorted(
        [
            each for each in board.records(type = WORKFLOW)
            if not _refused(each) and not _board_rel(each).startswith("/evals/")
        ],
        key = lambda r: (0 if _board_rel(r).startswith("/workflows/") else 1, r["path"]),
    )
    by_path = {each["path"]: each for each in stored}
    for targets in tiers:
        found = _resolve_for_targets(targets, stored, by_path)
        if found != None:
            return found
    # 4. default
    for wf in stored:
        body = wf["body"]
        if wf["board"] == "/" and body.get("default", False) and not body.get("applies_to") and body.get("overrides") == None:
            return _resolved(wf, "default", None)
    _refuse("resolve", "none", "no workflow resolves for %s" % for_path, "add a workflow matching %s or mark a default workflow with default: true" % for_path, fields = {"for": for_path})

def resolve(input):
    return _resolve(input["for"])

# Approvals: records at /changes/<name>/approvals/<stamp>-<hex> that say the
# owner approved a change to land through a step, and the state each read
# derives from them (plugins/workflow/README.md, Approvals).

APPROVAL = "changes/approval/v2"
REOPEN = "changes/reopen/v1"
STOP = "changes/stop/v1"
DECIDING = ["approve", "withdraw", "release"]
SOURCES = ["plans/answer/v1", "plans/answer/v2", "plans/answer/v3", "plans/decision/v1"]
HOUR = 3600

# What each cause of a stalled change means, for the backlog.
CAUSES = {
    "no_activity": "nothing has happened on it within its workflow's window",
    "simultaneous": "two of its approval records share one time; record a later one to settle it",
    "plan_changed": "its plan changed after it was approved",
    "release_unlisted": "its approval was released, withdrawn or reversed by someone its workflow does not list as a releaser",
}

def _author(input, capability):
    """Who records an approval record: the session, person and agent given,
    with the calling session when Board knows it and none is given."""
    by = {key: input[key] for key in ["session", "person", "agent"] if input.get(key) != None and input[key].strip() != ""}
    if "session" not in by:
        by.update(_by() or {})
    if not by:
        _refuse(capability, "no_author", "the record names no one who acted, and Board knows no session here", "give --session with your local_ id, or --person for a person")
    return by

def _moment(row):
    """The Unix second of the approval record `row`'s `at`, 0 when it has none."""
    at = (row["body"] or {}).get("at") if type(row["body"]) == "dict" else None
    return (time.moment(at) if type(at) == "string" else None) or 0

def _sorted(rows):
    """The approval records `rows` by `at`, then path."""
    return sorted(rows, key = lambda row: (_moment(row), row["path"]))

def _of_change(path):
    """Every approval record of the change at `path`, v1 or v2, by `at`, then path."""
    return _sorted([row for kind in ["changes/approval/v1", APPROVAL] for row in board.records(type = kind, under = path + "/approvals")])

def _current(rows):
    """What the readable approval records `rows` of one change, sorted, say
    now: the record that decides, the approval in force, whether the one
    that decides shares its time with another record that counts, and the
    record that ended the approval, if one did. Walking from the newest, a
    record is void when a later record that counts reverses it. A withdraw
    or a release that decides ends the approval before it. When no record
    decides, or a withdraw or a release decides, a record that reverses an
    approval newer than the one that decides ends that approval; when an
    approve decides, it is the approval in force."""
    voided = {}
    void = {}
    for row in reversed(rows):
        if row["path"] in voided:
            void[row["path"]] = voided[row["path"]]
            continue
        reverses = row["body"].get("reverses")
        if reverses != None:
            voided.setdefault(_here(row, reverses), row)
    counting = [row for row in rows if row["path"] not in void]
    decider = None
    for row in reversed(counting):
        if row["body"]["kind"] in DECIDING:
            decider = row
            break
    if decider == None or decider["body"]["kind"] != "approve":
        for row in reversed(rows):
            if decider != None and rows.index(row) < rows.index(decider):
                break
            if row["path"] in void and row["body"]["kind"] == "approve":
                return decider, row, False, void[row["path"]]
    if decider == None:
        return None, None, False, None
    at = _moment(decider)
    simultaneous = len([row for row in counting if _moment(row) == at]) > 1
    approval = None
    if decider["body"]["kind"] == "approve":
        approval = decider
    else:
        for row in reversed(rows[:rows.index(decider)]):
            if row["path"] in void and void[row["path"]] != decider:
                continue
            if row["body"]["kind"] == "approve":
                approval = row
                break
            if row["body"]["kind"] in DECIDING and _moment(row) != at:
                break
    return decider, approval, simultaneous, None if decider == approval else decider

def _new_approval(change, at, record):
    """A path under the change's approvals/ that holds nothing: the second
    of `at` and four hexadecimal digits taken from `record`."""
    stamp = at[:19].replace("-", "").replace(":", "") + "Z-"
    folder = change + "/approvals/"
    seed = hash(json.encode(record) + at)
    path = folder + stamp
    for step in range(0x10000):
        number = (seed + step) % 0x10000
        path = folder + stamp + "".join(["0123456789abcdef"[(number >> shift) & 15] for shift in (12, 8, 4, 0)])
        if board.get(path) == None:
            return path
    return path

def _record(input, capability, kind, fields):
    """Writes an approval record of `kind` with `fields` for the change
    `input` names, once `input`'s `after` names the change's newest record.
    Its `at` is now, or a second after the newest record when that is not
    earlier, so records written in turn never share a time."""
    found = _read_change(input["change"], capability)
    path = found["path"]
    rows = _of_change(path)
    newest = rows[-1]["path"] if rows else "none"
    if input["after"] != newest:
        refuse(
            "workflow::approval::moved",
            "the newest approval record of %s is %s, not %s" % (path, newest, input["after"]),
            "read it with `board get %s`, then run the command again with --after %s if it still holds" % (board.quote(newest) or "<record>", board.quote(newest) or "<record>"),
            fields = {"change": path, "newest": newest},
        )
    reverses = input.get("reverses")
    if reverses != None and reverses not in [row["path"] for row in rows]:
        _refuse(capability, "no_record", "%s is no approval record of %s" % (reverses, path), "name one of the records under %s/approvals/" % path, fields = {"change": path, "reverses": reverses})
    now = time.moment(_now())
    if rows and _moment(rows[-1]) >= now:
        now = _moment(rows[-1]) + 1
    at = time.utc(now)
    record = {"$type": APPROVAL, "kind": kind, "at": at, "by": _author(input, capability)}
    if input.get("why"):
        record["why"] = input["why"]
    if reverses != None:
        record["reverses"] = reverses
    record.update(fields)
    target = _new_approval(path, at, record)
    board.put(target, record, expect = "none")
    return {"path": target, "change": path, "kind": kind}

def approve(input):
    found = _read_change(input["change"], "approve")
    workflow = _workflow(_here(found, found["body"]["workflow"]), "approve")
    names = _step_names(workflow)
    through = input["through"]
    if through not in names and through != "done":
        _refuse("approve", "no_step", "%s has no step %s; give %s" % (workflow["path"], through, _named(names + ["done"])), "name one of the workflow's steps, or done, with --through", fields = {"change": found["path"], "through": through})
    plan = board.get(input["plan"])
    if plan == None:
        _refuse("approve", "no_plan", "no record is at %s" % input["plan"], "name the plan the owner approved, such as /changes/<name>/plan.md", fields = {"plan": input["plan"]})
    fields = {"plan": plan["path"], "plan_blob": plan["blob"], "through": through, "words": input["words"]}
    source = input.get("source")
    relayed = input.get("relayed_by")
    if (source == None) == (relayed == None):
        _refuse("approve", "no_source", "give the owner's words' source: --source for an answer or decision, or --relayed_by for a message, and not both", "pass --source <answer or decision>, or --relayed_by <local_ id> of the session that passed the message on")
    if source != None:
        held = board.get(source) or board.get(source + ".md")
        if held == None or held["type"] not in SOURCES:
            _refuse("approve", "bad_source", "%s is no answer or decision" % source, "name the plans/answer or plans/decision record that holds the owner's words", fields = {"source": source})
        fields["source"] = held["path"]
    else:
        fields["relayed_by"] = {"session": relayed}
    return _record(input, "approve", "approve", fields)

def withdraw(input):
    return _record(input, "withdraw", "withdraw", {})

def release(input):
    return _record(input, "release", "release", {})

def reopen_approval(input):
    return _record(input, "reopen_approval", "reopen", {})

def _base(ref):
    """`ref` without a fragment, a final `/` or a `.md` or `.json` ending."""
    at = ref.partition("#")[0].rstrip("/")
    for extension in [".md", ".json"]:
        if at.endswith(extension):
            return at[:-len(extension)]
    return at

def _asked():
    """Each path an open question's `refs` or `blocks` names, as `plans.open`
    lists them; none when the board does not run the plans plugin. A caller
    that has read the open questions passes these paths as `asked`."""
    out, err = board.call("plans.open", {"limit": 10000})
    if err != None:
        return {}
    named = {}
    for question in out["questions"]:
        mount = question.get("mount") or ""
        for ref in (question.get("refs") or []) + ([question["blocks"]] if question.get("blocks") else []):
            named[_base(ref)] = True
            named[mount + _base(ref)] = True
    return named

def _stamped(path):
    """The Unix second the name of the record at `path` starts with, as
    `20261221T2125Z` or `20261221T212500Z`, or None."""
    name = path.rpartition("/")[2]
    if len(name) >= 16 and name[8] == "T" and name[15] == "Z":
        seconds = name[13:15]
    elif len(name) >= 14 and name[8] == "T" and name[13] == "Z":
        seconds = "00"
    else:
        return None
    return time.moment("%s-%s-%sT%s:%s:%sZ" % (name[0:4], name[4:6], name[6:8], name[9:11], name[11:13], seconds))

def _by_change(kind, folder):
    """The Unix seconds of the records of `kind` under each change's
    `folder`, by the change's path."""
    found = {}
    for row in board.records(type = kind):
        change, sep, _ = row["path"].rpartition("/" + folder + "/")
        when = _stamped(row["path"]) if sep else None
        if when != None:
            found.setdefault(change, []).append(when)
    return found

def _activity(found, rows, held):
    """The newest Unix second of activity on the change `found`: when it
    started, its notes, its approval records `rows`, and its reopen and stop
    records, which `held` reads once."""
    change = found["body"]
    times = [time.moment(change["started"]) or 0]
    times.extend([time.moment(note["at"]) or 0 for note in change.get("notes", [])])
    times.extend([_moment(row) for row in rows])
    if "records" not in held:
        held["records"] = [_by_change(REOPEN, "reopens"), _by_change(STOP, "stops")]
    for each in held["records"]:
        times.extend(each.get(found["path"], []))
    return max(times)

def _matches(pattern, actor):
    """Whether `actor` holds every field the Actor `pattern` gives."""
    return all([actor.get(key) == value for key, value in pattern.items()])

def _reached(step, through, names):
    if through == "done" or step not in names or through not in names:
        return False
    return names.index(step) >= names.index(through)

def _judge(found, rows, workflow, now, held):
    """The approved change `found` with its approval records `rows` as
    `approved` lists it, or None when it is not approved or has ended."""
    if found["body"]["step"] in FINISHED:
        return None
    decider, approval, simultaneous, ender = _current(rows)
    if approval == None:
        return None
    policy = (workflow["body"].get("approval") or {}) if workflow != None else {}
    change = found["body"]
    body = approval["body"]
    names = _step_names(workflow) if workflow != None else []
    state, cause = "stalled", None
    if simultaneous:
        cause = "simultaneous"
    elif ender != None:
        releasers = policy.get("releasers")
        if releasers == None or any([_matches(each, ender["body"]["by"]) for each in releasers]):
            return None
        cause = "release_unlisted"
    elif _reached(change["step"], body["through"], names):
        state = "reached"
    else:
        plan = board.get(_here(approval, body["plan"]))
        if plan == None or plan["blob"] != body["plan_blob"]:
            cause = "plan_changed"
    active = _activity(found, rows, held)
    if state == "stalled" and cause == None:
        window = policy.get("window_hours")
        if window == None or now - active <= window * HOUR:
            state = "moving"
        else:
            if "asked" not in held:
                held["asked"] = _asked()
            if found["path"] in held["asked"]:
                state = "moving"
            else:
                cause = "no_activity"
    return {
        "change": found["path"],
        "title": change["title"],
        "step": change["step"],
        "through": body["through"],
        "approval": approval["path"],
        "approved_at": body["at"],
        "active_at": time.utc(active),
        "state": state,
        "cause": cause,
    }

def _backlog(rows):
    """The approved changes `rows` as Markdown, oldest approval first."""
    lines = ["# Approved changes", "", "Each change the owner approved to land, oldest approval first, from `board workflow approved --format markdown`.", ""]
    if not rows:
        lines.append("No change is approved.")
    for row in rows:
        said = {"reached": "Reached.", "moving": "Moving."}.get(row["state"]) or "Stalled: %s." % CAUSES[row["cause"]]
        lines.append("- %s, %s: at %s, approved through %s on %s. %s" % (row["change"], row["title"], row["step"], row["through"], row["approved_at"][:10], said))
    return "\n".join(lines) + "\n"

def approved(input):
    grouped = {}
    refused = []
    for row in [each for kind in ["changes/approval/v1", APPROVAL] for each in board.records(type = kind)]:
        change, sep, _ = row["path"].rpartition("/approvals/")
        if not sep:
            continue
        if _refused(row):
            refused.append(row)
            continue
        grouped.setdefault(change, []).append(row)
    rows = []
    workflows = {}
    held = {}
    if input.get("asked") != None:
        held["asked"] = {_base(each): True for each in input["asked"]}
    now = time.moment(_now())
    changes = {row["path"]: row for row in board.records(paths = sorted(grouped))} if grouped else {}
    for path in sorted(grouped):
        found = changes.get(path)
        if found == None or found["type"] != CHANGE or _refused(found):
            if found != None:
                refused.append(found)
            continue
        at = _here(found, found["body"]["workflow"])
        if at not in workflows:
            workflow = _row(at)
            workflows[at] = workflow if workflow != None and not _refused(workflow) else None
        judged = _judge(found, _sorted(grouped[path]), workflows[at], now, held)
        if judged != None:
            rows.append(judged)
    rows = sorted(rows, key = lambda row: (time.moment(row["approved_at"]) or 0, row["change"]))
    stalled = len([row for row in rows if row["state"] == "stalled"])
    if input.get("stalled", False):
        rows = [row for row in rows if row["state"] == "stalled"]
    return {
        "changes": rows,
        "stalled": stalled,
        "markdown": _backlog(rows) if input.get("format") == "markdown" else None,
        "warnings": _warnings(refused),
    }
