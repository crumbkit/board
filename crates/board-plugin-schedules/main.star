# The schedules plugin's capabilities, shipped in the binary
# (plugins/schedules/README.md). It stores schedules and their runs, and says
# which schedules are due or missed when asked. It never starts work:
# whatever fires a schedule reads `due` and records each run with `ran`.
# Board checks each input against the capability's schema before it runs,
# and each output after. Times are Unix seconds; time.utc writes them back.

SCHEDULES = "/schedules/"
SCHEDULE = "schedules/schedule/v1"
RUN = "schedules/run/v1"

# Codes Board gives a record for a reference only; such a record is read.
TREE_CODES = [
    "board::ref::dangling",
    "board::ref::unreadable",
    "board::ref::wrong_type",
    "board::ref::through_mount",
]

CADENCE_FIELDS = ["cron", "tz", "every", "from", "at"]
STATES = ["missed", "due", "ok", "done"]

def fail_with(code, message, fields, hint):
    refuse(code, message, hint, fields = fields)

def kept(record):
    """The record without its None fields."""
    return {key: value for key, value in record.items() if value != None}

# Cadences: exactly one of cron with tz, every with from, or at.

def slots_of(cadence):
    """(slots, None) for a cadence, or (None, bad) with its code, field and why."""
    def bad(field, why, code = "schedules::cadence::invalid"):
        return (None, {"code": code, "field": field, "why": why})

    named = [key for key in CADENCE_FIELDS if cadence.get(key) != None]
    if sorted(named) == ["cron"] or sorted(named) == ["cron", "tz"]:
        if cadence.get("tz") == None:
            return bad("cadence.tz", "a cron schedule names the IANA zone its cron is read in, such as Europe/London, so every machine reads the same slots")
        cron, err = time.cron(cadence["cron"], cadence["tz"])
        if err != None:
            if err["never"]:
                return bad("cadence.cron", err["message"], "schedules::cron::never_matches")
            return bad("cadence." + err["field"], err["message"])
        return ({"cron": cron}, None)
    if sorted(named) == ["every", "from"]:
        every = time.duration(cadence["every"])
        if every == None:
            return bad("cadence.every", "%r is no length of time, such as `30m` or `1h30m`" % cadence["every"])
        start = time.moment(cadence["from"])
        if start == None:
            return bad("cadence.from", "%r is no time, such as `2026-12-01T09:00:00Z`" % cadence["from"])
        return ({"every": every, "from": start}, None)
    if named == ["at"]:
        at = time.moment(cadence["at"])
        if at == None:
            return bad("cadence.at", "%r is no time, such as `2026-12-01T09:00:00Z`" % cadence["at"])
        return ({"at": at}, None)
    return bad("cadence", "a cadence is one of cron (with tz), every with from, or at")

def latest(slots, at):
    """The latest slot at or before `at`, or None before the first."""
    if "cron" in slots:
        return time.latest(slots["cron"], at)
    if "every" in slots:
        if at < slots["from"]:
            return None
        return slots["from"] + (at - slots["from"]) // slots["every"] * slots["every"]
    if at >= slots["at"]:
        return slots["at"]
    return None

# Reading schedules and runs.

def body_of(row, unreadable):
    """(body, None), or (None, code) when Board marks the record degraded for
    anything but a reference, or its body cannot be read."""
    code = row.get("degraded")
    if code != None and code not in TREE_CODES:
        return (None, code)
    if type(row.get("body")) != "dict":
        return (None, unreadable)
    return (row["body"], None)

def readable(body):
    """(schedule, None) with its slots and grace in seconds, or (None, code)."""
    unreadable = (None, "schedules::schedule::unreadable")
    cadence = body.get("cadence")
    if type(body.get("summary")) != "string" or type(body.get("grace")) != "string" or type(cadence) != "dict":
        return unreadable
    for key, value in cadence.items():
        if key not in CADENCE_FIELDS or (value != None and type(value) != "string"):
            return unreadable
    for key in ["harness", "machine"]:
        if body.get(key) != None and type(body[key]) != "string":
            return unreadable
    slots, bad = slots_of(cadence)
    if bad != None:
        return (None, bad["code"])
    grace = time.duration(body["grace"])
    if grace == None:
        return (None, "schedules::grace::invalid")
    return ({
        "summary": body["summary"],
        "grace_text": body["grace"],
        "grace": grace,
        "slots": slots,
        "harness": body.get("harness"),
        "machine": body.get("machine"),
    }, None)

def schedules():
    """Every record directly in /schedules/ that claims to be a schedule."""
    held = []
    for row in board.records(type = SCHEDULE, glob = SCHEDULES + "*"):
        name = row["path"][len(SCHEDULES):]
        if "/" in name:
            continue
        body, code = body_of(row, "schedules::schedule::unreadable")
        read = None
        if code == None:
            read, code = readable(body)
        held.append({"name": name, "path": row["path"], "read": read, "code": code})
    return held

def read_run(path, body):
    """A run's times and outcome, or None when it cannot be read."""
    due, started, finished = body.get("due"), body.get("started"), body.get("finished")
    if type(due) != "string" or type(started) != "string" or body.get("outcome") not in ["ok", "failed", "skipped"]:
        return None
    if finished != None and type(finished) != "string":
        return None
    when = finished if finished != None else started
    due_at, at = time.moment(due), time.moment(when)
    if due_at == None or at == None:
        return None
    return {"path": path, "due": due_at, "at": at, "when": when, "outcome": body["outcome"]}

def runs():
    """Each schedule's runs by name: those read, and those that cannot be,
    with the code that says why."""
    found = {}
    for row in board.records(glob = SCHEDULES + "*/runs/*"):
        name = row["path"][len(SCHEDULES):].split("/")[0]
        held = found.setdefault(name, {"read": [], "unread": []})
        code = "schedules::run::unreadable"
        read = None
        if row["type"] == RUN:
            body, code = body_of(row, "schedules::run::unreadable")
            if code == None:
                read = read_run(row["path"], body)
                code = "schedules::run::unreadable"
        if read != None:
            held["read"].append(read)
        else:
            held["unread"].append({"run": row["path"], "code": code})
    return found

def the_schedule(path):
    """The readable schedule at `path`, or the refusal that says why not."""
    found = [row for row in board.records(type = SCHEDULE, glob = path) if row["path"] == path]
    if not found:
        fail_with(
            "schedules::schedule::not_found",
            "no schedule is at %s" % path,
            {"schedule": path},
            "run `board schedules due --all true` to list every schedule, then name one of their paths with --schedule; `board call schedules.due --all true` lists them too",
        )
    body, code = body_of(found[0], "schedules::schedule::unreadable")
    read = None
    if code == None:
        read, code = readable(body)
    if code != None:
        fail_with(
            "schedules::schedule::unreadable",
            "the schedule at %s cannot be read (%s), so no run was recorded" % (path, code),
            {"schedule": path, "code": code},
            "run `board check` on the schedule's path to see what is wrong, fix it with `board schedules add --replace true`, then record the run again",
        )
    return read

def actor(input):
    """Who acted: the flags, or else the session the environment names."""
    session = input.get("session")
    if session == None:
        session = board.context()["session"]
    agent = input.get("agent")
    if agent != None and agent.strip() == "":
        agent = None
    by = kept({"session": session, "program": input.get("program"), "person": input.get("person"), "agent": agent})
    return by if by else None

# add

def add(input):
    """Writes a schedule from flags; every field is checked before the put."""
    actions = [key for key in ["prompt", "task-title", "call"] if input.get(key) != None]
    stray = (input.get("task-text") != None and input.get("task-title") == None) or (input.get("input") != None and input.get("call") == None)
    if stray or len(actions) != 1:
        fail_with(
            "schedules::action::invalid",
            "a schedule does exactly one thing: --prompt, --task-title (with --task-text), or --call (with its input on stdin)",
            {"field": "action"},
            "give one of --prompt, --task-title or --call, such as --prompt 'Run the weekly sweep.'",
        )
    if actions[0] == "prompt":
        action = {"kind": "prompt", "prompt": input["prompt"]}
    elif actions[0] == "task-title":
        action = kept({"kind": "task", "title": input["task-title"], "text": input.get("task-text")})
    else:
        action = kept({"kind": "call", "call": input["call"], "input": input.get("input")})
    cadence = kept({key: input.get(key) for key in CADENCE_FIELDS})
    if "every" in cadence and "from" not in cadence:
        cadence["from"] = board.clock()["now"]
    _, bad = slots_of(cadence)
    if bad != None:
        examples = {
            "cadence.cron": "--cron '0 9 * * 1-5'",
            "cadence.tz": "--tz with the IANA zone the cron is read in, such as --tz Europe/London",
            "cadence.every": "--every 1h",
            "cadence.from": "--at 2026-12-01T09:00:00Z",
            "cadence.at": "--at 2026-12-01T09:00:00Z",
        }
        example = examples.get(bad["field"], "one of --cron '0 9 * * 1-5', --every 1h or --at 2026-12-01T09:00:00Z")
        fail_with(bad["code"], bad["why"], {"field": bad["field"]}, "give " + example)
    if time.duration(input["grace"]) == None:
        fail_with(
            "schedules::grace::invalid",
            "%r is no length of time" % input["grace"],
            {"field": "grace"},
            "give --grace as whole units, such as 30m or 1h30m",
        )
    path = SCHEDULES + input["name"]
    held = board.get(path)
    if held != None and not input.get("replace", False):
        fail_with(
            "schedules::schedule::exists",
            "a schedule is already at %s, so nothing was written" % path,
            {"path": path},
            "add --replace true to replace it, or choose another --name",
        )
    record = kept({
        "$type": SCHEDULE,
        "summary": input["summary"],
        "cadence": cadence,
        "grace": input["grace"],
        "action": action,
        "harness": input.get("harness"),
        "machine": input.get("machine"),
        "by": actor(input),
    })
    board.put(path, record, expect = held["blob"] if held != None else "none")
    return {"path": path, "replaced": held != None}

# ran

def stamp(at):
    """`at` as a run's file name, such as 20261201T090000Z."""
    return time.utc(at).replace("-", "").replace(":", "")

def ran(input):
    """Records one run of a schedule, named by when it started."""
    path = input["schedule"]
    read = the_schedule(path)
    name = path[len(SCHEDULES):] if path.startswith(SCHEDULES) else path
    now = board.clock()["now"]
    finished = input.get("finished", now)
    started = input.get("started", finished)
    due = input.get("due")
    if due == None:
        slot = latest(read["slots"], time.moment(now))
        if slot == None:
            fail_with(
                "schedules::run::no_slot",
                "%s has no slot at or before now, so the slot this run is for is not known; nothing was written" % path,
                {"schedule": path},
                "name the slot with --due, such as --due 2026-12-01T09:00:00Z",
            )
        due = time.utc(slot)
    started_at = time.moment(started)
    run_path = "%s%s/runs/%s" % (SCHEDULES, name, stamp(started_at) if started_at != None else started.replace("-", "").replace(":", ""))
    if board.get(run_path) != None:
        later = time.utc(started_at + 1) if started_at != None else "a later second"
        fail_with(
            "schedules::run::exists",
            "a run that started in the same second is already at %s, which names a run by when it started, so nothing was written" % run_path,
            {"run": run_path},
            "record this run with a later start, such as --started %s, or run the command again a second from now" % later,
        )
    machine = input.get("machine")
    if machine == None:
        machine = board.context()["machine"]
    board.put(run_path, kept({
        "$type": RUN,
        "schedule": path,
        "due": due,
        "started": started,
        "finished": finished,
        "outcome": input["outcome"],
        "note": input.get("note"),
        "harness": input.get("harness"),
        "machine": machine,
        "by": actor(input),
    }), expect = "none")
    return {"path": run_path, "due": due}

# due

def judge(read, done, now):
    """A schedule's state at `now`, its latest slot then, and its latest run.
    Only a run at or before `now` counts; the latest slot counts as run when
    a run's slot is that slot or a later one, however the run ended."""
    seen = [run for run in done if run["at"] <= now]
    last = None
    for run in seen:
        if last == None or (run["at"], run["path"]) > (last["at"], last["path"]):
            last = run
    slot = latest(read["slots"], now)
    if slot == None:
        state = "ok"
    elif [run for run in seen if run["due"] >= slot]:
        state = "done" if "at" in read["slots"] else "ok"
    elif now > slot + read["grace"]:
        state = "missed"
    else:
        state = "due"
    return {"state": state, "slot": slot, "last": last}

def order(row):
    """Problems first (a degraded schedule, then a missed one), then
    warnings (due, or a run that cannot be read), then the rest; within
    each, by state, then by name."""
    if row["code"] != None or row["state"] == "missed":
        rank = 0
    elif row["warnings"] or row["state"] == "due":
        rank = 1
    else:
        rank = 2
    state = -1 if row["state"] == None else STATES.index(row["state"])
    return (rank, state, row["name"])

def meant(wanted, meant_for):
    return wanted == None or meant_for == None or wanted == meant_for

def due(input):
    """Each schedule's state at --at, with its latest slot and latest run."""
    now = time.moment(input["at"]) if input.get("at") != None else time.moment(board.clock()["now"])
    if now == None:
        fail_with(
            "schedules::call::bad_input",
            "%r is no time" % input["at"],
            {"at": input["at"]},
            "give --at as a UTC time, such as 2026-12-01T09:00:00Z",
        )
    found = runs()
    rows = []
    judged = []
    for held in schedules():
        mine = found.get(held["name"], {"read": [], "unread": []})
        warnings = mine["unread"]
        read = held["read"]
        if read == None:
            rows.append({
                "name": held["name"],
                "schedule": held["path"],
                "summary": None,
                "state": None,
                "slot": None,
                "harness": None,
                "machine": None,
                "code": held["code"],
                "warnings": warnings,
            })
            continue
        if not meant(input.get("harness"), read["harness"]) or not meant(input.get("machine"), read["machine"]):
            continue
        found_state = judge(read, mine["read"], now)
        slot = time.utc(found_state["slot"]) if found_state["slot"] != None else None
        judged.append({
            "name": held["name"],
            "path": held["path"],
            "state": found_state["state"],
            "slot": slot,
            "summary": read["summary"],
            "grace": read["grace_text"],
        })
        row = {
            "name": held["name"],
            "schedule": held["path"],
            "summary": read["summary"],
            "state": found_state["state"],
            "slot": slot,
            "harness": read["harness"],
            "machine": read["machine"],
            "code": None,
            "warnings": warnings,
        }
        last = found_state["last"]
        if last != None:
            row["last_run"] = {"run": last["path"], "outcome": last["outcome"], "at": last["when"]}
        rows.append(row)
    rows = sorted(rows, key = order)
    listed = [
        row
        for row in rows
        if input.get("all", False) or row["code"] != None or row["warnings"] or row["state"] in ["missed", "due"]
    ]
    return {
        "at": time.utc(now),
        "rows": listed,
        "hidden": len(rows) - len(listed),
        "applied": apply(judged) if input.get("apply", False) else None,
    }

# due --apply: one open task for each missed schedule, found by its exact
# title, filed with tasks.add and closed with tasks.done once a later run is
# recorded. A refused task write is reported in failures; the next apply
# tries again.

def title(name):
    return "The %s schedule missed a run" % name

def task_body(schedule):
    slot = schedule["slot"] if schedule["slot"] != None else "its slot"
    return "%s (%s) had no run recorded for its slot at %s within its grace of %s.\n\nRun the work it names, then record the run with `board schedules ran --schedule %s --outcome ok`. This task closes itself the next time `board schedules due --apply true` finds the run." % (
        schedule["path"],
        schedule["summary"],
        slot,
        schedule["grace"],
        schedule["path"],
    )

def open_tasks():
    """The path of each open task by title, in the board's own tasks or a
    mounted notes repository's, the first by path when two share a title."""
    found = {}
    for kind in ["tasks/task/v2", "tasks/task/v3"]:
        for row in board.records(type = kind):
            path = row["path"]
            parts = path.split("/")
            if not (path.startswith("/tasks/") or (len(parts) > 4 and parts[1] == "repos" and parts[3] == "tasks")):
                continue
            body = row.get("body")
            if type(body) != "dict" or body.get("status") != "open" or type(body.get("title")) != "string":
                continue
            if body["title"] not in found or path < found[body["title"]]:
                found[body["title"]] = path
    return found

def apply(judged):
    applied = {"opened": [], "closed": [], "failures": []}
    if not judged:
        return applied
    tasks = open_tasks()
    for schedule in judged:
        task = tasks.get(title(schedule["name"]))
        if schedule["state"] == "missed" and task == None:
            capability, given = "add", {"title": title(schedule["name"]), "text": task_body(schedule)}
        elif schedule["state"] in ["ok", "done"] and task != None:
            capability, given = "done", {"path": task, "push": False}
        else:
            continue
        output, err = board.call("tasks." + capability, given)
        if err != None:
            applied["failures"].append({"schedule": schedule["path"], "code": err["code"], "message": err["message"]})
            continue
        written = output.get("path") if type(output) == "dict" else None
        kept_task = {"schedule": schedule["path"], "task": written if written != None else (task if task != None else "")}
        applied["opened" if capability == "add" else "closed"].append(kept_task)
    return applied
