# `sweep` withdraws each open question of this board that no longer needs
# the owner, with the reason. The record stays, withdrawn.
#
# A merged question waits on its later askers' work too, which `blocks` does
# not name, so ended work withdraws only a question with one asker. A
# question whose blocked change or task is still open needs the owner
# whoever asked it, so archived askers withdraw it only when it blocks no
# such work. Board knows nothing of sessions, so the caller names the
# archived ones; an asker
# that names a person, a program or an agent is never archived, even beside
# the session it was filed from, since the role may outlive the session. An open question that
# repeats another open one stays, because `ask` merges repeats when they are
# filed. One that repeats answered ones goes once those concern everything it
# concerns, because an answer about one thing is none about another.

load("answer.star", "withdrawn")
load("digest.star", "readable")
load("match.star", "answered", "by_words", "settling")
load("read.star", "ENDED", "answers", "of_context", "questions", "subjects", "unanswered")

# The most withdrawn questions the output lists.
LISTED = 100

KINDS = ["done", "dropped", "archived", "answered"]

def askers_archived(each, archived):
    """Why the question `each` goes when every asker is a session in
    `archived` and names no person, program or agent; None otherwise. The
    caller asks only when the work `each` blocks is not still open."""
    askers = [each.by] + each.also
    sessions = [by.get("session") for by in askers]
    if any([session not in archived for session in sessions]):
        return None
    if any([by.get(key) != None for by in askers for key in ["person", "program", "agent"]]):
        return None
    if len(sessions) == 1:
        return "the session that asked it, %s, is archived." % sessions[0]
    return "the sessions that asked it, %s and %s, are archived." % (sessions[0], ", ".join(sessions[1:]))

def found(open, archived, earlier):
    """The kind and reason of each question of `open` to withdraw, with its
    row. `earlier` gives the answered questions that ask the same as each, with
    their answers, by its text."""
    out = []
    for each in open:
        if each.work in ENDED and not each.also:
            out.append((each.row, each.work, "the work it blocks, %s, is %s." % (each.listed["blocks"], each.work)))
            continue
        why = askers_archived(each, archived) if each.work != "active" else None
        if why != None:
            out.append((each.row, "archived", why))
            continue
        used = settling(subjects(each.row), earlier[each.listed["question"]])
        if used:
            why = ["%s asked the same and was answered at %s" % (question["path"], answer["path"]) for question, answer in used]
            out.append((each.row, "answered", ", and ".join(why) + "."))
    return out

def clear(input):
    apply = input.get("apply", False)
    here = [row for row in questions() if row["board"] == "/"]
    named = answers()
    waiting = unanswered(here, named)
    open, _ = readable(of_context(waiting, input.get("context")))
    paths = {row["path"]: True for row in waiting}
    others = [row for row in here if row["path"] not in paths]
    alike = by_words(others, [each.listed["question"] for each in open])
    earlier = {text: answered(rows, named) for text, rows in alike.items()}
    going = found(open, input.get("archived") or [], earlier)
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
