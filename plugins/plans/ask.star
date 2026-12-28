# `ask` files a question for the owner, unless one already asks it. Answered
# questions in the same words, also withdrawn, that together concern
# everything the asker's does give the asker their answers, and the decisions
# that name an answer or its question, and nothing is filed. Otherwise an
# open question that asks the same words about a common record takes the
# asker into its `also_by`, so the owner sees one question and the answer
# reaches every asker. It takes what the asker says it concerns into its
# `refs`, except a record that another question in the same words already
# concerns. The asker is told what that leaves out, with the answers about it.

load("answer.star", "put_unanswered")
load("digest.star", "first", "readable")
load("match.star", "answered", "asking", "beyond", "newest", "settling")
load("read.star", "ACTOR", "answers", "base", "concerns", "part", "questions", "subjects", "unanswered")
load("write.star", "NO_AUTHOR", "author", "new", "resolved")

# The inputs a question stores under their own names.
STORED = ["recommendation", "why", "blocks", "blocked_work", "note", "context_path", "role"]

def options(given):
    """Each `<id>=<text>` of `given` as an option."""
    found = {}
    for each in given:
        id, _, text = each.partition("=")
        if id.strip() == "" or text.strip() == "" or id in found:
            refuse(
                "plans::ask::bad_option",
                "the option %s %s" % (repr(each), "repeats the id " + id if id in found else "is not <id>=<text>"),
                "give each option its own id and text, as --option 'ship=Ship it today.'",
                fields = {"option": each},
            )
        found[id] = text
    return [{"id": id, "text": text} for id, text in found.items()]

def asker(input):
    """Who asks: the authors the flags name, with the session the
    environment names when the flags name no session and no person, so a
    session that files as a program and agent can still find its questions."""
    by = author(input, ACTOR)
    session = board.context()["session"]
    if session != None and by.get("session") == None and by.get("person") == None:
        by["session"] = session
    if not by:
        refuse(
            "plans::ask::no_author",
            "the question names no author, so its answer could reach no one",
            NO_AUTHOR,
        )
    return by

def same(one, two):
    """Whether two actors are one asker: by session when the first names
    one, else by person, else by every field."""
    for key in ["session", "person"]:
        if one.get(key) != None:
            return two.get(key) == one[key]
    return one == two

def listing(things):
    """`things`, as `subjects` gives them, as the refs that name them."""
    return " and ".join([(path or "/") + ("#" + of if of else "") for path, of in things])

def told(question, answer):
    """One sentence that gives `answer`, what `question` was about, the
    option it chose and its words."""
    choice = answer["body"].get("choice")
    chose = ", chose " + choice if choice else ""
    return '%s, about %s%s: "%s"' % (answer["path"], listing(subjects(question)), chose, answer["body"].get("words") or "")

def recounted(what, used):
    """That the owner already answered `what`, with each answer of `used`,
    questions with their answers, the newest first."""
    several = " in %d answers, the newest first, and the newest about a thing counts for it" % len(used) if len(used) > 1 else ""
    return "The owner already answered %s%s. %s" % (what, several, " ".join([told(*pair) for pair in used]))

def joined(question, left, pairs):
    """What the asker who joined `question` is told. `left` is what they
    named and it does not concern, and `pairs` the answered questions in the
    same words with their answers. Asking alone about another part of a
    record that `question` concerns would join it again, so that waits."""
    path = question["path"]
    if not left:
        return path + " already asks this, and its answer reaches you too."
    lines = ["%s already asks this, but its answer will not be about %s." % (path, listing(left))]
    used, unanswered = newest(left, pairs)
    if used:
        lines.append(recounted("about " + listing([each for each in left if each not in unanswered]), used))
    held = concerns(question)
    apart = [each for each in unanswered if each[0] not in held]
    parts = [each for each in unanswered if each[0] in held]
    for things, then in [
        (apart, "with only %s in --refs" % ("that" if len(apart) == 1 else "those")),
        (parts, "again once %s is answered or withdrawn" % path),
    ]:
        if things:
            lines.append("The owner has not answered about %s: ask the same %s." % (listing(things), then))
    return " ".join(lines)

def merge(matches, by, refs, alike, pairs):
    """Adds the asker `by`, and those of `refs` it lacks, to the question of
    `matches` the owner reads first, or to the first that `by` already
    asked, which gains only the refs. A ref that another of the questions
    `alike` concerns is left out: another copy of the board may have
    answered this question without the ref, and after `board sync` that
    answer would make `sweep` withdraw the other question. `pairs` are the
    answered ones of `alike` with their answers."""
    asked = [each for each in matches if any([same(by, other) for other in [each.by] + each.also])]
    into = (asked or matches)[0]
    record = dict(into.row["body"])
    if not asked:
        record["also_by"] = into.also + [by]
    held = into.listed["refs"]
    parts = [part(ref) for ref in held]
    taken = [path for row in alike if row["path"] != into.row["path"] for path in concerns(row)]
    added = [ref for ref in refs if part(ref) not in parts and base(ref) not in taken]
    if added:
        # A v1 has no refs, and is otherwise a v2; a v2 or v3 keeps its type.
        record["$type"] = record["$type"].replace("question/v1", "question/v2")
        record["refs"] = held + added
    if added or not asked:
        put_unanswered(into.row, record)
    left = beyond([part(ref) for ref in refs if ref not in added], into.row)
    return {"outcome": "merged", "path": into.row["path"], "line": joined(into.row, left, pairs)}

def recalled(used):
    """The answers of `used`, questions with their answers, the newest
    first, and the decisions that name one or its question. `answer` is left
    out when there are several, because none of them counts for everything
    asked."""
    decisions = {}
    for path in [row["path"] for pair in used for row in pair]:
        for each in board.refs(path)["to"]:
            if any([pointer.startswith("/refs/") for pointer in each["pointers"]]) and board.get(each["path"])["type"] == "plans/decision/v1":
                decisions[each["path"]] = True
    question, answer = used[0]
    found = {"outcome": "answered", "path": question["path"], "decisions": sorted(decisions)}
    if len(used) > 1:
        found["line"] = recounted("this", used)
        return found
    words = answer["body"].get("words") or ""
    found["answer"] = {"path": answer["path"], "choice": answer["body"].get("choice"), "words": words}
    found["line"] = "The owner already answered this at %s: %s" % (answer["path"], words)
    return found

def file(input):
    if input.get("blocked_work") and not input.get("blocks"):
        refuse(
            "plans::ask::no_blocks",
            "the question says in blocked_work what waits on it but names no blocks, so the waiting line would not count it as blocking",
            "add --blocks with the path of the change or task that waits; when that work has no record, such as a pull request in another repository, file a task for it with `board tasks add` and name that task",
        )
    now = board.clock()["now"]
    record = {
        "$type": "plans/question/v3",
        "question": input["question"],
        "by": asker(input),
        "asked": now,
        "status": "open",
        "options": options(input.get("option") or []),
        "refs": resolved(input["refs"]),
    }
    for key in STORED:
        if input.get(key) != None:
            record[key] = input[key]

    # A put batch is one board's, so a question is merged only into one of
    # this board.
    here = [row for row in questions() if row["board"] == "/"]
    alike = asking(here, record["question"], {base(ref): True for ref in record["refs"]})
    if alike:
        named = answers()
        pairs = answered(alike, named)
        used = settling([part(ref) for ref in record["refs"]], pairs)
        if used:
            return recalled(used)
        matches, _ = readable(unanswered(alike, named))
        if matches:
            return merge(first(matches), record["by"], record["refs"], alike, pairs)
    path = new("/questions/", now, record)
    board.put(path, record, expect = "none")
    return {"outcome": "filed", "path": path, "line": "Filed %s; the owner sees it in /ask." % path}
