# The mounts that Board cannot read, and the repos a call reads. Board reads
# a mount at the commit it names, in its clone on this computer. When another
# computer wrote a task and the board arrives before the notes do, the clone
# lacks that commit, and every task of the repo is missing until
# `tasks sync` fetches it.

load("repos.star", "covers", "github", "located", "logical", "notes", "once", "personal", "pointers")

# The codes of a mount whose clone lacks its commit, and of one without a
# clone.
BEHIND = "board::mount::commit_missing"
GONE = "board::mount::repo_missing"

# What the program `clones` prints for a clone that is a board and no notes
# repo.
BOARD = "board"

def unread(found):
    """Each mount that Board cannot read and that is a notes repo, or may be
    one, by path, where `found` holds the notes repos it can read: the
    `board` that holds the mount, its `code`, the `repo` it names, the
    `clone` there, and as `body` the notes-repo.json of the clone, None when
    this computer holds none to read. A clone without that file is no notes
    repo and is left out, unless it is a board that reads notes repos."""
    lost = {}
    for path, row in pointers().items():
        code = row["degraded"]
        if code == None or (row["body"] != None and row["type"] != None):
            continue
        pointer = (board.get(path) or {}).get("body") if code in (BEHIND, GONE) else None
        pointer = pointer if type(pointer) == "dict" else {}
        repo = (pointer.get("checkout") or pointer).get("repo")
        lost[path] = {"board": row["board"], "code": code, "repo": repo, "clone": None, "body": None}
    behind = [at for at, each in lost.items() if each["code"] == BEHIND and findable(each)]
    for at, (clone, held) in zip(behind, clones([lost[at]["repo"] for at in behind])):
        if clone == "":
            continue
        lost[at]["clone"] = clone
        if held != BOARD and held != "":
            lost[at]["body"] = json.decode(held, default = {})
        elif held == "" or not reads_notes(clone):
            lost.pop(at)
    return single(found, lost)

def findable(each):
    """Whether the program `clones` can find the repo a mount names, which a
    relative path names from the board that holds the mount."""
    repo = each["repo"]
    return type(repo) == "string" and "\n" not in repo and (repo[:1] in ("/", "~") or each["board"] == "/")

def clones(repos):
    """For each of `repos`, its clone and the notes-repo.json at its HEAD:
    two empty texts when git reads no commit there."""
    if not repos:
        return []
    out, _ = board.run(programs.clones, root = board.context()["root"], stdin = "".join([each + "\n" for each in repos]))
    lines = out["stdout"].split("\n") if out != None else []
    if len(lines) != 2 * len(repos) + 1:
        return [("", "")] * len(repos)
    return [(lines[2 * at], lines[2 * at + 1]) for at in range(len(repos))]

def reads_notes(clone):
    """Whether the board at `clone` reads a notes repo, or cannot say."""
    out, _ = board.run(programs.nested, clone = clone)
    report = json.decode(out["stdout"], default = None) if out != None else None
    return type(report) != "dict" or report.get("data") != []

def single(found, lost):
    """`lost` with each clone once, through the mount of the board nearest
    this one, and without a clone that another mount reads."""
    kept = {}
    for at in sorted(lost, key = lambda each: (len(lost[each]["board"] or each), each)):
        clone = lost[at]["clone"]
        if clone == None or clone not in kept:
            kept[clone or at] = at
    known = [at for at in kept.values() if lost[at]["body"] != None and lost[at]["board"] != "/"]
    read = [located(logical(at, "/notes-repo"))["clone"] for at in found if at != "/"] if known else []
    read = [clone for clone, _ in clones(read)]
    return {at: lost[at] for at in sorted(kept.values()) if at not in known or lost[at]["clone"] not in read}

def help(at, each):
    """The command that makes the mount `at` readable."""
    inside = each["board"] not in ("/", None)
    quoted = board.quote(at) or "<mount>"
    where = " in the board mounted at %s" % each["board"] if inside else ""
    if each["body"] != None:
        return "run `board tasks sync%s`%s, which fetches the commit that the mount names" % ("" if inside else " --repo " + quoted, where)
    if each["clone"] != None:
        return "run `board sync` in its clone %s, which fetches the commit that the mount names" % each["clone"]
    if each["code"] == GONE:
        mount = at[len(each["board"]):] if inside else at
        return "clone its repository to %s and run `board tasks sync`%s, or remove the mount with `board rm %s`%s" % (each["repo"], where, board.quote(mount) or "<mount>", where)
    return "run `board check %s` to see what is wrong" % quoted

def suits(repo, remote):
    """Whether a listing for the caller's `remote` reads `repo`: every repo
    without a remote, else the personal one, one that covers it, and one
    whose record cannot be read and so may cover it."""
    if remote == None or repo["body"] == None or repo.get("invalid"):
        return True
    return personal(repo) or covers(repo, github(remote))

def missing(found, name, remote):
    """What a listing of the repos `scope` gives says of those it cannot
    read."""
    if name != None:
        return []
    lost = unread(found)
    remote = (remote or board.context()["remote"]) if lost else None
    return said({at: each for at, each in lost.items() if suits(each, remote)})

def said(lost):
    return [{"repo": at, "code": each["code"], "help": help(at, each)} for at, each in lost.items()]

def refuse_unread(at, each):
    refuse(
        "tasks::repo::unreadable",
        "Board cannot read the repo mounted at %s (%s)" % (at, each["code"]),
        help(at, each),
        fields = {"repo": at, "code": each["code"]},
    )

def readable(found, path):
    """Refuses `path` when a mount that Board cannot read holds it."""
    for at, each in unread(found).items():
        if path == at or path.startswith(at + "/"):
            refuse_unread(at, each)

def named(found, name):
    """The root `name` gives, refused when no repo is there."""
    at = name.rstrip("/") or "/"
    roots = ["/"] + sorted([each for each in found if each != "/"])
    if at not in roots:
        readable(found, at)
        refuse(
            "tasks::repo::not_found",
            "no repo is at %s (repos: %s)" % (name, ", ".join(roots)),
            "name this board's own tree, /, or another repo listed, with --repo",
            fields = {"repos": roots},
        )
    return at

def listed(scanned):
    """The notes repos by root, as `notes` gives them, and each mounted
    repo among the tasks of `scanned` whose notes-repo.json does not parse
    or is a symbolic link to nothing, which the index holds as no record."""
    found = notes()
    boards = {row["board"]: True for row in scanned.rows.values()}
    for at in boards:
        if at in found or at in ("/", None):
            continue

        # `board.get` ends the call at a Board link to nothing, and at a
        # symbolic link to nothing unless asked with `dangling`.
        through = scanned.pointers.get(at + "/notes-repo")
        if through != None and through["degraded"] != None:
            continue
        held = board.get(at + "/notes-repo", dangling = True)
        if held != None and held["type"] == None:
            found[at] = {"root": at, "code": held["degraded"], "body": {}, "blob": held["blob"]}
    return found

def scope(found, name, remote):
    """The roots to read, `/` first: the repo `name`; else each that `suits`
    the remote given, or the caller's."""
    if name != None:
        return [named(found, name)]
    remote = remote or board.context()["remote"]
    return ["/"] + [
        at
        for at in once(found)
        if at != "/" and suits(dict(found[at], invalid = found[at]["code"] != None), remote)
    ]
