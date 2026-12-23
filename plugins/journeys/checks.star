# The checks a program decides: trycmd output patterns, JSON pointer lines
# and accessibility-snapshot lines (plugins/journeys/README.md).

load("parse.star", "json_line", "see_line")

TYPES = {"array": "list", "object": "dict", "string": "string", "boolean": "bool", "null": "NoneType"}

def _line_matches(pattern, line):
    """trycmd's `[..]`: any part of one line."""
    parts = pattern.split("[..]")
    if len(parts) == 1:
        return pattern == line
    first, last = parts[0], parts[-1]
    if not line.startswith(first) or not line.endswith(last) or len(line) < len(first) + len(last):
        return False
    middle = line[len(first):len(line) - len(last)]
    for part in parts[1:-1]:
        at = middle.find(part)
        if at < 0:
            return False
        middle = middle[at + len(part):]
    return True

def output_matches(expected, actual):
    """trycmd's rules: `...` is any lines, `[..]` any part of a line, and
    trailing spaces do not count."""
    patterns = [None if line.strip() == "..." else line.rstrip() for line in expected]
    actual = [line.rstrip() for line in actual]
    n, m = len(patterns), len(actual)

    # ok[i][j]: patterns[i:] match actual[j:].
    ok = [[False] * (m + 1) for _ in range(n + 1)]
    ok[n][m] = True
    for i in reversed(range(n)):
        for j in reversed(range(m + 1)):
            pattern = patterns[i]
            if pattern == None:
                ok[i][j] = ok[i + 1][j] or (j < m and ok[i][j + 1])
            else:
                ok[i][j] = j < m and ok[i + 1][j + 1] and _line_matches(pattern, actual[j])
    return ok[0][0]

def pointer_values(doc, pointer):
    """The values a JSON pointer names; `*` is each item of a list or object."""
    nodes = [doc]
    for raw in pointer.split("/")[1:]:
        head = raw.replace("~1", "/").replace("~0", "~")
        found = []
        for node in nodes:
            if head == "*":
                if type(node) == "list":
                    found.extend(node)
                elif type(node) == "dict":
                    found.extend(node.values())
            elif type(node) == "list" and head.isdigit() and int(head) < len(node):
                found.append(node[int(head)])
            elif type(node) == "dict" and head in node:
                found.append(node[head])
        nodes = found
    return nodes

def _is(value, name):
    if name == "number":
        return type(value) in ("int", "float")
    return TYPES.get(name) == type(value)

BAD = {"journeys": "not json"}

def check_json(line, doc):
    """`(ok, values)` for a `json:` line against the step's JSON output.
    Every pointer value must pass, or with `some` any one; no value fails."""
    parsed = json_line(line)
    if parsed == None:
        return False, []
    quantifier, pointer, op, raw = parsed
    values = pointer_values(doc, pointer)
    want = None
    if op != "is":
        want = json.decode(raw, default = BAD)
        if want == BAD:
            return False, values
        if op == "in" and type(want) != "list":
            return False, values
    results = []
    for value in values:
        if op == "is":
            results.append(_is(value, raw))
        elif op == "=":
            results.append(value == want)
        elif op == "!=":
            results.append(value != want)
        else:
            results.append(value in want)
    if not results:
        return False, values
    if quantifier == "some":
        return any(results), values
    return all(results), values

def _unquote(text):
    """`(plain, rest)` of `text`, which starts with a YAML single-quoted
    scalar: its words with each `''` as `'`, and what follows its closing
    quote. An unclosed quote takes the rest of the line."""
    rest = text[1:]
    plain = ""
    for _ in range(len(rest) + 1):
        head, sep, rest = rest.partition("'")
        plain += head
        if not sep:
            break
        if not rest.startswith("'"):
            break
        plain += "'"
        rest = rest[1:]
    return plain, rest

def _plain(text):
    """A snapshot line as Playwright meant it. An entry whose name holds a
    colon or an apostrophe is written in single quotes, as
    `- 'heading "Re: It''s here"': value`, and a `text:` value may be too;
    each loses its quotes and has `''` read as `'`. Any other line is only
    stripped."""
    line = text.strip()
    if not line.startswith("- "):
        return line
    rest = line[2:]
    if rest.startswith("'"):
        key, after = _unquote(rest)
    else:
        key, sep, value = rest.partition(": ")
        after = sep + value
    if after.startswith(": '"):
        value, tail = _unquote(after[2:])
        after = ": " + value + tail
    return "- " + key + after

def check_see(line, snapshot):
    """Whether a `see:` line's role and name, or `text`, is in the snapshot."""
    parsed = see_line(line)
    if parsed == None:
        return False
    role, name = parsed
    lines = [_plain(text.replace("\\\"", "\"")) for text in snapshot.split("\n")]
    if role == "text":
        return any([name in text for text in lines])
    want = "- %s \"%s\"" % (role, name)
    return any([text.startswith(want) for text in lines])
