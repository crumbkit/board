# The artifacts plugin (plugins/artifacts/README.md). One claude.ai artifact
# is an artifacts/artifact/v1 at /artifacts/<id>, where <id> is the last
# segment of its link, and each version the board saw is an
# artifacts/version/v1 at /artifacts/<id>/versions/<key>.

ARTIFACT = "artifacts/artifact/v1"
VERSION = "artifacts/version/v1"
DECISION = "plans/decision/v1"

# Where a version record sits under its artifact's path.
VERSIONS = "/versions/"

# The most artifacts the Artifact tool lists.
LIST_LIMIT = 200

# The codes of a record that Board reads whole although one of its
# references is broken, such as an artifact whose change was deleted.
TREE_CODES = [
    "board::ref::dangling",
    "board::ref::unreadable",
    "board::ref::wrong_type",
    "board::ref::through_mount",
]

# Each type's fields with the Starlark type of their values: the ones every
# record holds, then the ones a record may leave out.
ARTIFACT_FIELDS = (
    {"$type": "string", "url": "string", "account": "dict", "first_seen": "string", "state": "string"},
    {"$id": "string", "subject": "list", "shows": "string", "agreed_by": "string", "superseded_by": "string", "area": "list"},
)
VERSION_FIELDS = (
    {"$type": "string", "by": "dict", "at": "string"},
    {"$id": "string", "version": "string", "title": "string", "description": "string", "sha256": "string", "source": "string", "copy": "string"},
)

def readable(body, fields):
    """Whether `body` holds only `fields`, each of its type, and every one
    that is required. A state or copy that this Board does not know is
    read as written."""
    required, optional = fields
    if type(body) != "dict" or any([key not in body for key in required]):
        return False
    for key, value in body.items():
        if type(value) != (required.get(key) or optional.get(key)):
            return False
        if type(value) == "list" and any([type(each) != "string" for each in value]):
            return False
    return True

# Reading one record.

def get(path):
    """The record at `path`, or None when nothing or a folder is there. A
    file Board cannot read as a record is Board's refusal."""
    row = board.get(path)
    if row != None and row["degraded"] != None:
        refuse(
            "artifacts::board::refused",
            "`board get` refused with %s: %s holds no record Board can read" % (row["degraded"], path),
            "run `board check %s` to see what is wrong" % path,
            fields = {"code": row["degraded"], "path": path},
        )
    return row

def held(path):
    """The artifact at `path`, or None when nothing is there; refused as
    `artifacts::artifact::not_found` when anything else is."""
    row = get(path)
    if row == None:
        return None
    if row["type"] != ARTIFACT:
        not_found(path, "is not an artifacts/artifact/v1 record")
    if not readable(row["body"], ARTIFACT_FIELDS):
        not_found(path, "holds an artifact record this plugin cannot read")
    return row

def artifact(path):
    """The artifact at `path`, which must be there."""
    row = held(path)
    if row == None:
        not_found(path, "holds no record")
    return row

def not_found(path, what):
    refuse(
        "artifacts::artifact::not_found",
        "%s %s; run `board --personal artifacts list` for the artifacts' paths" % (path, what),
        fields = {"path": path},
    )

# Reading every record.

def scan(kind, fields):
    """Each record of the type `kind` that can be read, and how many cannot:
    those Board marks degraded for more than a broken reference, and those
    that do not hold `fields`."""
    rows = board.records(type = kind)
    read = [
        row
        for row in rows
        if (row["degraded"] == None or row["degraded"] in TREE_CODES) and readable(row["body"], fields)
    ]
    return read, len(rows) - len(read)

def here(mount, stored):
    """The path `stored`, which a record names from the root of the board
    mounted at `mount`, as a path in this board."""
    return stored if mount == "/" or mount == None else mount + stored

def resolves(row, subject):
    """Whether the artifact `row` names `subject` and Board resolves it."""
    for index, stored in enumerate(row["body"].get("subject", [])):
        if here(row["board"], stored) != subject:
            continue
        if row["degraded"] == None:
            return True
        for out in board.refs(row["path"])["from"]:
            if out["pointer"] == "/subject/%d" % index:
                return out["resolves"]
    return False

def there(rows, subject):
    """Whether `subject` holds something. `board.refs` ends the call when it
    does not, and `board.get` gives None for a folder too, so a folder is
    known only by an artifact that names it."""
    return any([resolves(row, subject) for row in rows]) or board.get(subject) != None

def about(rows, subject):
    """The artifacts of `rows` whose subject names `subject` or reaches it,
    such as through a link. One that names a subject which holds nothing any
    more is kept."""
    reaching = {}
    if there(rows, subject):
        for incoming in board.refs(subject)["to"]:
            if any([pointer.startswith("/subject/") for pointer in incoming["pointers"]]):
                reaching[incoming["path"]] = True
    return [row for row in rows if row["path"] in reaching or subject in row["body"].get("subject", [])]

# The capabilities.

def list(input):
    rows, unreadable = scan(ARTIFACT, ARTIFACT_FIELDS)
    seen, unread = scan(VERSION, VERSION_FIELDS)
    versions = {}
    for row in seen:
        if VERSIONS in row["path"]:
            versions.setdefault(row["path"].rsplit(VERSIONS, 1)[0], []).append(row)
        else:
            unread += 1
    if input.get("subject") != None:
        rows = about(rows, input["subject"])
    found = [entry(row, versions.get(row["path"], [])) for row in rows if matches(input, row["body"])]
    found = sorted(found, key = recency, reverse = True)
    limit = int(input.get("limit", 50))
    return {
        "artifacts": found[:limit],
        "total": len(found),
        "truncated": len(found) > limit,
        "unreadable": unreadable + unread,
    }

def matches(input, body):
    """Whether an artifact passes every filter but `subject`."""
    if input.get("account") != None and body["account"].get("person") != input["account"]:
        return False
    if input.get("state") != None and body["state"] != input["state"]:
        return False
    if input.get("area") != None and input["area"] not in body.get("area", []):
        return False
    return not input.get("unfiled", False) or not body.get("subject") or body.get("shows") == None

def entry(row, versions):
    """One artifact as `list` gives it, with its versions newest first, a
    tie going to the path that sorts last."""
    body = row["body"]
    return {
        "path": row["path"],
        "url": body["url"],
        "account": body["account"],
        "first_seen": body["first_seen"],
        "subject": body.get("subject", []),
        "shows": body.get("shows"),
        "state": body["state"],
        "agreed_by": body.get("agreed_by"),
        "superseded_by": body.get("superseded_by"),
        "area": body.get("area", []),
        "versions": [
            {"path": each["path"], "version": each["body"].get("version"), "title": each["body"].get("title"), "at": each["body"]["at"]}
            for each in sorted(versions, key = lambda each: (each["body"]["at"], each["path"]), reverse = True)
        ],
    }

def recency(entry):
    """When the artifact last changed in the board: its newest version, or
    when it was first seen, then its path. Times compare as text, which
    orders the UTC times the mod and `import` write."""
    versions = entry["versions"]
    return (versions[0]["at"] if versions else entry["first_seen"], entry["path"])

def path_of(url):
    return "/artifacts/" + url.split("/")[-1]

def draft(url, account, first_seen):
    """A new artifact, published by the claude.ai account `account`."""
    return {"$type": ARTIFACT, "url": url, "account": {"person": account}, "first_seen": first_seen, "state": "draft"}

def import_(input):
    account = input["account"]
    listing = input["listing"]
    now = board.clock()["now"]
    written = []
    for row in listing["artifacts"]:
        path = path_of(row["url"])

        # A path that holds anything is left as it is, such as a folder of
        # versions whose artifact record is gone.
        if board.get(path) != None or board.records(under = path):
            continue
        board.put(path, draft(row["url"], account, row.get("updatedAt") or now), expect = "none")
        written.append(path)
    return {
        "written": written,
        "known": len(listing["artifacts"]) - len(written),
        "truncated": truncated(account, listing),
    }

def truncated(account, listing):
    """What a listing that says it is truncated left out, or None for a
    whole listing."""
    if not listing.get("truncated"):
        return None
    listed = len(listing["artifacts"])
    total = listing.get("total")
    total = int(total) if total != None else None
    of = "of %d " % total if total != None else ""
    return {
        "listed": listed,
        "total": total,
        "message": "the listing holds the %d most recently updated %sartifacts of %s, and the Artifact tool lists no more than %d, so the rest are not imported; a regular sync catches each one when it is updated" % (listed, of, account, LIST_LIMIT),
    }

def record(input):
    path = path_of(input["url"])
    subject = input.get("subject", [])
    row = held(path)
    created = row == None
    body = draft(input["url"], input["account"], board.clock()["now"]) if created else dict(row["body"])
    filed = bool(subject) and not body.get("subject")
    if filed:
        body["subject"] = subject
    if created or filed:
        board.put(path, body, expect = "none" if created else row["blob"])
    return {
        "path": path,
        "created": created,
        "subject": body.get("subject", []),
        "shows": body.get("shows"),
        "state": body["state"],
        "may_replace": replaced(path, subject) if created and subject else [],
    }

def replaced(path, subject):
    """The other artifacts in `shown` or `agreed` whose subject reaches one
    of `subject`, by path. A subject that Board refuses to read, such as one
    in a mount this machine has no clone of, shares none. A refusal of
    `board.refs` would end this call and lose the new record, so `list`,
    whose refusal comes back as an error, reads each subject first."""
    rows, _ = scan(ARTIFACT, ARTIFACT_FIELDS)
    sharing = {}
    for work in subject:
        _, refused = board.call("artifacts.list", {"subject": work, "limit": 1})
        if refused == None:
            sharing.update({row["path"]: row["body"]["state"] for row in about(rows, work)})
    return sorted([each for each, state in sharing.items() if each != path and state in ["shown", "agreed"]])

def set(input):
    path = input["path"]
    if all([input.get(key) == None for key in ["subject", "shows", "area", "state", "supersedes"]]):
        refuse(
            "artifacts::set::nothing",
            "set was given nothing to change on %s; pass --subject, --shows, --area, --state or --supersedes" % path,
            fields = {"path": path},
        )
    old = input.get("supersedes")
    if old == path:
        refuse(
            "artifacts::set::supersedes_itself",
            "--supersedes names %s, the artifact being set; pass the path of the older artifact that %s replaces" % (path, path),
            fields = {"path": path},
        )
    row = artifact(path)
    body = dict(row["body"])
    if input.get("state") != None:
        # A state this Board does not know is not known to be settled.
        if body["state"] in ["agreed", "superseded"]:
            refuse(
                "artifacts::state::settled",
                "%s is %s, and set gives only draft or shown to an artifact that is neither; publish a new artifact and pass its path with --supersedes %s" % (path, body["state"], path),
                fields = {"path": path, "state": body["state"]},
            )
        body["state"] = input["state"]
    for key in ["subject", "area"]:
        if input.get(key) != None and input[key] not in body.get(key, []):
            body[key] = body.get(key, []) + [input[key]]
    if input.get("shows") != None:
        body["shows"] = input["shows"]
    board.put(path, body, expect = row["blob"])
    if old != None:
        replaced = artifact(old)
        board.put(old, dict(replaced["body"], state = "superseded", superseded_by = path), expect = replaced["blob"])
    return {
        "path": path,
        "subject": body.get("subject", []),
        "shows": body.get("shows"),
        "state": body["state"],
        "area": body.get("area", []),
        "superseded": old,
    }

def agree(input):
    path = input["path"]
    decision = input["decision"]
    row = artifact(path)
    if row["body"]["state"] == "superseded":
        refuse(
            "artifacts::state::settled",
            "%s is superseded, so it cannot be agreed; agree the artifact that replaced it, %s" % (path, row["body"].get("superseded_by") or "which its record does not name"),
            fields = {"path": path, "state": "superseded"},
        )
    accepted = get(decision)
    if accepted == None or accepted["type"] != DECISION:
        refuse(
            "artifacts::agree::no_decision",
            "%s %s; pass the path of the plans/decision/v1 that accepts the artifact" % (decision, "holds no record" if accepted == None else "is not a plans/decision/v1 record"),
            fields = {"decision": decision},
        )
    board.put(path, dict(row["body"], state = "agreed", agreed_by = decision), expect = row["blob"])
    return {"path": path, "state": "agreed", "agreed_by": decision}
