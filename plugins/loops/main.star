# The loops plugin (plugins/loops/README.md): loops, things done again on a
# cadence, and the runs that name the loop revision they followed. Every
# capability only reads.

LOOP = "loops/loop/v1"
RUN = "loops/run/v1"

# The codes Board gives a record whose own fields are valid but whose links
# do not resolve. A loop or run with one is still read.
TREE_CODES = [
    "board::ref::dangling",
    "board::ref::unreadable",
    "board::ref::wrong_type",
    "board::ref::through_mount",
]

DAY = 86400

# How long after a run's start the next run is due, by cadence.
DUE_AFTER = {"daily": DAY, "weekly": 7 * DAY, "monthly": 30 * DAY}

# How many days after `reviewed` a loop is stale, by cadence.
STALE_AFTER = {"daily": 14, "weekly": 45, "monthly": 45}

FIELDS = ["cadence", "owner", "runs_by", "status", "reviewed"]

def _logical(row, path):
    """`path`, written in the board that holds `row`, as this board reads it."""
    held = row["board"]
    if held == None or held == "/":
        return path
    return held + path

def _readable(row):
    """Whether Board can read the record `row` as its type, which a record
    degraded only for a reference still is."""
    return (row["degraded"] == None or row["degraded"] in TREE_CODES) and type(row["body"]) == "dict"

def _loop_fields(body):
    """The loop's frontmatter fields, or None when one is not text, as a
    mounted board's own schema may admit."""
    for field in FIELDS:
        if type(body.get(field)) != "string":
            return None
    return {field: body[field] for field in FIELDS}

def _loops():
    """Each readable loop by path, and each loop record that is not, with
    its code."""
    held = {}
    unreadable = []
    for row in board.records(type = LOOP):
        fields = _loop_fields(row["body"]) if _readable(row) else None
        if fields == None:
            unreadable.append({"path": row["path"], "code": row["degraded"] or "loops::loop::unreadable"})
            continue
        held[row["path"]] = dict(fields, path = row["path"], row = row)
    return held, unreadable

def _runs():
    """Each readable run, with the path of the loop it names as this board
    reads it."""
    found = []
    for row in board.records(type = RUN):
        body = row["body"]
        if not _readable(row) or type(body.get("loop")) != "string" or type(body.get("started")) != "string":
            continue
        found.append({"path": row["path"], "loop": _logical(row, body["loop"]), "body": body})
    return found

def _latest(runs, loop):
    """The latest run of the loop at `loop` by its start, or None."""
    latest = None
    key = None
    for run in runs:
        if run["loop"] != loop:
            continue
        this = (time.moment(run["body"]["started"]) or 0, run["path"])
        if key == None or this > key:
            latest = run
            key = this
    if latest == None:
        return None
    body = latest["body"]
    return {
        "path": latest["path"],
        "started": body["started"],
        "finished": body.get("finished"),
        "outcome": body.get("outcome"),
    }

def _due(loop, latest, now):
    """Whether an active loop has no run that started within its cadence."""
    if loop["status"] != "active":
        return False
    if latest == None:
        return True
    started = time.moment(latest["started"])
    after = DUE_AFTER.get(loop["cadence"])
    if started == None or after == None:
        return True
    return now - started >= after

def _stale(loop, today):
    """Whether the loop was last reviewed longer ago than its cadence
    allows."""
    reviewed = time.moment(loop["reviewed"] + "T00:00:00Z")
    limit = STALE_AFTER.get(loop["cadence"])
    if reviewed == None or limit == None:
        return True
    return (time.moment(today + "T00:00:00Z") - reviewed) // DAY > limit

def list(input):
    """Each loop with its latest run and whether it is due or stale."""
    held, unreadable = _loops()
    runs = _runs()
    clock = board.clock()
    now = clock["now"] if type(clock["now"]) == "int" else time.moment(clock["now"])
    rows = []
    for path in sorted(held):
        loop = held[path]
        latest = _latest(runs, path)
        rows.append({
            "path": path,
            "cadence": loop["cadence"],
            "owner": loop["owner"],
            "status": loop["status"],
            "reviewed": loop["reviewed"],
            "latest": latest,
            "due": _due(loop, latest, now),
            "stale": _stale(loop, clock["today"]),
        })
    return {"loops": rows, "unreadable": unreadable}

def show(input):
    """One loop's text, its blob and its latest run."""
    path = input["loop"]
    record = board.get(path)
    if record == None and not path.endswith(".md"):
        path = path + ".md"
        record = board.get(path)
    if record == None:
        refuse(
            "loops::show::not_found",
            "no loop is at %s" % input["loop"],
            "`board loops list` lists every loop with its path",
            fields = {"path": input["loop"]},
        )
    if record["type"] != LOOP:
        refuse(
            "loops::show::not_a_loop",
            "%s is not a loop: it is %s" % (path, "a %s record" % record["type"] if record["type"] else "not a typed record"),
            "`board loops list` lists every loop with its path",
            fields = {"path": path, "type": record["type"]},
        )
    fields = _loop_fields(record["body"]) if type(record["body"]) == "dict" else None
    if fields == None:
        refuse(
            "loops::show::unreadable",
            "the loop at %s cannot be read: %s" % (path, record["degraded"] or "a field is not text"),
            "`board check %s` says what is wrong with it" % (board.quote(path) or "<path>"),
            fields = {"path": path, "code": record["degraded"]},
        )
    return dict(
        fields,
        path = path,
        blob = record["blob"],
        text = record["text"],
        latest = _latest(_runs(), path),
    )

def _findings(held):
    """Every finding of the loops check, which `check` and `findings` both
    report: a loop's cadence mismatch, then a run's unknown revision. Each
    has `says` and `hint` for `findings` and `message`, the text `check`
    prints."""
    return _cadence_mismatches(held) + _unknown_revisions(held)

def _cadence_mismatches(held):
    """A finding for each loop at /loops/<name>/<cadence>.md whose path
    names another cadence than its frontmatter."""
    found = []
    for path in sorted(held):
        loop = held[path]
        row = loop["row"]
        local = path[len(row["board"]):] if row["board"] not in (None, "/") else path
        parts = local.split("/")
        if len(parts) != 4 or parts[1] != "loops" or not parts[3].endswith(".md"):
            continue
        named = parts[3][:-len(".md")]
        if named != loop["cadence"]:
            found.append({
                "path": path,
                "code": "loops::loop::cadence_mismatch",
                "says": "%s names the cadence %s, but its frontmatter sets the cadence %s" % (path, named, loop["cadence"]),
                "message": "%s names the cadence %s in its path, but its cadence is %s" % (path, named, loop["cadence"]),
                "hint": "move the loop to /loops/<name>/%s.md, or set its cadence to %s" % (loop["cadence"], named),
            })
    return found

def _versions(path, current):
    """Each git blob the file at `path` has had, the current one included,
    and whether `board log` read the path's whole history."""
    versions = {current: True}
    out, err = board.run(programs.log, path = path)
    if out == None:
        refuse(
            "loops::check::history_unread",
            "the history of %s could not be read: %s" % (path, err["message"]),
            "run `board log %s` to see why" % (board.quote(path) or "<path>"),
            fields = {"path": path, "code": err["code"]},
        )
    report = json.decode(out["stdout"], default = None)
    if type(report) != "dict":
        report = {}
    if out["exit"] != 0:
        if report.get("code") == "board::path::not_found":
            return versions, True
        refuse(
            "loops::check::history_unread",
            "the history of %s could not be read: %s" % (path, report.get("message") or out["stderr"]),
            "run `board log %s` to see why" % (board.quote(path) or "<path>"),
            fields = {"path": path, "code": report.get("code")},
        )
    for row in report.get("data") or []:
        if type(row) == "dict" and row.get("blob") != None:
            versions[row["blob"]] = True
    summary = report.get("summary")
    complete = type(summary) != "dict" or summary.get("complete") != False
    return versions, complete

def _unknown_revisions(held):
    """A finding for each run whose loop_blob is no version of the path of
    the loop it names. A run whose loop reaches no loop is board check's.
    A blob not found in a history `board log` cut short is refused, since
    it may be an older version."""
    found = []
    known = {}
    for run in _runs():
        loop = run["loop"]
        blob = run["body"].get("loop_blob")
        if loop not in held or type(blob) != "string":
            continue
        # The loop's current blob is a version of it, with no log to read.
        if blob == held[loop]["row"]["blob"]:
            continue
        if loop not in known:
            known[loop] = _versions(loop, held[loop]["row"]["blob"])
        versions, complete = known[loop]
        if blob in versions:
            continue
        if not complete:
            refuse(
                "loops::check::history_cut_short",
                "board log stopped before the start of the history of %s, so the loops check cannot tell whether the loop blob %s that %s names is a version of it" % (loop, blob, run["path"]),
                "run `board log %s` to see where its walk stopped" % (board.quote(loop) or "<loop>"),
                fields = {"loop": loop, "run": run["path"], "loop_blob": blob},
            )
        found.append({
            "path": run["path"],
            "code": "loops::run::unknown_revision",
            "says": "%s names the loop blob %s, which is not any version of %s" % (run["path"], blob, loop),
            "message": "%s names the loop blob %s, which is no version of %s" % (run["path"], blob, loop),
            "hint": "set the run's loop_blob to the blob that `board loops show %s` gives" % (board.quote(loop) or "<loop>"),
        })
    return found

def findings(input):
    """Each loop whose path names another cadence, and each run that names
    a revision its loop never had, each with a hint. `board check` calls
    it."""
    held, _ = _loops()
    return {"findings": [
        {"path": found["path"], "code": found["code"], "says": found["says"], "hint": found["hint"]}
        for found in _findings(held)
    ]}

def check(input):
    """Each loop whose path names another cadence, and each run that names
    a revision its loop never had."""
    held, _ = _loops()
    findings = [
        {"path": found["path"], "code": found["code"], "message": found["message"]}
        for found in _findings(held)
    ]
    if not findings:
        return {"clean": True, "findings": []}
    counts = {}
    for finding in findings:
        counts[finding["code"]] = counts.get(finding["code"], 0) + 1
    refuse(
        "loops::check::found",
        "the loops check found %s" % ", ".join(["%d %s" % (counts[code], code) for code in sorted(counts)]),
        "move a loop to the path of its cadence, or correct its cadence; a run's loop_blob is the blob `board loops show` gave",
        fields = {"findings": findings},
    )
