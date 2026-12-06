# The rules plugin: requirements on files kept as rules/rule/v1 and v2
# records, and `for-path`, which lists the rules that apply to one path
# (plugins/rules/README.md).

RULE_TYPES = ["rules/rule/v2", "rules/rule/v1"]

# A reference that does not resolve degrades a rule without making it wrong
# about the paths it names, so such a rule still applies.
DANGLING = "board::ref::"

# How to close the obligation at a path.
CLOSE = "Once the work this obligation names is committed, delete it with `board rm %s -m '<message naming the work>'`; merging the work does not clear it."

def _set(chars, start):
    """The set token that starts at `chars[start]`, just past its `[`, and
    the index after its `]`, or None when no `]` closes it. As in SQLite, a
    `^` first negates, a `]` first is a member, and `a-z` is a range unless
    the `-` comes first, follows a range or ends the set."""
    n = len(chars)
    at = start
    invert = False
    if at < n and chars[at] == "^":
        invert = True
        at += 1
    singles = []
    ranges = []
    if at < n and chars[at] == "]":
        singles.append("]")
        at += 1
    prior = None
    for k in range(at, n):
        if k < at:
            continue
        c = chars[k]
        if c == "]":
            return ["[", invert, singles, ranges], k + 1
        if c == "-" and prior != None and k + 1 < n and chars[k + 1] != "]":
            ranges.append((prior, chars[k + 1]))
            prior = None
            at = k + 2
        else:
            singles.append(c)
            prior = c
            at = k + 1
    return None, n

def _tokens(pattern):
    """`pattern`'s tokens, or None when a `[` has no closing `]`, which
    SQLite's GLOB lets match nothing."""
    chars = [c for c in pattern.elems()]
    tokens = []
    at = 0
    for k in range(len(chars)):
        if k < at:
            continue
        c = chars[k]
        if c == "[":
            token, at = _set(chars, k + 1)
            if token == None:
                return None
            tokens.append(token)
        else:
            tokens.append(["=", c] if c not in ("*", "?") else [c])
            at = k + 1
    return tokens

def _one(token, c):
    if token[0] == "?":
        return True
    if token[0] == "=":
        return token[1] == c
    seen = c in token[2]
    for low, high in token[3]:
        if c >= low and c <= high:
            seen = True
    return seen != token[1]

def _matches(tokens, text):
    """Whether `tokens` match the whole of `text`: `after[j]` holds whether
    the tokens from the current one on match `text` from character `j`."""
    chars = [c for c in text.elems()]
    m = len(chars)
    after = [False] * m + [True]
    for i in range(len(tokens) - 1, -1, -1):
        token = tokens[i]
        here = [False] * (m + 1)
        for j in range(m, -1, -1):
            if token[0] == "*":
                here[j] = after[j] or (j < m and here[j + 1])
            elif j < m and _one(token, chars[j]):
                here[j] = after[j + 1]
        after = here
    return after[0]

def _glob(pattern, text):
    """Whether SQLite's `text GLOB pattern` holds: `*` matches any run of
    characters, `/` among them, `?` one character, and `[...]` one
    character of a set."""
    tokens = _tokens(pattern)
    return tokens != None and _matches(tokens, text)

def _report(program, path):
    """The JSON document that `program`, a command of the running Board,
    prints for `path`."""
    out, err = board.run(program, path = path)
    if err != None:
        refuse("rules::path::not_resolved", "Board cannot find the file %s names: %s" % (path, err["message"]), err["hint"], fields = {"path": path})
    return json.decode(out["stdout"] or "{}")

def _last(path):
    return path.rpartition("/")[2]

def _spelled(at, written):
    """Both spellings of the file at `at`, a path as Board prints it and the
    file's own path: a JSON file's path leaves out `.json`. When no file is
    `written` there yet, a name without a `.` is a JSON file's."""
    path = at["display"]
    if not written and path.endswith(".json"):
        return [path, path.removesuffix(".json")]
    if _last(path) != _last(at["path"]) or (not written and "." not in _last(path)):
        return [path, path + ".json"]
    return [path]

def _names(asked):
    """The paths, in each spelling, of the file that `asked` names through
    any link or mount, or that a file written there would have. `get` reads
    no index, so it costs far less than `refs`, which answers for what `get`
    does not read: a path with nothing there yet, a folder and a file over
    Board's size limit."""
    for path in [asked] + ([asked.removesuffix(".json")] if asked.endswith(".json") else []):
        for found in _report(programs.get, path).get("data", []):
            return _spelled(found["location"], True)
    report = _report(programs.refs, asked)
    for found in report.get("data", []):
        return _spelled(found["missing"] or found["location"], found["missing"] == None)
    for failure in report.get("failures", []):
        if failure["code"] != "board::path::not_found":
            refuse("rules::path::not_resolved", failure["message"], "run `board refs --missing %s` for how to repair it" % asked, fields = {"path": asked, "code": failure["code"]})
    return _spelled({"display": asked, "path": asked}, False)

def _root(row):
    """What goes before a path the rule `row` names, which starts at the
    root of the board that holds the rule, to make it a path here."""
    return "" if row["board"] in ("/", None) else row["board"]

def _within(row, path):
    """`path` from the root of the board that holds the rule `row`, or None
    when that board does not hold it."""
    root = _root(row)
    return path[len(root):] if path.startswith(root + "/") else None

def _applies(row, rule, asked, names):
    """Whether `rule` reaches the file with the paths `names`: one of its
    `paths` matches one of them, or its `applies_to` names one of them or
    the path `asked`, which may run through a link."""
    for path in [asked] + names:
        if _within(row, path) in rule.get("applies_to", []):
            return True
    for path in names:
        within = _within(row, path)
        for pattern in rule.get("paths", []) if within != None else []:
            if _glob(pattern, within[1:]):
                return True
    return False

def for_path(input):
    asked = input["path"]
    names = _names(asked)
    rules = []
    warnings = []
    for rule_type in RULE_TYPES:
        for row in board.records(type = rule_type):
            rule = row["body"]
            degraded = row["degraded"]
            if rule == None or (degraded != None and not degraded.startswith(DANGLING)):
                continue
            malformed = [pattern for pattern in rule.get("paths", []) if _tokens(pattern) == None]
            if malformed:
                warnings.append({
                    "rule": row["path"],
                    "message": "the pattern %r opens a [ set that no ] closes, so it matches nothing; the rule is left out" % malformed[0],
                })
                continue
            if _applies(row, rule, asked, names):
                owed = rule.get("kind") == "obligation"
                owed_by = rule.get("owed_by")
                rules.append({
                    "rule": row["path"],
                    "requirement": rule["requirement"],
                    "purpose": rule["purpose"],
                    "summary": rule.get("summary"),
                    "kind": rule.get("kind", "standing"),
                    "owed_by": _root(row) + owed_by if owed and owed_by != None else None,
                    "close": CLOSE % row["path"] if owed else None,
                })
    return {
        "rules": sorted(rules, key = lambda each: each["rule"]),
        "warnings": sorted(warnings, key = lambda each: each["rule"]),
    }
