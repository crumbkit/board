# The repos that hold tasks: this board's own tree, `/`, and each notes repo
# it mounts, a mount whose root holds a `notes/repo/v1` record. The record
# says which GitHub repositories the repo's tasks are about, which routes a
# new task and chooses what `available` and `tree` read.

REPO = "notes/repo/v1"
TASK = "tasks/task/v3"
TASK_V2 = "tasks/task/v2"
TASKS = [TASK, TASK_V2]
MOUNT = "board/mount/v1"

LETTERS = "abcdefghijklmnopqrstuvwxyz0123456789-"

def logical(mount, stored):
    """A path a record stores, which names a record in its own board, as a
    path in this board."""
    return stored if mount in ("/", None) else mount + stored

def within(mount, path):
    """The path `path` of this board as a record in the board at `mount`
    stores it."""
    return path if mount in ("/", None) else path[len(mount):]

def notes():
    """Each notes repo by its root."""
    found = {}
    for row in board.records(type = REPO):
        if row["path"] == logical(row["board"], "/notes-repo"):
            found[row["board"]] = {
                "root": row["board"],
                "commit": row["repo"],
                "code": row["degraded"],
                "body": row["body"] if type(row["body"]) == "dict" else {},
                "blob": row["blob"],
            }
    return found

def pointers():
    """The row of each mount and link of this board and of the boards it
    mounts, by path. A link's `body` is an empty dict and a mount's None. A
    malformed one, which may be either, has no `type`."""
    return {row["path"]: row for row in board.records(type = MOUNT)}

def holder(found, path):
    """The root of the repo that holds `path`, `/` when no notes repo does."""
    best = "/"
    for at in found:
        if at != "/" and path.startswith(at + "/") and len(at) > len(best):
            best = at
    return best

def literal(path):
    """The GLOB that matches `path` alone."""
    return "".join(["[%s]" % c if c in "[*?" else c for c in path.elems()])

def root_of(path):
    """The root of the board that holds the file at `path`, or None when no
    file is there. The index knows it for a record; a file that is no record
    and a path through a link are looked up by the running Board."""
    for row in board.records(glob = literal(path)):
        if row["path"] == path and row["board"] != None:
            return row["board"]
    at = located(path)
    return at["root"] if at != None else None

def located(path):
    """Where Board reads the file at `path`, through any link or mount: the
    `root` of the board that holds it, the `clone` of that board, the
    `path` without links, and how many mounts lead there. None when no file
    is at `path`."""
    out, err = board.run(programs.get, path = path)
    report = json.decode(out["stdout"], default = {}) if err == None else {}
    for each in report.get("data", []):
        at = each["location"]
        file = "/" + at["path"]
        shown = file if at["display"].endswith(file) else file.removesuffix(".json")
        return {
            "root": at["display"].removesuffix(shown) or "/",
            "clone": at["repository"],
            "path": at["display"],
            "mounts": len(at["pointers"]),
        }
    for failure in report.get("failures", []):
        if failure["code"] in ("board::path::not_found", "board::record::not_a_record"):
            return None
        err = failure
    refuse(
        "tasks::path::not_located",
        "Board cannot say which repository holds %s: %s" % (path, err["message"] if err != None else out["stderr"]),
        "run `board get %s` to see why" % (board.quote(path) or "<path>"),
        fields = {"path": path, "code": err["code"] if err != None else None},
    )

def once(found):
    """The roots of `found`, each repo once. Two roots that read one clone
    are one repo reached through two mounts, such as one of this board and
    one of a board it mounts. The root that the fewest mounts lead to stands
    for it, since a put writes only through a mount of this board, then the
    shortest. Two mounts of one clone hold the same record unless it changed
    between their commits, so only roots with equal records are looked up.
    A root whose record has no blob, such as a symlink to nothing, stands
    alone, since Board cannot say which clone holds it."""
    alike = {}
    for at in found:
        blob = found[at]["blob"]
        alike.setdefault(blob if at != "/" and blob != None else at, []).append(at)
    kept = []
    for roots in alike.values():
        best = {}
        for at in roots:
            if len(roots) == 1:
                best[at] = (0, 0, at)
                continue
            where = located(logical(at, "/notes-repo"))
            rank = (where["mounts"], len(at), at)
            best[where["clone"]] = min(best.get(where["clone"], rank), rank)
        kept.extend([at for _, _, at in best.values()])
    return sorted(kept)

def github(remote):
    """The `owner/name` a GitHub remote names, in lower case: `owner/name`
    itself, a URL, or git's `user@github.com:` form, where ssh may name a
    host alias such as `github.com-work`. None for any other remote."""
    if remote == None:
        return None
    path = remote.strip().lower()
    scheme, found, rest = path.partition("://")
    if found:
        if scheme not in ("https", "http", "ssh", "git"):
            return None
        host, _, path = rest.partition("/")
        host = host.rpartition("@")[2]
    elif "@" in path.partition("/")[0]:
        host, _, path = path.partition("@")[2].partition(":")
        scheme = "ssh"
    else:
        host = "github.com"
    if host != "github.com" and not (scheme in ("ssh", "git") and host.startswith("github.com-")):
        return None
    owner, _, name = path.removesuffix("/").partition("/")
    name = name.removesuffix(".git") or name
    spelt = all([c in LETTERS for c in owner.elems()]) and all([c in LETTERS + "._" for c in name.elems()])
    return owner + "/" + name if owner and name and spelt else None

def covers(repo, remote):
    """Whether the notes repo `repo` covers the GitHub repository
    `remote`, an `owner/name` in lower case, as itself or as `owner/*`."""
    if remote == None:
        return False
    each = [pattern.lower() for pattern in repo["body"].get("covers", [])]
    return remote in each or remote.partition("/")[0] + "/*" in each

def personal(repo):
    return repo["body"].get("personal") == True

def routed(found):
    """The repos of `found`, each once, refused when the record of one
    cannot be read, since no call can then route by remote."""
    kept = [found[at] for at in once(found)]
    for repo in kept:
        if repo["code"] != None:
            refuse_invalid(repo["root"], repo["code"])
    return kept

def unparsed(found):
    """Refuses when the notes-repo.json of this board, or of a mount it can
    read, does not parse or is a link or symbolic link to nothing, where
    `found` holds the notes repos `notes` gives. The index holds no record
    for any of them, so `notes` leaves the repo out, although it may cover
    the remote a call routes by. A mount Board cannot read is left to
    `unread`."""
    rows = pointers()
    roots = ["/"] + sorted([
        path
        for path, row in rows.items()
        if row["type"] != None and row["body"] == None and row["degraded"] == None
    ])
    for at in roots:
        if at in found:
            continue
        path = logical(at, "/notes-repo")

        # `board.get` ends the call at a Board link to nothing, and at a
        # symbolic link to nothing unless asked with `dangling`.
        through = rows.get(path)
        if through != None:
            if through["degraded"] != None:
                refuse_invalid(at, through["degraded"])
            continue
        held = board.get(path, dangling = True)
        if held != None and held["type"] == None:
            refuse_invalid(at, held["degraded"])

def refuse_invalid(at, code):
    path = logical(at, "/notes-repo")
    clone = "the board" if at == "/" else "the clone mounted at %s" % at
    refuse(
        "tasks::repo::invalid_record",
        "%s is not a valid %s record (%s), so no call can route by remote" % (path, REPO, code),
        "run `board -C <%s> plugin enable tasks` so it holds the schema, fix the record, then `board mount update %s`" % (clone, board.quote(at) or "<mount>"),
        fields = {"path": path, "code": code},
    )
