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

# The codes of a record that Board reads whole although one of its
# references is broken, such as a handoff whose subject was deleted.
TREE_CODES = [
    "board::ref::dangling",
    "board::ref::unreadable",
    "board::ref::wrong_type",
    "board::ref::through_mount",
]

# The order a record's fields are written in; any other field follows.
ORDER = ["$type", "title", "kind", "subject", "role", "by", "written", "status", "superseded_by"]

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
    subject = spelled(subject)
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

def base(subject):
    """`subject` without the extension of a file, which a record and the
    folder beside it share, so both spellings are one subject; "" for the
    board's root."""
    at = subject.rstrip("/")
    for extension in [".md", ".json"]:
        if at.endswith(extension):
            return at[:-len(extension)]
    return at

def spelled(subject):
    """The spelling of `subject` that has a file, else the one a folder or a
    mount point has: `/projects/garden` is /projects/garden.md when that
    file is there, whether or not a folder is beside it, and a path whose
    file is not there is the path without its extension."""
    given = subject.rstrip("/")
    at = base(given)
    if at == "":
        return "/"
    for path in [given, at, at + ".md"]:
        if board.get(path) != None:
            return path
    return at

def folder(subject):
    """The folder in the writer's board that holds records about
    `subject`, ending in `/`."""
    return "/handoffs%s/" % base(subject)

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

def here(mount, stored):
    """The path `stored`, which a record names from the root of the board
    mounted at `mount`, as a path in this board."""
    if mount == "/" or mount == None:
        return stored
    return mount + stored.rstrip("/")

def scan():
    """Every handoff/doc/v2 record in the board and its mounts: `rows`, as
    `list` gives them, `broken`, the path of each row with a reference that
    does not resolve, `unreadable`, each record Board cannot read whole
    with Board's code, and `claims`, what each unreadable record that does
    not say it is superseded says it is about."""
    rows = []
    broken = {}
    unreadable = []
    claims = []
    for held in board.records(type = TYPE):
        code = held["degraded"]
        if code != None and code not in TREE_CODES:
            unreadable.append({"path": held["path"], "code": code})
            body = held["body"] or {}
            if type(body.get("subject")) == "string" and body.get("status") != "superseded":
                claims.append(struct(path = held["path"], code = code, kind = body.get("kind"), subject = here(held["board"], body["subject"])))
            continue
        if code != None:
            broken[held["path"]] = True
        body = held["body"]
        rows.append({
            "path": held["path"],
            "kind": body["kind"],
            "subject": here(held["board"], body["subject"]),
            "role": body.get("role"),
            "title": body["title"],
            "written": body["written"],
            "status": body["status"],
            "superseded_by": [here(held["board"], path) for path in body.get("superseded_by", [])],
        })
    return struct(rows = rows, broken = broken, unreadable = unreadable, claims = claims)

def unreachable(named, broken):
    """Whether the subject that the rows `named` name is in a mount Board
    cannot read, as when the clone is absent or lacks the pinned commit."""
    asked = {row["subject"]: path for path, row in named.items() if path in broken}
    for path in asked.values():
        for out in board.refs(path)["from"]:
            if out["pointer"] == "/subject" and out["code"] == "board::ref::unreadable":
                return True
    return False

def about(scanned, subject):
    """The rows about `subject`: those that name it in either spelling, and
    those whose `subject` resolves to it another way, such as through
    another mount of its board. A subject that is gone, or in a mount Board
    cannot read, keeps the rows that name it; one that no row names and
    Board cannot resolve is Board's refusal."""
    named = {row["path"]: row for row in scanned.rows if base(row["subject"]) == base(subject)}
    if unreachable(named, scanned.broken):
        return named.values()

    # `board.refs` refuses a path that names nothing, so it is asked only
    # for paths that resolve, unless no row names the subject.
    at = spelled(subject)
    resolving = {row["subject"]: True for path, row in named.items() if path not in scanned.broken}
    if not named or board.get(at) != None:
        resolving[at] = True
    reached = {}
    for path in resolving:
        for incoming in board.refs(path)["to"]:
            if "/subject" in incoming["pointers"]:
                reached[incoming["path"]] = True
    return [row for row in scanned.rows if row["path"] in named or row["path"] in reached]

def chosen(scanned, input, current_only):
    """The rows `input` selects, newest first by `written` and then by
    path."""
    subject = input.get("subject")
    rows = []
    for row in scanned.rows if subject == None else about(scanned, subject):
        if current_only and row["status"] != "current":
            continue
        if any([input.get(key) != None and row[key] != input[key] for key in ["kind", "role"]]):
            continue
        rows.append(row)

    # Without its Z, a time sorts before the same second with a fraction.
    return sorted(rows, key = lambda row: (row["written"].rstrip("Z"), row["path"]), reverse = True)

def list(input):
    scanned = scan()
    rows = chosen(scanned, input, not input.get("all", False))
    rows = sorted(rows, key = lambda row: (row["subject"], row["kind"], row["role"] or ""))
    return {"records": rows, "unreadable": scanned.unreadable}

def show(input):
    subject = input["subject"]
    kind = input.get("kind") or "handoff"
    role = input.get("role")
    scanned = scan()
    current = chosen(scanned, {"subject": subject, "kind": kind}, True)
    found = [row for row in current if row["role"] == role]
    kind_flag = "" if kind == "handoff" else " --kind=" + (board.quote(kind) or "<kind>")
    shown = board.quote(subject) or "<subject>"
    if not found:
        invalid = [claim for claim in scanned.claims if base(claim.subject) == base(subject) and claim.kind in [None, kind]]
        but = ""
        check = ""
        if invalid:
            but = "; Board cannot read %s, which names it" % " or ".join(["%s (%s)" % (claim.path, claim.code) for claim in invalid])
            check = "%s to see what to fix, or " % " and ".join(["`board check %s`" % (board.quote(claim.path) or "<path>") for claim in invalid])
        roles = sorted({row["role"]: True for row in current if row["role"] != None}.keys())
        if role == None and roles:
            refuse(
                "handoff::show::none",
                "no current %s record for %s has no role; the roles %s hold one%s" % (kind, subject, ", ".join(roles), but),
                "run `board call handoff.show --subject %s%s` again with %s" % (shown, kind_flag, " or ".join(["`--role=%s`" % (board.quote(r) or "<role>") for r in roles])),
                fields = {"subject": subject, "kind": kind, "roles": roles, "unreadable": scanned.unreadable},
            )
        role_flag = "" if role == None else " --role=" + (board.quote(role) or "<role>")
        refuse(
            "handoff::show::none",
            "no current %s record has the subject %s%s%s" % (kind, subject, "" if role == None else " and the role " + role, but),
            "run %s`board call handoff.list --subject %s%s%s --all` to see every record" % (check, shown, kind_flag, role_flag),
            fields = {"subject": subject, "kind": kind, "unreadable": scanned.unreadable},
        )
    newest = found[0]
    held = board.get(newest["path"])
    return {
        "path": newest["path"],
        "title": newest["title"],
        "kind": kind,
        "subject": newest["subject"],
        "role": newest["role"],
        "by": held["body"]["by"],
        "written": newest["written"],
        "body": held["prose"] or "",
        "also_current": [row["path"] for row in found[1:]],
        "unreadable": scanned.unreadable,
    }
