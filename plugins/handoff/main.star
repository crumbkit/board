# The handoff plugin (plugins/handoff/README.md). A handoff, research
# report, retro or role state is a Markdown file whose frontmatter is a
# handoff/doc/v2. It lies in the writer's board at
# /handoffs<subject>/<UTC time>-<slug>.md and is found through its
# subject. A record is current until a write names it with --supersedes;
# several current records for one subject are normal.

TYPE = "handoff/doc/v2"

# The most bytes a handoff holds before the write warns, as the lead
# handoff budget rule sets it.
BUDGET = 8000
BUDGET_RULE = "/rules/handoff/lead-handoff-budget"

# The most characters of a title a file name keeps.
SLUG_CHARS = 60

# The order a record's fields are written in; any other field follows.
ORDER = ["$id", "$type", "title", "kind", "subject", "role", "by", "written", "status", "superseded_by"]

SMALLEST = "board call handoff.write --kind handoff --subject /projects/<project> --title '<title>' --body '<what the next session needs>'"

def write(input):
    kind = input.get("kind")
    subject = input.get("subject")
    title = input.get("title")
    if title != None and title.strip() == "":
        title = None
    missing = [name for name, value in [("kind", kind), ("subject", subject), ("title", title)] if value == None]
    if missing:
        refuse(
            "handoff::write::incomplete",
            "a record needs a kind, a subject and a title, and this write gives no %s" % ", no ".join(missing),
            "the smallest write is `%s`" % SMALLEST,
            fields = {"missing": missing},
        )
    role = input.get("role")
    if kind == "role-state" and role == None:
        refuse(
            "handoff::write::no_role",
            "a role-state record holds one role's state, and this write names no role",
            "add --role lead, orchestrator, asker, assistant or worker",
        )
    body = input.get("body") or ""
    if opens_with_frontmatter(body):
        refuse(
            "handoff::write::body_frontmatter",
            "the body opens with a `---` line, which would read as frontmatter; the plugin writes the frontmatter itself",
            "give the title, kind, subject and role as flags, and start the body with its first heading or line",
        )

    # Board refuses a subject it cannot resolve, and nothing is written.
    board.refs(subject)

    named = superseding(input.get("supersedes", []))
    warnings = []
    by = writer(input, warnings)
    written = board.clock()["now"]
    path = free_path(folder(subject), written, title)
    front = {"$type": TYPE, "title": title, "kind": kind, "subject": subject, "by": by, "written": written, "status": "current"}
    if role != None:
        front["role"] = role
    text = render(front, body)
    size = utf8_bytes(text)
    if kind == "handoff" and size > BUDGET:
        warnings.append(
            "handoff::write::over_budget: the handoff holds %d bytes, more than the %d that %s allows; rewrite it as current state" % (size, BUDGET, BUDGET_RULE),
        )
    board.put(path, text = text, expect = "none")
    for held in named:
        board.put(held["path"], text = superseded(held, path), expect = held["blob"])
    return {"path": path, "superseded": [held["path"] for held in named], "warnings": warnings}

def opens_with_frontmatter(body):
    return body.split("\n")[0].rstrip("\r") == "---"

def superseding(paths):
    """Each record `paths` names, read now, once each; refused as
    `handoff::supersedes::not_a_record` when one is not a handoff/doc/v2."""
    named = []
    seen = {}
    for path in paths:
        if path in seen:
            continue
        seen[path] = True
        held = board.get(path)
        if held == None or held["type"] != TYPE:
            refuse(
                "handoff::supersedes::not_a_record",
                "%s is not a %s record, so this write cannot supersede it" % (path, TYPE),
                "name a record that `board call handoff.list --all` lists, or leave out --supersedes",
                fields = {"supersedes": path},
            )
        named.append(held)
    return named

def superseded(held, path):
    """The text of `held` marked superseded by `path`, which joins the end of
    its `superseded_by`; its body stays byte for byte."""
    front = dict(held["body"])
    # A copy: the capability `list` below shadows the builtin.
    after = [] + (front.get("superseded_by") or [])
    if path not in after:
        after.append(path)
    front["status"] = "superseded"
    front["superseded_by"] = after
    return render(front, held["prose"] or "")

def render(front, body):
    """The Markdown file: one `key: <JSON>` line per field, in ORDER and
    then key order, then `body` as given."""
    keys = [key for key in ORDER if key in front] + sorted([key for key in front if key not in ORDER])
    lines = ["---"] + ["%s: %s" % (key, json.encode(front[key])) for key in keys] + ["---", ""]
    return "\n".join(lines) + body

def writer(input, warnings):
    """Who writes the record: what the flags name, else the session the
    environment names, else an unknown agent with a warning."""
    by = {}
    for key in ["session", "program", "person", "agent"]:
        if input.get(key) != None:
            by[key] = input[key]
    if "session" not in by:
        session = board.context()["session"]
        if session != None:
            by["session"] = session
    if not by:
        warnings.append(
            "handoff::write::no_author: no session, program, person or agent names the writer, so `by` records an unknown agent; set BOARD_SESSION or pass --session",
        )
        by["agent"] = "unknown"
    return by

def folder(subject):
    """The folder in the writer's board that holds records about
    `subject`, ending in `/`: /handoffs and the subject, a file named
    without its extension."""
    base = subject.rstrip("/")
    for extension in [".md", ".json"]:
        if base.endswith(extension):
            base = base[:-len(extension)]
    return "/handoffs%s/" % base

def free_path(at, written, title):
    """The path in `at` of a record titled `title` written at `written`,
    `<UTC time>-<slug>.md`, or with -2, -3 and so on after the slug when a
    record already holds it. The put expects none there, so a write that
    takes the path first makes this one's put stale."""
    stem = at + written.replace("-", "").replace(":", "") + "-" + slug(title)
    path = stem + ".md"
    suffix = 2
    for _ in range(1000):
        if board.get(path) == None:
            return path
        path = "%s-%d.md" % (stem, suffix)
        suffix += 1
    return path

def slug(title):
    """`title` in lowercase ASCII letters and digits joined by `-`, at most
    SLUG_CHARS characters; `untitled` when nothing is left."""
    out = ""
    for c in title.elems():
        lower = c.lower()
        if (lower >= "a" and lower <= "z" and len(lower) == 1) or (c >= "0" and c <= "9"):
            out += lower
        elif out and not out.endswith("-"):
            out += "-"
    out = out[:SLUG_CHARS].strip("-")
    return out or "untitled"

def utf8_bytes(text):
    """The bytes `text` takes as UTF-8."""
    size = 0
    for point in text.codepoints():
        if point < 0x80:
            size += 1
        elif point < 0x800:
            size += 2
        elif point < 0x10000:
            size += 3
        else:
            size += 4
    return size

def records(subject):
    """Every handoff/doc/v2 record about `subject`, wherever it is stored,
    or every one in the board and its mounts when `subject` is None, each
    as `board.records` gives it."""
    if subject == None:
        return board.records(type = TYPE)
    found = []
    for named in board.refs(subject)["to"]:
        if "/subject" not in named["pointers"]:
            continue
        held = board.get(named["path"])
        if held != None and held["type"] == TYPE:
            found.append(held)
    return found

def chosen(input, current_only):
    """The records `input` selects, newest first by `written` and then by
    path."""
    kind = input.get("kind")
    role = input.get("role")
    rows = []
    for held in records(input.get("subject")):
        body = held["body"]
        if type(body) != "dict":
            continue
        if current_only and body.get("status") != "current":
            continue
        if kind != None and body.get("kind") != kind:
            continue
        if role != None and body.get("role") != role:
            continue
        rows.append(held)
    return sorted(rows, key = lambda held: (held["body"].get("written", ""), held["path"]), reverse = True)

def row(held):
    body = held["body"]
    return {
        "path": held["path"],
        "kind": body.get("kind"),
        "subject": body.get("subject"),
        "role": body.get("role"),
        "title": body.get("title"),
        "written": body.get("written"),
        "status": body.get("status"),
        "superseded_by": body.get("superseded_by") or [],
    }

def list(input):
    rows = [row(held) for held in chosen(input, not input.get("all", False))]
    rows = sorted(rows, key = lambda r: (r["subject"], r["kind"], r["role"] or ""))
    return {"records": rows}

def show(input):
    subject = input["subject"]
    kind = input.get("kind") or "handoff"
    role = input.get("role")
    about = chosen({"subject": subject, "kind": kind}, True)
    found = [held for held in about if held["body"].get("role") == role]
    kind_flag = "" if kind == "handoff" else " --kind " + kind
    if not found:
        roles = sorted({held["body"]["role"]: True for held in about if held["body"].get("role") != None}.keys())
        if role == None and roles:
            refuse(
                "handoff::show::none",
                "no current %s record for %s has no role; the roles %s hold one" % (kind, subject, ", ".join(roles)),
                "run `board call handoff.show --subject %s%s` again with %s" % (subject, kind_flag, " or ".join(["--role " + r for r in roles])),
                fields = {"subject": subject, "kind": kind, "roles": roles},
            )
        role_flag = "" if role == None else " --role " + role
        refuse(
            "handoff::show::none",
            "no current %s record has the subject %s%s" % (kind, subject, "" if role == None else " and the role " + role),
            "run `board call handoff.list --subject %s%s%s --all` to see every record" % (subject, kind_flag, role_flag),
            fields = {"subject": subject, "kind": kind},
        )
    newest = found[0]
    body = newest["body"]
    return {
        "path": newest["path"],
        "title": body["title"],
        "kind": kind,
        "subject": body["subject"],
        "role": body.get("role"),
        "by": body.get("by"),
        "written": body["written"],
        "body": newest["prose"] or "",
        "also_current": [held["path"] for held in found[1:]],
    }
