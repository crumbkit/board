# The plans plugin (plugins/plans/README.md). A question for the owner lies
# at /questions/<id>, the owner's answer at /answers/<id> with the same id,
# and a decision at /decisions/<id>.md. `refs` names the records each question
# and decision concerns, its context first. A question stored elsewhere,
# such as under /projects/<name>/questions/, stays there, and its answer
# goes in the answers/ folder beside it. A question waits for the owner
# while its status is open and no answer names it, and an answer to a
# withdrawn question counts as any other.

load("answer.star", "answer_path", "asked_at", "record_answer", "still_open", "withdrawn")
load("ask.star", "file")
load("digest.star", "digest", "line", "readable", "waits")
load("read.star", "answers", "asked_here", "fields", "of_context", "questions", "sessions", "unanswered", "without_why")
load("sweep.star", "clear")
load("write.star", "NO_AUTHOR", "author", "markdown", "new", "own_context", "resolved")

def open(input):
    limit = int(input.get("limit", 100))
    found, unreadable, elsewhere = waits(input.get("context"))
    by = input.get("by")
    if by != None:
        found = [each for each in found if by in sessions(each.row)]
        elsewhere = [row for row in elsewhere if by in sessions(row)]
    return {
        "questions": [each.listed for each in digest(found)[:limit]],
        "total": len(found),
        "truncated": len(found) > limit,
        "unreadable": unreadable,
        "elsewhere": len(elsewhere),
    }

# The codes of a call to another plugin that mean the board does not run
# that plugin or capability, so it has nothing to count.
ABSENT = ["board::plugin::not_enabled", "board::plugin::not_installed", "board::plugin::no_capability"]

def named(found):
    """Each path the open questions `found` name in `refs` or `blocks`, also
    with the mount of a question in a mounted board, as
    `workflow.approved --asked` takes them."""
    paths = {}
    for each in found:
        mount = each.listed.get("mount") or ""
        blocks = each.listed.get("blocks")
        for ref in each.listed["refs"] + ([blocks] if blocks else []):
            paths[ref] = True
            paths[mount + ref] = True
    return sorted(paths)

def stalled(found):
    """How many approved changes `workflow.approved` finds stalled, given
    every open question `found`, and whether it could not be read: 0 and
    False when the board does not run it."""
    out, err = board.call("workflow.approved", {"stalled": True, "asked": named(found)})
    if err != None:
        return 0, err["code"] not in ABSENT
    return out["stalled"], False

def waiting(input):
    pending = unanswered(questions(), answers())
    mine, elsewhere = asked_here(of_context(pending, input.get("context")), input.get("context"))
    found, unreadable = readable(mine)
    everyone = found if len(mine) == len(pending) else readable(pending)[0]
    blocking = len([each for each in found if each.listed["critical"]])
    count, unknown = stalled(everyone)
    return {
        "total": len(found),
        "blocking": blocking,
        "unreadable": unreadable,
        "stalled": count,
        "approvals_unreadable": unknown,
        "elsewhere": len(elsewhere),
        "line": line(len(found), blocking, unreadable, count, unknown),
    }

def ask(input):
    asked, when = file(input), input.get("needed_by")
    at = "/needed-by/".join(asked["path"].rsplit("/questions/", 1))
    held = board.get(at) if when != None and at != asked["path"] and asked["outcome"] != "answered" else {}
    then = held and time.moment(str(fields(held).get("needed_by")))
    if held == None or (then and time.moment(when) < then):
        board.put(at, {"$type": "plans/needed-by/v1", "question": asked["path"], "needed_by": when}, expect = held["blob"] if held else "none")
    return asked

def answer(input):
    return record_answer(input)

def withdraw(input):
    path = input["path"]
    answer_path("withdraw", path)
    row, given = asked_at("withdraw", path)
    still_open("withdraw", row, given)
    withdrawn(row, input["reason"])
    return {"question": path, "reason": input["reason"]}

def sweep(input):
    return clear(input)

def decider(input):
    """Who decided: the session, person, program and agent the flags name,
    with the session the environment names when no session is given."""
    by = author(input, ["session", "person", "program", "agent"])
    session = by.get("session") or board.context()["session"]
    if session != None:
        by["session"] = session
    if by.get("session") == None and by.get("person") == None and by.get("agent") == None:
        refuse(
            "plans::decide::no_author",
            "the decision names no author: give the deciding session, person or agent",
            NO_AUTHOR,
        )
    return by

def decide(input):
    by = decider(input)
    refs = resolved(input["refs"])
    own_context(refs)
    now = board.clock()["now"]
    record = {
        "$type": "plans/decision/v1",
        "decision": input["decision"],
        "why": input["why"],
        "by": by,
        "decided": now,
        "refs": refs,
    }
    for key in ["alternatives", "urls", "decides"]:
        if input.get(key):
            record[key] = input[key]
    if input.get("review"):
        record["review"] = "wanted"
    path = new("/decisions/", now, record) + ".md"
    board.put(path, text = markdown(record), expect = "none")
    return {"path": path, "line": "Recorded %s." % path}

def decisions_without_why(input):
    says = "the decision gives no reason in `why`"
    return {"findings": [{"path": path, "says": says} for path in without_why()]}
