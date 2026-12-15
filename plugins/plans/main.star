# The plans plugin (plugins/plans/README.md). A question for the owner lies
# at /questions/<id>, the owner's answer at /answers/<id> with the same id,
# and a decision at /decisions/<id>. `refs` names the records each question
# and decision concerns, its context first. A question stored elsewhere,
# such as under /projects/<name>/questions/, stays there, and its answer
# goes in the answers/ folder beside it. A question waits for the owner
# while its status is open and no answer names it, and an answer to a
# withdrawn question counts as any other.

load("answer.star", "answer_path", "asked_at", "record_answer", "still_open", "withdrawn")
load("ask.star", "file")
load("digest.star", "digest", "line", "waits")
load("sweep.star", "clear")
load("write.star", "NO_AUTHOR", "author", "new", "resolved")

def open(input):
    limit = int(input.get("limit", 100))
    found, unreadable = waits(input.get("context"))
    return {
        "questions": [each.listed for each in digest(found)[:limit]],
        "total": len(found),
        "truncated": len(found) > limit,
        "unreadable": unreadable,
    }

def waiting(input):
    found, unreadable = waits(input.get("context"))
    blocking = len([each for each in found if each.listed["critical"]])
    return {
        "total": len(found),
        "blocking": blocking,
        "unreadable": unreadable,
        "line": line(len(found), blocking, unreadable),
    }

def ask(input):
    return file(input)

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
    """Who decided: the session, person or agent the flags name, else the
    session the environment names, with the program the flags name."""
    by = author(input, ["session", "person", "program", "agent"])
    if by.get("session") == None and by.get("person") == None and by.get("agent") == None:
        session = board.context()["session"]
        if session == None:
            refuse(
                "plans::decide::no_author",
                "the decision names no author: give the deciding session, person or agent",
                NO_AUTHOR,
            )
        by["session"] = session
    return by

def decide(input):
    by = decider(input)
    now = board.clock()["now"]
    record = {
        "$type": "plans/decision/v1",
        "decision": input["decision"],
        "why": input["why"],
        "by": by,
        "decided": now,
        "refs": resolved(input["refs"]),
    }
    for key in ["alternatives", "urls", "decides"]:
        if input.get(key):
            record[key] = input[key]
    if input.get("review"):
        record["review"] = "wanted"
    path = new("/decisions/", now, record)
    board.put(path, record, expect = "none")
    return {"path": path, "line": "Recorded %s." % path}
