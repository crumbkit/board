# `ask` files a question for the owner, unless one already asks it. An open
# question that asks the same words about a common record takes the asker
# into its `also_by`, so the owner sees one question and the answer reaches
# every asker. It takes what the asker says it concerns into its `refs`,
# except a record that another question in the same words already concerns.
# Answered ones, also withdrawn, give the asker their newest answer, and the
# decisions that name it or its question, and nothing is filed.

load("answer.star", "put_unanswered")
load("digest.star", "first", "readable")
load("match.star", "answered", "asking")
load("read.star", "ACTOR", "answers", "base", "concerns", "naming", "questions", "unanswered")
load("write.star", "author", "new", "resolved")

# The inputs a question stores under their own names.
STORED = ["recommendation", "why", "blocks", "blocked_work", "note", "context_path"]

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
    """Who asks: the authors the flags name, else the session the
    environment names."""
    by = author(input, ACTOR)
    if by:
        return by
    session = board.context()["session"]
    if session == None:
        refuse(
            "plans::ask::no_author",
            "the question names no author, so its answer could reach no one",
            "give --session with your local_ id, --person, or --program and --agent, or set BOARD_SESSION",
        )
    return {"session": session}

def same(one, two):
    """Whether two actors are one asker: by session when the first names
    one, else by person, else by every field."""
    for key in ["session", "person"]:
        if one.get(key) != None:
            return two.get(key) == one[key]
    return one == two

def merged(path):
    return {"outcome": "merged", "path": path, "line": "%s already asks this, and its answer reaches you too." % path}

def part(ref):
    """What `ref` names in any spelling: a record, or a part of one."""
    return base(ref), ref.partition("#")[2]

def merge(matches, by, refs, alike):
    """Adds the asker `by`, and those of `refs` it lacks, to the question of
    `matches` the owner reads first, or to the first that `by` already
    asked, which gains only the refs. A ref that another of the questions
    `alike`, each open or answered, concerns is left out: `sweep` would
    withdraw this question for an answer to that one."""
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
        # A v1 has no refs, and is otherwise a v2.
        record["$type"] = "plans/question/v2"
        record["refs"] = held + added
    if added or not asked:
        put_unanswered(into.row, record)
    return merged(into.row["path"])

def recalled(question, answer):
    """The answer `answer` to `question`, and the decisions that name
    either."""
    decisions = {}
    for path in [question["path"], answer["path"]]:
        for each in board.refs(path)["to"]:
            if any([pointer.startswith("/refs/") for pointer in each["pointers"]]) and board.get(each["path"])["type"] == "plans/decision/v1":
                decisions[each["path"]] = True
    body = answer["body"]
    words = body.get("words") or ""
    return {
        "outcome": "answered",
        "path": question["path"],
        "answer": {"path": answer["path"], "choice": body.get("choice"), "words": words},
        "decisions": sorted(decisions),
        "line": "The owner already answered this at %s: %s" % (answer["path"], words),
    }

def file(input):
    now = board.clock()["now"]
    record = {
        "$type": "plans/question/v2",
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
        waiting = unanswered(alike, named)
        given = answered(alike, named)
        matches, _ = readable(waiting)
        if matches:
            return merge(first(matches), record["by"], record["refs"], waiting + [question for question, _ in given])
        for question, answer in given:
            return recalled(question, answer)
    path = new("/questions/", now, record)
    board.put(path, record, expect = "none")
    return {"outcome": "filed", "path": path, "line": "Filed %s; the owner sees it in /ask." % path}
