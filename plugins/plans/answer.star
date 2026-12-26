# The owner's answers, and what `answer` and `withdraw` read of a question.
# An answer is what makes a question answered; the question's status stays
# as it was. A later, different answer replaces the current one in place and
# keeps it in the record's `earlier` list. An answer wins over a withdrawal,
# because `board sync` can join a copy of the board that withdrew a question
# with one that answered it.

load("read.star", "ACTOR", "QUESTIONS", "answers", "at", "fields", "naming", "own")
load("write.star", "author")

# What an answer keeps of itself in `earlier` once another replaces it.
KEPT = ["choice", "words", "answered", "by", "evidence", "written_by", "given_as"]

LIST = "list the open questions with `board plans open`"

def refused(call, reason, path, message, hint):
    refuse("plans::%s::%s" % (call, reason), message, hint, fields = {"path": path})

def beside(path):
    """Where `answer` writes the answer to the question at `path`:
    `/…/questions/<id>` with `answers` in place of `questions`, or None for
    a path in no `questions/` folder, which `answer` refuses."""
    segments = path[1:].split("/")
    if len(segments) < 2 or segments[-2] != "questions" or "" in segments:
        return None
    return "/" + "/".join(segments[:-2] + ["answers", segments[-1]])

def answer_path(call, path):
    """The path `beside` gives for the question at `path`."""
    to = beside(path)
    if to == None:
        refused(call, "not_a_question_path", path, "%s is not a question's path, which ends in /questions/<id>" % path, "give the path plans.open lists for the question")
    return to

def asked_at(call, path):
    """The question at `path`, and every answer that names it."""
    row = at(path)
    if row == None:
        refused(call, "no_question", path, "nothing at %s is a question" % path, LIST)
    if row["type"] not in QUESTIONS:
        refused(call, "no_question", path, "%s is a %s, not a %s" % (path, row["type"], QUESTIONS[0]), LIST)
    if type(row["body"]) != "dict":
        refused(call, "no_question", path, "%s does not read as a %s" % (path, QUESTIONS[0]), "run `board check` on the path and fix the question")
    return row, naming(answers(), row)

def still_open(call, row, given):
    if given:
        refused(
            call,
            "already_answered",
            row["path"],
            "%s already has an answer at %s, so nothing was recorded" % (row["path"], ", ".join([each["path"] for each in given])),
            "read that answer with `board get`; plans.answer replaces only the answer at the question's own id under answers/",
        )
    status = row["body"].get("status")
    if status != "open":
        refused(call, "not_open", row["path"], "%s is %s, not open, so nothing was recorded" % (row["path"], status), "act on a question that `board plans open` lists")

def text(record, key, default):
    value = record.get(key)
    return value if type(value) == "string" else default

def repeated(path, held, by):
    """The output for the stored answer `held` to the question at `path`,
    given again: each author in `by` that it lacks joins its `by`, and
    nothing else changes."""
    body = held["body"]
    stored = body.get("by") or {}
    added = {key: value for key, value in by.items() if key not in stored}
    line = "already answered: %s has this answer at %s" % (path, held["path"])
    if added:
        record = dict(body)
        record["by"] = dict(stored.items() + added.items())
        board.put(held["path"], record, expect = held["blob"])
        line += ", whose by now names " + " and ".join(["%s %s" % pair for pair in added.items()])
    return {
        "outcome": "by_added" if added else "already_answered",
        "answer": held["path"],
        "question": path,
        "choice": text(body, "choice", "none"),
        "words": text(body, "words", ""),
        "answered": text(body, "answered", ""),
        "line": line,
    }

def history(replaced):
    """The answers that the one replacing `replaced` keeps, oldest first.
    The time of each is in UTC with the offset `Z`, which the schema of an
    earlier answer needs."""
    was = {key: replaced[key] for key in KEPT if key in replaced}
    answered = was.get("answered")
    if type(answered) == "string" and not answered.endswith("Z"):
        moment = time.moment(answered)
        if moment != None:
            was["answered"] = time.utc(moment)
    return (replaced.get("earlier") or []) + [was]

def record_answer(input):
    path = input["path"]
    option = input["option"]
    by = author(input, ACTOR)
    to = answer_path("answer", path)
    row, given = asked_at("answer", path)
    question = row["body"]
    options = {each["id"]: each["text"] for each in question.get("options") or [] if type(each) == "dict" and type(each.get("id")) == "string" and type(each.get("text")) == "string"}
    chosen = option in options

    # Only a chosen option's text fills a gap.
    words = input.get("words") or options.get(option)

    # Two answers that name one question, or one at another path, leave no
    # answer that this one can replace.
    current = given[0] if len(given) == 1 and type(given[0]["body"]) == "dict" else None
    if current != None and words != None and text(current["body"], "choice", "none") == option and current["body"].get("words") == words:
        return repeated(path, current, by)
    if current == None or current["path"] != to:
        current = None
        still_open("answer", row, given)
    if not chosen and option != "none":
        refused("answer", "unknown_option", path, "%s has no option %s; it offers %s" % (path, option, ", ".join(options) or "no options"), "give one of those ids, or none with the owner's words")
    if words == None:
        refused("answer", "words_needed", path, "option none chooses no option, so the answer needs the owner's words", "give words, or give the id of an option")

    # A reference is read from the root of the board it is in, and the
    # answer lands in the question's board.
    now = board.clock()["now"]
    record = {"$type": "plans/answer/v3", "question": own(row), "words": words, "answered": now}
    if chosen:
        record["choice"] = option
    if by:
        record["by"] = by
    if input.get("written_by") != None:
        record["written_by"] = input["written_by"]
    if input.get("given_as") != None:
        record["given_as"] = input["given_as"]
    if current != None:
        record["earlier"] = history(current["body"])
    board.put(to, record, expect = "none" if current == None else current["blob"])

    # The question is put back unchanged, so that a question withdrawn or
    # edited after the read refuses the whole batch.
    board.put(path, question, expect = row["blob"])
    return {"answer": to, "question": path, "choice": option, "words": words, "answered": now}

def put_unanswered(row, record):
    """Queues `record` in place of the question `row`, which was read as
    unanswered. The put is refused when the question changed after the read,
    and when `answer` stored an answer to it, which leaves the question as it
    was. `answer` writes over no other file, so one at the answer's path
    that does not name the question needs no check."""
    to = beside(row["path"])
    if to != None:
        held = board.get(to)
        if held == None or fields(held).get("question") in [row["path"], own(row)]:
            board.absent(to)
    board.put(row["path"], record, expect = row["blob"])

def withdrawn(row, reason):
    """Queues the question `row` as withdrawn for `reason`."""
    record = dict(row["body"])
    record["status"] = "withdrawn"
    record["withdrawn_reason"] = reason
    put_unanswered(row, record)
