# `sweep` withdraws each open question of this board that no longer needs
# the owner, with the reason. The record stays, withdrawn.
#
# A merged question waits on its later askers' work too, which `blocks` does
# not name, so ended work withdraws only a question with one asker. Board
# knows nothing of sessions, so the caller names the archived ones; a person
# or an agent without a session is never archived. An open question that
# repeats another open one stays, because `ask` merges repeats when they are
# filed. One that repeats answered ones goes once those concern everything it
# concerns, because an answer about one thing is none about another.

load("answer.star", "withdrawn")
load("digest.star", "readable")
load("match.star", "answered", "settling", "words")
load("read.star", "ENDED", "answers", "fields", "of_context", "questions", "unanswered")

# The most withdrawn questions the output lists.
LISTED = 100

KINDS = ["done", "dropped", "archived", "answered"]

def askers_archived(each, archived):
    """Why the question `each` goes when every asker is a session in
    `archived`; None when one is not."""
    sessions = [by.get("session") for by in [each.by] + each.also]
    if any([session not in archived for session in sessions]) or any([by.get("person") != None for by in each.also]):
        return None
    if len(sessions) == 1:
        return "the session that asked it, %s, is archived." % sessions[0]
    return "the sessions that asked it, %s and %s, are archived." % (sessions[0], ", ".join(sessions[1:]))

def found(open, archived, earlier):
    """The kind and reason of each question of `open` to withdraw, with its
    row. `earlier` gives the answered questions, by their words."""
    out = []
    for each in open:
        if each.work in ENDED and not each.also:
            out.append((each.row, each.work, "the work it blocks, %s, is %s." % (each.listed["blocks"], each.work)))
            continue
        why = askers_archived(each, archived)
        if why != None:
            out.append((each.row, "archived", why))
            continue
        used = settling(each.row, earlier.get(words(each.listed["question"]), []))
        if used:
            why = ["%s asked the same and was answered at %s" % (question["path"], answer["path"]) for question, answer in used]
            out.append((each.row, "answered", ", and ".join(why) + "."))
    return out

def by_words(pairs):
    """The answered questions `pairs`, each with its answer, by their
    words."""
    earlier = {}
    for question, answer in pairs:
        text = fields(question).get("question")
        if type(text) == "string":
            earlier.setdefault(words(text), []).append((question, answer))
    return earlier

def clear(input):
    apply = input.get("apply", False)
    here = [row for row in questions() if row["board"] == "/"]
    named = answers()
    open, _ = readable(of_context(unanswered(here, named), input.get("context")))
    going = found(open, input.get("archived") or [], by_words(answered(here, named)) if open else {})
    counts = {kind: 0 for kind in KINDS}
    listed = []
    for row, kind, why in going:
        reason = "plans.sweep: " + why
        counts[kind] += 1
        if len(listed) < LISTED:
            listed.append({"path": row["path"], "kind": kind, "reason": reason})
        if apply:
            withdrawn(row, reason)
    return {
        "applied": apply,
        "withdrawn": listed,
        "total": len(going),
        "truncated": len(going) > LISTED,
        "counts": counts,
        "remaining": len(open) - len(going),
    }
