# What every capability of the plans plugin reads: questions, the answers
# that name them, and the records a question concerns.

QUESTIONS = ["plans/question/v1", "plans/question/v2", "plans/question/v3"]
DECISIONS = ["plans/decision/v1"]
ANSWERS = ["plans/answer/v1", "plans/answer/v2", "plans/answer/v3"]
ELSEWHERE = "plans/asked-elsewhere/v1"

# The field that says whether the work of each type still goes on.
STATES = {
    "changes/change/v1": "phase",
    "changes/change/v2": "phase",
    "changes/change/v3": "step",
    "tasks/task/v2": "status",
    "tasks/task/v3": "status",
}
ENDED = ["done", "dropped"]

ACTOR = ["session", "person", "program", "agent"]

def base(path):
    """`path` without a fragment, a final `/` or the extension of a file, so
    that a record and the folder beside it are one context; "" for the
    board's root."""
    at = path.partition("#")[0].rstrip("/")
    for extension in [".md", ".json"]:
        if at.endswith(extension):
            return at[:-len(extension)]
    return at

def spelled(path):
    """The spelling of `path` that has a file, else the one a folder or a
    mount point has: /projects/garden is /projects/garden.md when that file
    is there."""
    given = path.rstrip("/")
    at = base(given)
    if at == "":
        return "/"
    for each in [given, at, at + ".md"]:
        if board.get(each) != None:
            return each
    return at

def mount(row):
    """The mount of the board that holds `row`; "" for this board."""
    return "" if row["board"] in ("/", None) else row["board"]

def own(row):
    """The path of `row` in its own board, which a reference from that board
    names it by."""
    return row["path"][len(mount(row)):]

def literal(path):
    """The GLOB pattern that matches `path` alone."""
    return "".join(["[" + c + "]" if c in "*?[" else c for c in path.elems()])

def at(path):
    """The record at `path` as `board.records` gives it, or None. Unlike
    `board.get`, it also gives None for a path Board guards or cannot parse,
    so one record's odd reference cannot refuse a whole call."""
    for row in board.records(glob = literal(path)):
        if row["path"] == path:
            return row
    return None

def fields(row):
    """The fields of `row`; none when its body is no object."""
    return row["body"] if type(row["body"]) == "dict" else {}

def answers():
    """Every answer, by the source that holds it and the question it names."""
    named = {}
    for row in board.records(type = ANSWERS):
        target = fields(row).get("question")
        if type(target) == "string":
            named.setdefault((row["repo"], target), []).append(row)
    return named

def naming(named, question):
    """The answers among `named` that name `question`. A reference is read
    from the root of the board that holds it, so an answer names a question
    by its path in the board both are in. An answer in this board, or in the
    question's own, also names it by its path here."""
    path = question["path"]
    found = []
    looked = []
    for key in [("worktree", path), (question["repo"], path), (question["repo"], own(question))]:
        if key not in looked:
            looked.append(key)
            found.extend(named.get(key, []))
    return found

def questions():
    """Every question, by path."""
    return board.records(type = QUESTIONS)

def unanswered(rows, named):
    """Those of the questions `rows` that are open and that no answer among
    `named` names."""
    return [row for row in rows if fields(row).get("status") == "open" and not naming(named, row)]

def open_unanswered():
    """Every open question that no answer names, projecting only `question`
    from answers and `status` from questions before fetching the remaining
    open questions in full."""
    answered = {}
    for row in board.records(type = ANSWERS, fields = ["question"]):
        target = fields(row).get("question")
        if type(target) == "string":
            answered[(row["repo"], target)] = True
    paths = []
    for row in board.records(type = QUESTIONS, fields = ["status"]):
        if fields(row).get("status") != "open":
            continue
        path = row["path"]
        if ("worktree", path) in answered or (row["repo"], path) in answered or (row["repo"], own(row)) in answered:
            continue
        paths.append(path)
    return board.records(type = QUESTIONS, paths = sorted(paths)) if paths else []

def asked_here(rows, context):
    """Those of the questions `rows` that no other board's lead asks, and
    those left out. A `plans/asked-elsewhere/v1` record of this
    board that `board check` does not fault lists the mounts whose
    questions, and those of every board mounted inside them, are left out,
    except a mount that `context` lies inside."""
    wanted = base(context or "") + "/"
    mounts = []
    for row in board.records(type = ELSEWHERE):
        if mount(row) == "" and row["degraded"] == None:
            listed = [base(each) + "/" for each in row["body"]["mounts"]]
            mounts.extend([each for each in listed if not wanted.startswith(each)])
    hidden = lambda row: any([(mount(row) + "/").startswith(each) for each in mounts])
    return [row for row in rows if not hidden(row)], [row for row in rows if hidden(row)]

def sessions(row):
    """The sessions that ask the question `row`, in `by` and `also_by`."""
    body = fields(row)
    also = body.get("also_by") if type(body.get("also_by")) == "list" else []
    return [each.get("session") for each in [body.get("by")] + also if type(each) == "dict"]

def part(ref):
    """What `ref` names in any spelling: the base of its path, and the part
    of the record, "" for the whole."""
    return base(ref), ref.partition("#")[2]

def named_parts(row):
    """What each of the refs of the question `row` names, as `part` gives it
    with the path here, in their order."""
    refs = fields(row).get("refs")
    if type(refs) != "list":
        return []
    return [(mount(row) + path, of) for path, of in [part(ref) for ref in refs if type(ref) == "string"]]

def about(row):
    """The base of each path here that the refs of the question `row` name,
    in their order."""
    return [path for path, _ in named_parts(row)]

def folder(row):
    """The folder above the `questions/` folder that holds the question
    `row`, or the question's own folder when no `questions/` folder holds
    it; "" for the board's root."""
    above = row["path"].rpartition("/")[0]
    return above.removesuffix("/questions")

def project(row):
    """What the question `row` is listed under: the folder above its
    `questions/`, and for a question at its own board's `/questions/` the
    first record its refs name."""
    above = folder(row)
    named = about(row)
    if above == mount(row) and named:
        above = named[0]
    return above or "/"

def subjects(row):
    """Each thing the question `row` concerns: what its refs name, as `part`
    gives it, and the whole of the folder that holds it when that is not its
    board's root."""
    found = {each: True for each in named_parts(row)}
    above = folder(row)
    if above != mount(row):
        found[(above, "")] = True
    return found

def concerns(row):
    """Each context of the question `row`: the records that its `subjects`
    are, or are parts of."""
    return {path: True for path, _ in subjects(row)}

def of_context(rows, context):
    """Those of the questions `rows` that belong to `context`: each one
    stored under its folder, and each one whose refs name it, in either
    spelling or another way, such as through another mount. Board refuses a
    context that names nothing, unless a question still names it."""
    if context == None or base(context) == "":
        return rows
    wanted = base(context)
    stored = {row["path"]: True for row in rows if row["path"].startswith(wanted + "/")}
    named = {row["path"]: True for row in rows if wanted in about(row)}
    reached = {}
    path = spelled(context)
    if stored or not named or board.get(path) != None:
        for each in board.refs(path)["to"]:
            if any([pointer.startswith("/refs/") for pointer in each["pointers"]]):
                reached[each["path"]] = True
    return [row for row in rows if row["path"] in stored or row["path"] in named or row["path"] in reached]

def blocked(row):
    """The path here of the work that the question `row` blocks, or None
    when `blocks` is absent."""
    blocks = fields(row).get("blocks")
    return mount(row) + blocks if type(blocks) == "string" else None

def works(rows):
    """The work that each of the questions `rows` blocks, by its path here,
    read in one query however many questions block work."""
    paths = {path: True for path in [blocked(row) for row in rows] if path != None}
    return {row["path"]: row for row in board.records(paths = sorted(paths))} if paths else {}

def work(row, held):
    """`done` or `dropped` when the work that the question `row` blocks has
    ended, `active` while it goes on, and None when `blocks` is absent or
    names no change or task that says. `held` is what `works` read."""
    path = blocked(row)
    found = held.get(path) if path != None else None
    if found == None or found["type"] not in STATES:
        return None
    state = fields(found).get(STATES[found["type"]])
    return state if state == None or state in ENDED else "active"

def without_why():
    """The path of each decision whose `why` is empty or only spaces, in
    path order. A decision with no `why` string at all is left to `check`."""
    found = []
    for kind in DECISIONS:
        for row in board.records(type = kind):
            why = fields(row).get("why")
            if type(why) == "string" and why.strip() == "":
                found.append(row["path"])
    return sorted(found)
