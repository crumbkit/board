# What every capability reads: the projects of this board and the boards it
# mounts, each project's ancestors and realm, and a depth-first walk of a
# tree that `parent` links make.

TYPE = "projects/project/v1"

# A project lists v3 root tasks only; the trees below them hold both formats.
TASK = "tasks/task/v3"
TASK_V2 = "tasks/task/v2"

STATUSES = ["active", "paused", "done", "dropped"]

# The keys a project's frontmatter may hold.
KEYS = ["$type", "title", "status", "reason", "parent", "repositories", "tasks"]

def logical(mount, stored):
    """A path a record stores, which names a record in its own board, as a
    logical path in this board."""
    if mount == "/" or mount == None:
        return stored
    return mount + stored

def name_of(row):
    """The slug of a project's file at `projects/<name>.md` in its board, or
    None for a file anywhere else."""
    mount = row["board"]
    if mount == None:
        return None
    rest = row["path"] if mount == "/" else row["path"][len(mount):]
    if not rest.startswith("/projects/") or not rest.endswith(".md"):
        return None
    name = rest[len("/projects/"):-len(".md")]
    if name == "" or "/" in name:
        return None
    return name

def strings(value):
    return type(value) == "list" and all([type(each) == "string" for each in value])

def readable(body):
    """Whether `body` is a project this plugin reads: its schema's fields
    alone, each of its type."""
    if type(body) != "dict":
        return False
    for key in body:
        if key not in KEYS:
            return False
    if type(body.get("title")) != "string" or body.get("status") not in STATUSES:
        return False
    for key in ["reason", "parent"]:
        if body.get(key) != None and type(body.get(key)) != "string":
            return False
    return all([strings(body.get(key, [])) for key in ["repositories", "tasks"]])

def projects(mount = None):
    """Every project by logical path, each record of the project type that
    cannot be listed with its code, and each project's children by path.
    When `mount` is given (such as `/` or `/repos/notes`), only projects whose
    board equals `mount` are returned."""
    held = {}
    unreadable = []
    rows = board.records(type = TYPE, under = mount) if mount != None and mount != "/" else board.records(type = TYPE)
    for row in rows:
        if mount != None and row["board"] != mount:
            continue
        code = row["degraded"]
        whole = code == None or code in TREE_CODES
        name = name_of(row)
        if whole and name != None and readable(row["body"]):
            body = row["body"]
            parent = body.get("parent")
            held[row["path"]] = {
                "path": row["path"],
                "name": name,
                "board": row["board"],
                "body": body,
                "parent": logical(row["board"], parent) if parent != None else None,
            }
        elif not whole:
            unreadable.append({"path": row["path"], "code": code})
        elif name == None:
            unreadable.append({"path": row["path"], "code": "projects::project::misplaced"})
        else:
            unreadable.append({"path": row["path"], "code": "projects::project::unreadable"})
    children = {}
    for path in sorted(held):
        parent = held[path]["parent"]
        if parent in held and parent != path:
            children.setdefault(parent, []).append(path)
    return {"projects": held, "unreadable": unreadable, "children": children}

def lineage(held, path):
    """The ancestors of the project at `path`, realm first, and its realm:
    the top of the chain, or the project itself when it names no parent
    that is a project. A loop of parents is cut at its first path, which is
    then the realm of every project in or under it."""
    chain = []
    at = held[path]["parent"]
    for _ in range(len(held) + 1):
        if at == None or at not in held:
            break
        if at == path or at in chain:
            looped = chain[chain.index(at):] if at in chain else chain + [path]
            return (reversed(chain), min(looped))
        chain.append(at)
        at = held[at]["parent"]
    chain = reversed(chain)
    return (chain, chain[0] if chain else path)

def find(found, path):
    """The project at `path`, or at `path` with `.md` added; refused as
    `projects::project::invalid` when Board cannot read it, else as
    `projects::project::not_found`."""
    candidates = [path, path + ".md"]
    for each in candidates:
        if each in found["projects"]:
            return found["projects"][each]
    for broken in found["unreadable"]:
        if broken["path"] in candidates:
            refuse(
                "projects::project::invalid",
                "%s is a project that Board cannot read: %s" % (broken["path"], broken["code"]),
                "run `board check %s` to see what is wrong" % (board.quote(broken["path"]) or "<path>"),
                fields = {"path": broken["path"], "code": broken["code"]},
            )
    refuse(
        "projects::project::not_found",
        "no project is at %s" % path,
        "run `board projects list` for the projects there are",
        fields = {"path": path},
    )

def walk(roots, children, seen):
    """Each path under each of `roots` depth first, as (path, depth, parent),
    each child in the order `children` gives, and none already in `seen`,
    which it fills."""
    out = []
    stack = [(root, 0, None) for root in reversed(roots)]
    pushes = len(stack)
    for path in children:
        pushes += len(children[path])
    for _ in range(pushes + 1):
        if not stack:
            break
        path, depth, parent = stack.pop()
        if path in seen:
            continue
        seen[path] = True
        out.append((path, depth, parent))
        for child in reversed(children.get(path, [])):
            if child not in seen:
                stack.append((child, depth + 1, path))
    return out

def ordered(found):
    """Every project as (path, depth): each realm by path, then its
    sub-projects depth first."""
    held = found["projects"]
    realms = sorted({lineage(held, path)[1]: True for path in held}.keys())
    seen = {}
    rows = [(path, depth) for path, depth, _ in walk(realms, found["children"], seen)]
    return rows + [(path, 0) for path in sorted(held) if path not in seen]
