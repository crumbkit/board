# The prompts plugin (plugins/prompts/README.md): stored prompts that start
# one piece of work, rendered with their input values. Both capabilities only
# read, and only from the board's own tree.

PROMPT = "prompts/prompt/v1"

# The codes Board gives a record whose own fields are valid but whose links
# do not resolve. A prompt with one is still a prompt.
TREE_CODES = [
    "board::ref::dangling",
    "board::ref::unreadable",
    "board::ref::wrong_type",
    "board::ref::through_mount",
]

# The most prompts `list` shows; `total` counts the rest.
SHOWN = 100

# The longest input value, in characters. A value is a short identifier,
# such as a pull request number; the limit keeps a value from carrying a
# second set of instructions into the prompt.
MAX_VALUE = 200

# The longest input name, as the schema's `inputs` admits it.
MAX_NAME = 32

# Every Unicode format (Cf) character, such as U+202E, which reverses the
# text after it, and U+200B, a zero-width space, as (first, last) code
# points. A board-cli test compares it with the unicode-general-category
# crate, which says when a new Unicode version adds one.
FORMAT = [
    (0x00AD, 0x00AD),
    (0x0600, 0x0605),
    (0x061C, 0x061C),
    (0x06DD, 0x06DD),
    (0x070F, 0x070F),
    (0x0890, 0x0891),
    (0x08E2, 0x08E2),
    (0x180E, 0x180E),
    (0x200B, 0x200F),
    (0x202A, 0x202E),
    (0x2060, 0x2064),
    (0x2066, 0x206F),
    (0xFEFF, 0xFEFF),
    (0xFFF9, 0xFFFB),
    (0x110BD, 0x110BD),
    (0x110CD, 0x110CD),
    (0x13430, 0x1343F),
    (0x1BCA0, 0x1BCA3),
    (0x1D173, 0x1D17A),
    (0xE0001, 0xE0001),
    (0xE0020, 0xE007F),
]

def _format(point):
    """Whether the code point `point` is a format character."""
    if point < 0xAD:
        return False
    for first, last in FORMAT:
        if point < first:
            return False
        if point <= last:
            return True
    return False

def _unsafe(value):
    """Whether `value` is too long, spans lines, or holds a control or
    format character."""
    if len(value) > MAX_VALUE:
        return True
    for point in value.codepoints():
        if point <= 0x1F or (point >= 0x7F and point <= 0x9F):
            return True
        if point == 0x2028 or point == 0x2029 or _format(point):
            return True
    return False

def _name(text):
    """`text` when it is an input's name, as `{name}` names one, else None."""
    if len(text) < 1 or len(text) > MAX_NAME:
        return None
    at = 0
    for c in text.elems():
        letter = c >= "a" and c <= "z"
        later = (c >= "0" and c <= "9") or c == "_"
        if not (letter or (at > 0 and later)):
            return None
        at += 1
    return text

def _opened(part):
    """The name of the `{name}` placeholder that the `{` just before `part`
    opens, or None when it opens none. `part` holds no `{`, so a placeholder
    never overlaps the next one."""
    close = part.find("}")
    if close < 1:
        return None
    return _name(part[:close])

def _named(text):
    """The name of each `{name}` in `text`, in the order written."""
    names = []
    for part in text.split("{")[1:]:
        name = _opened(part)
        if name != None:
            names.append(name)
    return names

def _render(text, values):
    """`text` with each `{name}` of an input in `values` replaced by its
    value, in one pass, so a value holding `{pr}` stays literal. Every other
    brace stays."""
    parts = text.split("{")
    rendered = [parts[0]]
    for part in parts[1:]:
        name = _opened(part)
        if name != None and name in values:
            rendered.append(values[name])
            rendered.append(part[len(name) + 1:])
        else:
            rendered.append("{")
            rendered.append(part)
    return "".join(rendered)

def _listed(names):
    return ", ".join(names) if names else "none"

def _checked(declared, given):
    """Refuses `given` unless it names each declared input, names no other,
    and holds safe values."""
    unknown = sorted([name for name in given if name not in declared])
    if unknown:
        refuse(
            "prompts::input::unknown",
            "no input is named {}; the prompt takes {}".format(
                ", ".join(unknown),
                _listed(sorted(declared.keys())),
            ),
            fields = {"inputs": unknown},
        )
    missing = sorted([name for name in declared if name not in given])
    if missing:
        refuse(
            "prompts::input::missing",
            "the prompt needs a value for {}; give each in inputs on stdin".format(", ".join(missing)),
            fields = {"inputs": missing},
        )
    bad = sorted([name for name in given if _unsafe(given[name])])
    if bad:
        refuse(
            "prompts::input::bad_value",
            "the value of {} is longer than {} characters, spans lines or holds a control or format character; put a longer text in the prompt itself or in a separate brief".format(", ".join(bad), MAX_VALUE),
            fields = {"inputs": bad},
        )

def _ascii_alnum(c):
    return (c >= "a" and c <= "z") or (c >= "A" and c <= "Z") or (c >= "0" and c <= "9")

def _remote(value):
    """Whether `value` is a GitHub owner/name whose name is not `.` or `..`."""
    owner, slash, name = value.partition("/")
    if not slash or not owner or not name or name == "." or name == "..":
        return False
    for c in owner.elems():
        if not (_ascii_alnum(c) or c == "-"):
            return False
    for c in name.elems():
        if not (_ascii_alnum(c) or c == "-" or c == "." or c == "_"):
            return False
    return True

def _directory(value):
    """Whether `value` is an absolute path, or one under `~/`, with no `..`
    segment."""
    if value.startswith("~/"):
        rest = value[2:]
    elif value.startswith("/"):
        rest = value[1:]
    else:
        return False
    return ".." not in rest.split("/")

def _placed(runs_in, values):
    """`runs_in` rendered, once its value is still an owner/name or a path
    that stays put. The value obeys the rules for an input value too, so a
    given `runs_in` cannot carry a tab or U+202E into the place work starts."""
    key = "remote" if "remote" in runs_in else "directory"
    written = runs_in[key]
    value = _render(written, values)
    if key == "remote":
        shaped, kind = _remote(value), "a GitHub owner/name"
    else:
        shaped, kind = _directory(value), "an absolute path or one under ~/ without a .. segment"
    if shaped and not _unsafe(value):
        return {key: value}
    used = [name for name in _named(written) if name in values]
    refuse(
        "prompts::runs_in::invalid",
        "runs_in.{} renders as {}, which is not {}; check the values of the inputs: {}".format(
            key,
            json.encode(value),
            kind,
            _listed(used),
        ),
        fields = {"runs_in": {key: value}, "inputs": used},
    )
    return {}

def _glob_literal(path):
    """`path` as a SQLite GLOB that matches only itself."""
    return "".join(["[" + c + "]" if c in "*?[" else c for c in path.elems()])

def _in_prompts(path):
    """Whether a folder of `path`, not the file itself, is named `prompts`."""
    return "prompts" in path.split("/")[:-1]

def _not_prompt(path, at, kind, code):
    """Refuse `path` as no valid prompt, naming its type and Board's code."""
    refuse(
        "prompts::prompt::not_prompt",
        "{} is not a valid {} under a prompts/ directory (type {}, code {}); run `board check {}` to see what is wrong".format(
            path,
            PROMPT,
            kind or "none",
            code or "none",
            board.quote(at) or "<path>",
        ),
        fields = {"path": path, "code": code},
    )

def get(input):
    path = input["path"]
    at = "/" + path.lstrip("/")
    found = board.get(at)
    if found == None:
        refuse(
            "prompts::prompt::not_found",
            "no record is at {}; run `board ls` to see what is there".format(path),
            fields = {"path": path},
        )
    rows = [row for row in board.records(glob = _glob_literal(at)) if row["path"] == at]
    if not rows and found["degraded"] != None:
        # Board indexes a file it cannot read as a record, such as one whose
        # frontmatter does not parse, as a plain file, so the records view
        # has no row for it. Wherever it is, it is no prompt.
        _not_prompt(path, at, None, found["degraded"])
    if not rows or rows[0]["repo"] != "worktree":
        refuse(
            "prompts::prompt::outside_scope",
            "{} is not in the board's own tree, and prompts come only from there; copy the prompt into the board".format(path),
            fields = {"path": path},
        )
    row = rows[0]
    code = row["degraded"]
    if row["type"] != PROMPT or (code != None and code not in TREE_CODES) or not _in_prompts(at):
        _not_prompt(path, at, row["type"], code)
    record = row["body"]
    declared = record.get("inputs") or {}
    given = input.get("inputs") or {}
    _checked(declared, given)
    prose = found["prose"] or ""
    named = _named(prose)
    return {
        "path": path,
        "title": record["title"],
        "purpose": record["purpose"],
        "runs_in": _placed(input.get("runs_in") or record["runs_in"], given),
        "text": _render(prose, given),
        "blob": found["blob"],
        "unused_inputs": [name for name in sorted(declared.keys()) if name not in named],
    }

def list(input):
    prompts = []
    degraded = 0
    for row in board.records(glob = "*/prompts/*.md"):
        if row["repo"] != "worktree":
            continue
        code = row["degraded"]
        if code != None and code not in TREE_CODES:
            degraded += 1
            continue
        if row["type"] != PROMPT:
            continue
        record = row["body"]
        prompts.append({
            "path": row["path"],
            "title": record["title"],
            "purpose": record["purpose"],
            "runs_in": record["runs_in"],
            "inputs": record.get("inputs") or {},
        })
    prompts = sorted(prompts, key = lambda prompt: (prompt["title"], prompt["path"]))
    return {"prompts": prompts[:SHOWN], "total": len(prompts), "degraded": degraded}
