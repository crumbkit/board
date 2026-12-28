# The open questions in the order the owner reads them, each with what they
# need to answer it.

load("read.star", "ACTOR", "answers", "asked_here", "fields", "of_context", "project", "questions", "unanswered", "work", "works")

# The fields a question may hold as text or leave out, as `open` lists them.
TEXTS = ["recommendation", "why", "blocks", "blocked_work", "note", "mount", "context_path"]

def texts(value):
    return type(value) == "list" and all([type(each) == "string" for each in value])

def actor(value):
    """Whether `value` names someone in the fields of an Actor alone."""
    if type(value) != "dict" or any([key not in ACTOR for key in value]):
        return False
    return all([each == None or type(each) == "string" for each in value.values()]) and any([each != None for each in value.values()])

def choice(value):
    """The option `value` with the typed fields that say what choosing it
    approves, clears and concerns, leaving out an empty one; None when it
    has another shape, as a mounted board's may."""
    if type(value) != "dict" or any([key not in ["id", "text", "approves", "clears", "refs"] for key in value]):
        return None
    if any([type(value.get(key)) != "string" or value[key] == "" for key in ["id", "text"]]):
        return None
    out = {"id": value["id"], "text": value["text"]}
    if value.get("approves") != None:
        if type(value["approves"]) != "string":
            return None
        out["approves"] = value["approves"]
    clears = value.get("clears", [])
    if type(clears) != "list" or not all([type(each) == "dict" and sorted(each) == ["conformance", "difference"] and texts(each.values()) for each in clears]):
        return None
    if not texts(value.get("refs", [])):
        return None
    for key in ["clears", "refs"]:
        if value.get(key):
            out[key] = value[key]
    return out

def read(row, held, needed):
    """The question `row` as `open` lists it, with the row, when it was
    asked, the second `needed` it is needed by and the state of the work it
    blocks, which `held` holds as `works` read it; None when Board marks it
    degraded for more than a broken reference, or its body has another shape."""
    if row["degraded"] != None and row["degraded"] not in TREE_CODES:
        return None
    body = fields(row)
    asked = body.get("asked")
    when = time.moment(asked) if type(asked) == "string" else None
    also = body.get("also_by", [])
    options = body.get("options", [])
    if when == None or type(body.get("question")) != "string" or not actor(body.get("by")):
        return None
    if type(also) != "list" or not all([actor(each) for each in also]) or not texts(body.get("refs", [])):
        return None
    if type(options) != "list" or any([body.get(key) != None and type(body[key]) != "string" for key in TEXTS]):
        return None
    options = [choice(each) for each in options]
    if None in options:
        return None
    state = work(row, held)
    listed = {
        "path": row["path"],
        "question": body["question"],
        "asked": asked,
        "also_asked": [each["session"] for each in also if each.get("session") != None],
        "options": options,
        "refs": body.get("refs", []),
        "project": project(row),
        "critical": state == "active" or needed != None,
    }
    if needed != None:
        listed.update(needed_by = time.utc(needed), passed = needed <= time.moment(board.clock()["now"]))
    for key in TEXTS:
        listed[key] = body.get(key)
    for key in ACTOR:
        if body["by"].get(key) != None:
            listed[key] = body["by"][key]
    return struct(row = row, listed = listed, when = when, needed = needed, work = state, by = body["by"], also = also)

def first(found):
    """`found` with the questions needed by a time first, nearest first,
    then those that block active work, each oldest first, then by path."""
    return sorted(found, key = lambda each: (each.needed == None, each.needed or 0, not each.listed["critical"], each.when, each.listed["path"]))

def digest(found):
    """`found` grouped by project, the projects in the order of their first
    question."""
    projects = {}
    for each in first(found):
        projects.setdefault(each.listed["project"], []).append(each)
    return [each for group in projects.values() for each in group]

def readable(rows):
    """Each of the questions `rows` that `read` reads, with the time of a
    valid `needed-by/<id>` beside its `questions/<id>`, and how many it cannot."""
    held = works(rows)
    times = {"/questions/".join(row["path"].rsplit("/needed-by/", 1)): time.moment(row["body"]["needed_by"]) for row in board.records(type = "plans/needed-by/v1") if row["degraded"] == None}
    found = [read(row, held, times.get(row["path"])) for row in rows]
    return [each for each in found if each != None], len([each for each in found if each == None])

def waits(context):
    """The questions of `context` that wait for the owner, how many of them
    cannot be read, and those another board's lead asks."""
    mine, elsewhere = asked_here(of_context(unanswered(questions(), answers()), context), context)
    found, unreadable = readable(mine)
    return found, unreadable, elsewhere

def line(total, blocking, unreadable, stalled = 0, approvals_unreadable = False):
    """One sentence that says how many questions wait, and how many approved
    changes are stalled, and what to run."""
    changes = ""
    if stalled:
        changes = ", and %d approved %s" % (stalled, "change is stalled" if stalled == 1 else "changes are stalled")
    unknown = " Board cannot read the approved changes; run `board workflow approved` to see why." if approvals_unreadable else ""
    if total == 0 and unreadable == 0:
        return "No questions are waiting for you%s.%s" % (changes, unknown)
    noun, verb, pronoun = ("question", "is", "it") if (total or unreadable) == 1 else ("questions", "are", "them")
    if total == 0:
        return "%d %s %s waiting for you but cannot be read%s. Run `board check` on %s.%s" % (unreadable, noun, verb, changes, pronoun, unknown)
    blocks = ""
    if blocking:
        blocks = " and blocks work" if total == 1 else ", %d of them blocking work" % blocking
    apart = ", and %d more cannot be read" % unreadable if unreadable else ""
    return "%d %s %s waiting for you%s%s%s. Run /ask to answer %s.%s" % (total, noun, verb, blocks, apart, changes, pronoun, unknown)
