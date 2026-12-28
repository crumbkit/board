# Reads a journey's or a steps record's prose into steps, expands `use:`
# lines, and lints the lines a program decides (plugins/journeys/README.md).

KINDS = ["json", "keep", "see", "expect", "shot"]
OPS = ["=", "!=", "in", "is"]
LOWER = "abcdefghijklmnopqrstuvwxyz"
DIGITS = "0123456789"
REFS = {"\"": "${%s}", "((": "${%s}", "'": "'\"${%s}\"'"}

def _step(id, title, source = None, use = None):
    return {"id": id, "title": title, "commands": [], "lines": [], "source": source, "use": use}

def strip_number(title):
    """The heading without a leading `1.` and the space after it."""
    title = title.strip()
    count = 0
    for c in title.elems():
        if c not in DIGITS:
            break
        count += 1
    if count > 0 and title[count:count + 1] == ".":
        return title[count + 1:].strip()
    return title

def slug(title):
    """A step's id: its heading without the number, lowercased, with each run
    of other characters made one `-`."""
    out = ""
    for c in strip_number(title).lower().elems():
        if c in LOWER or c in DIGITS:
            out += c
        elif not out.endswith("-"):
            out += "-"
    return out.strip("-")

def is_name(text):
    """A `{name}` a value binds: a lowercase word, optionally `:` and a port."""
    word, colon, port = text.partition(":")
    if not word or word[0] not in LOWER:
        return False
    for c in word.elems():
        if c not in LOWER and c not in DIGITS and c != "_":
            return False
    if colon:
        if not port:
            return False
        for c in port.elems():
            if c not in LOWER and c not in DIGITS and c not in "_-":
                return False
    return True

def plain_word(text):
    """Whether `text` is letters, digits, `-` and `_`, starting with a letter
    or digit, so `<out>/<text>.png` names a file in `<out>`."""
    word = LOWER + LOWER.upper() + DIGITS
    if not text or text[0] not in word:
        return False
    for c in text.elems():
        if c not in word and c not in "-_":
            return False
    return True

def plain_shot(text):
    """Whether a `shot:` name is a plain word once each `{name}` is filled."""
    return plain_word(fill(text, {n: "x" for n in fill(text, {})[1]})[0])

def quoting(text):
    """Where bash reads each `{` of `text`, by index (a key of REFS, else a
    plain word), and whether `<<` outside quotes, comments and `(( ))` opens a heredoc."""
    frames, where, heredoc, skip = [""], {}, False, 0
    for i in range(len(text)):
        c, top, inner = text[i], frames[-1], [f for f in frames if f != "("][-1]
        if skip > 0:
            skip -= 1
        elif c == "{":
            where[i] = inner
        elif c == top and c in ("'", "\"", "`") or c == ")" and top not in ("'", "\"", "", "#") or c == "\n" and top == "#":
            frames.pop()
        elif top in ("'", "#"):
            continue
        elif c == "#" and top != "\"" and text[i - 1:i] in ("", " ", "\t", "\n", ";", "&", "|", "("):
            frames.append("#")
        elif c == "\\":
            skip = 1
        elif c == "(" and (top != "\"" or text[i - 1:i] == "$"):
            frames.append({"$": "$(", "(": "(("}.get(text[i - 1:i], "("))
        elif c == "`" or c in ("'", "\"") and top != "\"":
            frames.append(c)
        elif text[i:i + 2] == "<<" and top != "\"" and inner != "((":
            heredoc = heredoc or text[i + 2:i + 3] != "<"
            skip = 2
    return where, heredoc

def fill(text, values, shell = False):
    """`text` with each bound `{name}` filled, and the names left unbound. With
    `shell`, each gets a reference to its bash variable, quoted for its place."""
    where, at = quoting(text)[0] if shell else {}, len(text.split("{")[0])
    parts = text.split("{")
    out = parts[0]
    unbound = []
    for part in parts[1:]:
        name, close, rest = part.partition("}")
        if close and is_name(name) and name in values and (not shell or at in where):
            out += (REFS.get(where[at], "\"${%s}\"") % ("journeys_value_%d" % sorted(values).index(name)) if shell else values[name]) + rest
        elif close and is_name(name) and name not in values:
            unbound.append(name)
            out += "{" + part
        else:
            out += "{" + part
        at += len(part) + 1
    return out, unbound

def _unique(journey, id):
    ids = [s["id"] for s in journey["steps"]]
    found = id
    for n in range(2, len(ids) + 3):
        if found not in ids:
            return found
        found = "%s-%d" % (id, n)
    return found

def _console(step, current, line):
    if line.startswith("$ "):
        current = {"text": line[2:], "status": "0", "output": []}
        step["commands"].append(current)
    elif line.startswith("> ") and current != None:
        current["text"] += "\n" + line[2:]
    elif line.startswith("? ") and current != None:
        current["status"] = line[2:].strip()
    elif current != None:
        current["output"].append(line)
    return current

def _use_line(raw):
    """The path and the rest of a `use:` line, or None."""
    if raw.startswith(" "):
        return None
    text = raw.strip()
    if text.startswith("- "):
        text = text[2:]
    if not text.startswith("use: "):
        return None
    path, _, rest = text[5:].strip().partition(" ")
    return path, rest

def parse(prose, changes = "reads", resolve = None):
    """The journey's Before, Steps and After, and the problems found.

    `resolve(path)` gives a steps record's `(prose, frontmatter)`, or a
    string saying why it cannot. A `use:` line in Steps puts that record's
    steps in its place.
    """
    journey = _read(prose, changes)
    items = journey["steps"]
    journey["steps"] = []
    for item in items:
        if item.get("marker"):
            _expand(journey, item["path"], item["rest"], resolve)
        else:
            item["id"] = _unique(journey, slug(item["title"]))
            journey["steps"].append(item)
    return journey

def _read(prose, changes = "reads"):
    """The sections of `prose`, with each `use:` line as a marker in Steps."""
    journey = {"changes": changes, "before": _step("before", "Before"), "steps": [], "after": _step("after", "After"), "problems": []}
    section = ""
    step = None
    fence = None
    current = None
    for raw in prose.split("\n"):
        raw = raw.rstrip("\r")
        if fence != None:
            line = raw[len(fence):] if raw.startswith(fence) else raw.lstrip()
            if line.startswith("```"):
                fence = None
            elif step != None:
                current = _console(step, current, line)
            continue
        stripped = raw.strip()
        if raw.startswith("## "):
            section = raw[3:].strip().lower()
            step = journey["before"] if section == "before" else journey["after"] if section == "after" else None
            continue
        if raw.startswith("### ") and section == "steps":
            title = strip_number(raw[4:])
            step = _step("", title)
            journey["steps"].append(step)
            continue
        use = _use_line(raw) if section == "steps" else None
        if use != None:
            journey["steps"].append({"marker": True, "path": use[0], "rest": use[1]})
            step = None
            continue
        if stripped.startswith("```console"):
            fence = raw[:len(raw) - len(raw.lstrip())]
            current = None
            continue
        if step == None:
            continue
        if raw.startswith("- "):
            kind, sep, rest = stripped[2:].partition(": ")
            if sep and kind in KINDS:
                step["lines"].append({"kind": kind, "text": rest.strip(), "after": len(step["commands"])})
        elif raw.startswith("  ") and stripped and step["lines"] and not stripped.startswith("- "):
            step["lines"][-1]["text"] += " " + stripped
    return journey

def _expand(journey, path, rest, resolve):
    """Appends the steps of the steps record at `path`, its parameters filled."""
    where = "use: " + path
    if resolve == None:
        journey["problems"].append(where + ": no steps record can be read here")
        return
    found = resolve(path)
    if type(found) == "string":
        journey["problems"].append("%s: %s" % (where, found))
        return
    prose, record = found
    params = record.get("params") or {}
    given = {}
    for pair in rest.split():
        key, _, value = pair.partition("=")
        given[key] = value
    values = {}
    for key in given:
        if key not in params:
            journey["problems"].append("%s: %s is not a parameter of the steps record (it takes %s)" % (where, key, ", ".join(sorted(params)) or "none"))
    for key in sorted(params):
        spec = params[key]
        if key in given:
            values[key] = given[key]
        elif type(spec) == "dict" and "default" in spec:
            values[key] = str(spec["default"])
        else:
            journey["problems"].append("%s: needs %s=<value>" % (where, key))
    shared = _read(prose)
    journey["problems"].extend(["%s: %s" % (where, p) for p in shared["problems"]])
    if [1 for s in shared["steps"] if s.get("marker")]:
        journey["problems"].append(where + ": a steps record cannot use another")
    uses = []
    for s in journey["steps"]:
        if s["use"] != None and s["use"] not in uses:
            uses.append(s["use"])
    occurrence = len(uses)

    def sub(text):
        for key in values:
            text = text.replace("{" + key + "}", values[key])
        return text

    for used in [s for s in shared["steps"] if not s.get("marker")]:
        title = sub(used["title"])
        step = _step(_unique(journey, slug(title)), title, path, occurrence)
        step["commands"] = [{"text": sub(c["text"]), "status": c["status"], "output": [sub(o) for o in c["output"]]} for c in used["commands"]]
        step["lines"] = [{"kind": l["kind"], "text": sub(l["text"]), "after": l["after"]} for l in used["lines"]]
        journey["steps"].append(step)

def json_line(text):
    """`(quantifier, pointer, op, value)` of a `json:` line, or None."""
    quantifier = None
    for word in ["some ", "every "]:
        if text.startswith(word):
            quantifier = word.strip()
            text = text[len(word):]
    if not text.startswith("/"):
        return None
    pointer, _, after = text.partition(" ")
    op, _, value = after.partition(" ")
    if op not in OPS or not value or "\t" in pointer:
        return None
    return quantifier, pointer, op, value

def keep_line(text):
    """`(name, where)` of a `keep:` line, or None."""
    name, sep, where = text.partition(" = ")
    if not sep or not is_name(name) or ":" in name:
        return None
    if where == "stdout" or (where.startswith("/") and " " not in where):
        return name, where
    return None

def see_line(text):
    """`(role, name)` of a `see:` line, or None."""
    role, sep, rest = text.partition(" \"")
    if not sep or not role or not rest.endswith("\""):
        return None
    for c in role.elems():
        if c not in LOWER:
            return None
    return role, rest[:-1]

def lint(journey):
    """Each problem with the journey's lines and `use:` lines."""
    problems = list(journey["problems"])
    for step in [journey["before"]] + journey["steps"] + [journey["after"]]:
        for line in step["lines"]:
            where = "%s: %s: %s" % (step["id"], line["kind"], line["text"])
            if line["kind"] == "json":
                parsed = json_line(line["text"])
                if parsed == None:
                    problems.append(where + ": write [some|every] <pointer> <=|!=|in|is> <value>")
                elif "*" in parsed[1] and parsed[0] == None:
                    problems.append(where + ": a pointer with * needs some or every in front")
            elif line["kind"] == "keep" and keep_line(line["text"]) == None:
                problems.append(where + ": write <name> = <pointer> or <name> = stdout")
            elif line["kind"] == "see" and see_line(line["text"]) == None:
                problems.append(where + ": write <role> \"<name>\" or text \"<text>\"")
            elif line["kind"] == "shot" and not plain_shot(line["text"]):
                problems.append(where + ": name the shot with letters, digits, - and _, starting with a letter or digit")
    for step in journey["steps"]:
        if slug(step["title"]) in ("", "before", "after"):
            problems.append("### %s: give the step a heading with a letter or digit, other than Before or After" % step["title"])
    return problems
