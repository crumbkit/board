# Which questions ask the same. Two questions do when their words match and
# they concern a common record or folder.

load("read.star", "concerns", "fields", "naming")

def words(text):
    """`text` in lower case with only its runs of letters and digits, one
    space apart."""
    return " ".join("".join([c if c.isalnum() else " " for c in text.lower().elems()]).split())

def shares(one, two):
    return any([path in two for path in one])

def asking(rows, text, contexts):
    """Those of the questions `rows` that ask the words of `text` about one
    of `contexts`."""
    wanted = words(text)
    found = []
    for row in rows:
        asked = fields(row).get("question")
        if type(asked) == "string" and shares(concerns(row), contexts) and words(asked) == wanted:
            found.append(row)
    return found

def given_at(answer):
    """The second `answer` was given, or 0 when its time cannot be read."""
    answered = fields(answer).get("answered")
    when = time.moment(answered) if type(answered) == "string" else None
    return when or 0

def answered(rows, named):
    """Each of the questions `rows`, open or withdrawn, with each answer
    among `named` that names it, the newest answer first."""
    found = [(row, answer) for row in rows for answer in naming(named, row)]
    return sorted(found, key = lambda pair: -given_at(pair[1]))
