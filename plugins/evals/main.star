# The evals plugin (plugins/evals/README.md): reads the evals this board and
# its mounted boards hold, and creates new `evals/eval/v1` records.

EVAL = "evals/eval/v1"

# The most evals a capability lists, and its default `limit`.
MOST = 100

# The statuses `open` leaves out.
CLOSED = ["concluded", "abandoned"]

def _text_or_none(value):
    """Whether `value` is a string or None, as an optional text field holds."""
    return value == None or type(value) == "string"

def _strings(value):
    """Whether `value` is a list of strings."""
    if type(value) != "list":
        return False
    for item in value:
        if type(item) != "string":
            return False
    return True

def _readable(body):
    """The eval `body` holds as `about` and `open` list it, or None when it
    is not one: a mounted board's own schema may admit what this plugin
    cannot list."""
    if type(body) != "dict":
        return None
    question = body.get("question")
    subjects = body.get("subjects")
    status = body.get("status")
    mounts = body.get("mounts")
    if type(question) != "string" or type(status) != "string":
        return None
    if not _strings(subjects) or len(subjects) == 0:
        return None
    if mounts != None and not _strings(mounts):
        return None
    for field in ["verdict", "decision", "informs"]:
        if not _text_or_none(body.get(field)):
            return None
    return body

def _repository_named(named, subject):
    """Whether the `owner/name` subject `named` is the repository `subject`
    names by its name alone, such as `clap` for `clap-rs/clap`. A board
    path never matches by its last part."""
    if named.startswith("/") or "/" in subject or "/" not in named:
        return False
    return named.split("/", 1)[1].lower() == subject

def _listed(limit, keep):
    """The readable evals `keep` admits, by path, at most `limit` of them.
    An eval Board marks degraded for anything but a reference is left out,
    as is one this plugin cannot read."""
    limit = int(limit)
    found = []
    for record in board.records(type = EVAL):
        degraded = record["degraded"]
        if degraded != None and degraded not in TREE_CODES:
            continue
        eval = _readable(record["body"])
        if eval == None or not keep(record["path"], eval):
            continue
        found.append({
            "path": record["path"],
            "question": eval["question"],
            "subjects": eval["subjects"],
            "status": eval["status"],
            "verdict": eval.get("verdict"),
            "decision": eval.get("decision"),
            "informs": eval.get("informs"),
        })
    return {
        "evals": found[:limit],
        "total": len(found),
        "truncated": len(found) > limit,
    }

def about(input):
    """The evals that name `subject`, ignoring case, or that name `mount`
    or live below it."""
    limit = input.get("limit", MOST)
    mount = input.get("mount")
    if mount != None:
        below = mount + "/"

        def at_mount(path, eval):
            return mount in (eval.get("mounts") or []) or path.startswith(below)

        return _listed(limit, at_mount)
    subject = input["subject"].lower()

    def names(path, eval):
        for named in eval["subjects"]:
            if named.lower() == subject or _repository_named(named, subject):
                return True
        return False

    return _listed(limit, names)

def open(input):
    """The evals not concluded or abandoned, a status this Board does not
    know included."""

    def unfinished(path, eval):
        return eval["status"] not in CLOSED

    return _listed(input.get("limit", MOST), unfinished)

def _slug(text):
    """A lowercase kebab-case slug derived from `text`, capped at 48 characters."""
    chars = "".join([c if ("a" <= c and c <= "z") or ("0" <= c and c <= "9") else " " for c in text.lower().elems()])
    return "-".join(chars.split())[:48].strip("-") or "eval"

def new(input):
    """Create a new `evals/eval/v1` record at `/evals/<slug>` or an explicit `path`."""
    name = input.get("name")
    explicit = input.get("path")
    if name != None and explicit != None:
        refuse(
            "evals::new::both_name_and_path",
            "cannot pass both name and path",
            "pass --name for /evals/<name> or --path for an explicit location, not both",
        )
    if explicit != None:
        if explicit == "/" or explicit.endswith("/") or explicit.endswith(".json") or explicit.endswith(".md"):
            refuse(
                "evals::new::bad_path",
                "%s is not a valid eval path" % explicit,
                "pass a logical path without .json, .md or a trailing / (such as /evals/my-eval)",
                fields = {"path": explicit},
            )
        path = explicit
    else:
        path = "/evals/" + (name or _slug(input["question"]))
    if board.get(path) != None:
        refuse("evals::new::exists", "a record is already at %s" % path, "pass --name or --path with another location", fields = {"path": path})
    status = input.get("status", "planned")
    rec = {
        "$type": EVAL,
        "question": input["question"],
        "subjects": input["subjects"],
        "status": status,
    }
    for key in ("mounts", "suites", "informs", "written_by"):
        if input.get(key):
            rec[key] = input[key]
    board.put(path, rec, expect = "none", strict = True)
    return {"path": path, "status": status, "subjects": input["subjects"]}
