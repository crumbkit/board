# The runs plugin (plugins/runs/README.md): the full runs of a clean
# revision of a suite, newest first. Both capabilities only read.

SUITE = "runs/suite/v1"
RUN = "runs/run/v1"

# The codes Board gives a record whose own fields are valid but whose links
# do not resolve. A run with one still counts.
TREE_CODES = [
    "board::ref::dangling",
    "board::ref::unreadable",
    "board::ref::wrong_type",
    "board::ref::through_mount",
]

# The most points `trend` returns, and its default `limit`.
MOST = 1000

def _exactly(path):
    """`path` as a SQLite GLOB that matches only itself."""
    return path.replace("[", "[[]").replace("*", "[*]").replace("?", "[?]")

def _time(text):
    """The second an RFC 3339 `text` names, its fraction of a second to six
    digits, and the time as both capabilities print it: the fraction only
    when it is not zero, and `Z` for a zero offset. None for any other
    value, and for a leap second, which `time.moment` reads as the second
    before it. Another form `time.moment` reads, such as a time without seconds,
    which only a mounted board's own schema admits, prints in UTC."""
    at = time.moment(text) if type(text) == "string" else None
    if at == None:
        return None
    local, zone = (text[:-1], "Z") if text[-1] in "Zz" else (text[:-6], text[-6:])
    whole, _, fraction = local.partition(".")
    if whole.endswith(":60"):
        return None
    if len(whole) != len("2026-10-01T09:00:00"):
        return at, "", time.utc(at)
    fraction = (fraction + "000000")[:6]
    shown = whole[:10] + "T" + whole[11:]
    if fraction != "000000":
        shown += "." + fraction
    return at, fraction, shown + ("Z" if zone in ["+00:00", "-00:00"] else zone)

def _measures(value):
    """Whether `value` maps names to numbers, labels and flags, or is None."""
    if value == None:
        return True
    return type(value) == "dict" and all([type(each) in ["int", "float", "string", "bool"] for each in value.values()])

def _result(value):
    """Whether `value` is a case's result with the fields this plugin reads."""
    return (
        type(value) == "dict" and
        type(value.get("case")) == "string" and
        type(_trial(value)) in ["int", "float"] and
        _measures(value.get("measures"))
    )

def _trial(result):
    """The result's trial; one that gives none counts as trial 0."""
    return result.get("trial") or 0

def _read(row):
    """The run `row` holds, or None when Board marks it degraded for
    anything but a reference, or when a mounted board's own schema admitted
    what this plugin cannot read."""
    body = row["body"]
    if row["degraded"] not in [None] + TREE_CODES or type(body) != "dict":
        return None
    started = _time(body.get("started"))
    finished = _time(body["finished"]) if body.get("finished") != None else None
    if started == None or (finished == None and body.get("finished") != None):
        return None
    results = body.get("results")
    if type(results) != "list" or not all([_result(each) for each in results]) or not _measures(body.get("measures")):
        return None
    return {
        "path": row["path"],
        "started": started,
        "finished": finished,
        "results": results,
        "measures": body.get("measures") or {},
        "counts": body.get("scope") == "full" and body.get("dirty") == False,
    }

def _qualifying(suite):
    """The full runs under `<suite>/runs/` that say they are clean, newest
    first, a tie going to the last path, and how many runs were left out
    and why. `runs::suite::not_found` when no suite is at `suite`.

    Neither read names a type: with one, SQLite walks every run of the
    board, and without one it walks only the paths the glob matches."""
    if [row for row in board.records(glob = _exactly(suite)) if row["type"] == SUITE] == []:
        refuse(
            "runs::suite::not_found",
            "no runs/suite/v1 record is at %s; name a suite by its logical path, without .json, and list the suites with `board query \"SELECT logical FROM records WHERE type = 'runs/suite/v1'\"`" % suite,
            fields = {"suite": suite},
        )
    runs = []
    not_counted = 0
    unreadable = 0
    for row in board.records(glob = _exactly(suite) + "/runs/*"):
        if row["type"] != RUN:
            continue
        run = _read(row)
        if run == None:
            unreadable += 1
        elif run["counts"]:
            runs.append(run)
        else:
            not_counted += 1
    newest = sorted(runs, key = lambda run: (run["started"][0], run["started"][1], run["path"]), reverse = True)
    return newest, {"not_counted": not_counted, "unreadable": unreadable}

def latest(input):
    """The newest qualifying run and what it gave, or None."""
    runs, left_out = _qualifying(input["suite"])
    if not runs:
        return dict(left_out, run = None)
    run = runs[0]

    # An outcome this Board does not know did not pass. A case that failed in
    # several trials is listed once.
    failed = {
        result["case"]: True
        for result in run["results"]
        if result.get("outcome") not in [None, "pass", "skipped"]
    }.keys()
    started, finished = run["started"], run["finished"]
    ended = finished or started
    return dict(left_out, run = {
        "path": run["path"],
        "started": started[2],
        "finished": finished[2] if finished != None else None,
        "outcome": "fail" if failed else "pass",
        "measures": run["measures"],
        "failed": failed,
        "age_s": max(0, time.moment(board.clock()["now"]) - ended[0]),
    })

def _measured(run, measure, case):
    """The run's own value of `measure`, or the first of the lowest trials'
    for `case`; None when it gives none."""
    if case == None:
        return run["measures"].get(measure)
    trials = [result for result in run["results"] if result["case"] == case]
    if not trials:
        return None
    return (min(trials, key = _trial).get("measures") or {}).get(measure)

def trend(input):
    """A point for each qualifying run that gives a number for the measure,
    newest first. A flag or a label is no point."""
    runs, left_out = _qualifying(input["suite"])
    limit = int(input.get("limit", MOST))
    points = []
    for run in runs:
        value = _measured(run, input["measure"], input.get("case"))
        if type(value) in ["int", "float"]:
            points.append({"path": run["path"], "started": run["started"][2], "value": float(value)})
    return dict(
        left_out,
        points = points[:limit],
        total = len(points),
        truncated = len(points) > limit,
        without_measure = len(runs) - len(points),
    )
