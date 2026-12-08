# Which questions ask the same. Two questions do when their words match and
# they concern a common record or folder.

load("read.star", "concerns", "fields", "naming", "subjects")

# What `key` counts: the digits, which alone tell apart questions such as
# "Merge pull request 12?", and frequent letters. `i` and `k` are left out,
# the two ASCII letters that a character other than their capital lowers to:
# U+0130, the capital I with a dot, and U+212A, the Kelvin sign.
COUNTED = list("0123456789etaonsrl".elems())

def words(text):
    """`text` in lower case with only its runs of letters and digits, one
    space apart."""
    return " ".join("".join([c if c.isalnum() else " " for c in text.lower().elems()]).split())

def key(text):
    """How often each of `COUNTED` is in `text` in lower case, as `words`
    reads it. `words` keeps each of them, so texts with the same words have
    the same key. Texts with the same key may have other words."""
    lower = text.lower()
    return tuple([lower.count(each) for each in COUNTED])

def by_words(rows, texts):
    """Those of the questions `rows` that ask the words of each of `texts`,
    by text. Nothing frees memory during a call, and `words` takes many times
    the size of its text, so it reads a text only when one on the other side
    has the same key, and once."""
    keys = {text: key(text) for text in texts}
    near = {at: [] for at in keys.values()}
    for row in rows:
        asked = fields(row).get("question")
        if type(asked) == "string":
            at = key(asked)
            if at in near:
                near[at].append(row)
    worded = {at: {} for at in near}
    for at, held in near.items():
        for row in held:
            worded[at].setdefault(words(fields(row)["question"]), []).append(row)
    return {text: worded[at].get(words(text), []) if worded[at] else [] for text, at in keys.items()}

def asking(rows, text, contexts):
    """Those of the questions `rows` that ask the words of `text` about one
    of `contexts`."""
    return [row for row in by_words(rows, [text])[text] if any([path in contexts for path in concerns(row)])]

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

def beyond(wanted, question):
    """Those of `wanted`, things as `subjects` gives them, that `question`
    does not concern. A question about a whole record concerns each part of
    it, and one about a part only that part."""
    held = subjects(question)
    return [(path, of) for path, of in wanted if (path, "") not in held and (path, of) not in held]

def newest(wanted, pairs):
    """Those of `pairs`, answered questions with their answers, that count
    for one of `wanted`, and those of `wanted` that none concerns. The first
    pair that concerns a thing is taken for it."""
    left = wanted
    used = []
    for question, answer in pairs:
        rest = beyond(left, question)
        if len(rest) < len(left):
            used.append((question, answer))
            left = rest
    return used, left

def settling(wanted, pairs):
    """Those of `pairs`, answered questions in the words of another with
    their answers, that together concern each of `wanted`, what that other
    concerns as `subjects` gives it; none when something is left, or nothing
    is wanted."""
    used, left = newest(wanted, pairs)
    return [] if left else used
