# The rules plugin: requirements on files kept as rules/rule/v1 and v2
# records, and `for-path`, which lists the rules that apply to one path
# (plugins/rules/README.md).

load("glob.star", "glob", "tokens_of")

RULE_TYPES = ["rules/rule/v2", "rules/rule/v1"]

# A reference that does not resolve degrades a rule without making it wrong
# about the paths it names, so such a rule still applies.
DANGLING = "board::ref::"

# How to close the obligation at a path.
CLOSE = "Once the work this obligation names is committed, delete it with `board rm %s -m '<message naming the work>'`; merging the work does not clear it."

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

def _protected(path):
    """Whether `path` is out of a plugin's reach: a `.board`, `.` or `..`
    segment, `/effects` or `/orders`, or `<mount>/effects` or
    `<mount>/orders` for any mount."""
    segments = [segment.lower() for segment in path.split("/") if segment]
    for segment in segments:
        if segment in (".", "..", ".board"):
            return True
    if segments and segments[0] in ("effects", "orders"):
        return True
    if "effects" not in segments and "orders" not in segments:
        return False
    for row in board.records(type = "board/mount/v1"):
        if row["body"] != None:
            continue
        root = [segment.lower() for segment in row["path"].split("/") if segment]
        if root and len(segments) > len(root) and segments[:len(root)] == root and segments[len(root)] in ("effects", "orders"):
            return True
    return False

def _names(asked):
    """The paths, in each spelling, of the file that `asked` names through
    any link or mount, or that a file written there would have. `locate`
    reads no index when the file exists, and with `missing = True` answers
    for what `get` does not read: a path with nothing there yet, a folder
    and a file over Board's size limit."""
    if _protected(asked):
        return _spelled({"display": asked, "path": asked}, False)
    for path in [asked] + ([asked.removesuffix(".json")] if asked.endswith(".json") else []):
        if _protected(path):
            continue
        found, _ = board.locate(path)
        if found != None:
            return _spelled(found, True)
    found, err = board.locate(asked, missing = True)
    if found != None:
        return _spelled(found, found["exists"])
    if err != None:
        refuse("rules::path::not_resolved", err["message"], "run `board refs --missing %s` for how to repair it" % (board.quote(asked) or "<path>"), fields = {"path": asked, "code": err["code"]})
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
            if glob(pattern, within[1:]):
                return True
    return False

def _target(path):
    """Resolves a personal-board `overrides` path to the rule's display path."""
    for candidate in [path] + ([path.removesuffix(".json")] if path.endswith(".json") else []):
        found, _ = board.locate(candidate)
        if found != None:
            return found["display"]
    return path

def for_path(input):
    asked = input["path"]
    names = _names(asked)
    valid = []
    warnings = []
    for row in board.records(type = RULE_TYPES):
        rule = row["body"]
        degraded = row["degraded"]
        if rule == None or (degraded != None and not degraded.startswith(DANGLING)):
            continue
        malformed = [pattern for pattern in rule.get("paths", []) if tokens_of(pattern) == None]
        if malformed:
            warnings.append({
                "rule": row["path"],
                "message": "the pattern %r opens a [ set that no ] closes, so it matches nothing; the rule is left out" % malformed[0],
            })
            continue
        valid.append(row)
    by_path = {row["path"]: row for row in valid}
    suppressed = {}
    targets = {}
    for row in valid:
        rule = row["body"]
        if row["board"] == "/" and rule.get("overrides") != None:
            target = _target(rule["overrides"])
            suppressed[target] = True
            targets[row["path"]] = target
    rules = []
    for row in valid:
        rule = row["body"]
        if row["board"] != "/" and row["path"] in suppressed:
            continue
        if row["board"] == "/" and rule.get("overrides") != None:
            if rule.get("waive", False):
                continue
            if rule.get("paths") != None or rule.get("applies_to") != None:
                matched = _applies(row, rule, asked, names)
            else:
                target = by_path.get(targets[row["path"]])
                matched = target != None and _applies(target, target["body"], asked, names)
        else:
            matched = rule.get("requirement") != None and _applies(row, rule, asked, names)
        if matched:
            owed = rule.get("kind") == "obligation"
            owed_by = rule.get("owed_by")
            rules.append({
                "rule": row["path"],
                "requirement": rule["requirement"],
                "purpose": rule["purpose"],
                "summary": rule.get("summary"),
                "kind": rule.get("kind", "standing"),
                "owed_by": _root(row) + owed_by if owed and owed_by != None else None,
                "close": CLOSE % (board.quote(row["path"]) or "<path>") if owed else None,
            })
    return {
        "rules": sorted(rules, key = lambda each: each["rule"]),
        "warnings": sorted(warnings, key = lambda each: each["rule"]),
    }
