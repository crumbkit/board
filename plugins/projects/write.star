# What `new` and `edit` check before they write a project: its name is
# free, its parent is a project of this board's own tree that is not under
# it, its repositories are repository records, its root tasks are this
# board's v3 tasks without a parent that no other project lists, and a
# reason comes with paused and dropped alone.

load("read.star", "TASK", "lineage")

REPOSITORY = "board/repo/v2"

def project_path(name):
    return "/projects/%s.md" % name

def free(name):
    """Refuses `name` when this board holds a project file of that name or
    a JSON record at `/projects/<name>`. The code cannot see a pointer
    there: `board.get` follows it, giving None for a folder it mounts and
    refusing with Board's own code when its target is missing."""
    path = None
    for held in [project_path(name), "/projects/%s" % name]:
        if path == None and board.get(held) != None:
            path = held
    if path != None:
        refuse(
            "projects::name::taken",
            "the project name %s is taken: %s is already there" % (name, path),
            "choose another name, or look at it with `board get %s`" % (board.quote(path) or "<path>"),
            fields = {"name": name, "path": path},
        )

def parent(found, given, within):
    """`given`, a project's record path with or without `.md`, as the record
    path of a project in this board's own tree; refused as
    `projects::parent::not_found` when no such project is there, and as
    `projects::parent::cycle` when it is `within` or lies under it."""
    path = (given[:-len(".md")] if given.endswith(".md") else given) + ".md"
    held = found["projects"].get(path)
    if held == None or held["board"] != "/":
        refuse(
            "projects::parent::not_found",
            "%s is not a project in this board's own tree" % given,
            "run `board projects list` for the projects there are",
            fields = {"parent": given},
        )
    if within != None:
        ancestors, _ = lineage(found["projects"], path)
        if path == within or within in ancestors:
            refuse(
                "projects::parent::cycle",
                "%s is %s or a project under it, so it cannot be its parent" % (path, within),
                fields = {"parent": path, "path": within},
            )
    return path

def own(path):
    """The record at `path` in this board's own tree, or None."""
    for row in board.records(glob = path):
        if row["path"] == path and row["repo"] == "worktree":
            return row
    return None

def repositories(paths):
    """Refuses each of `paths` that is not a repository record in this
    board's own tree."""
    for path in paths:
        row = own(path)
        kind = row["type"] if row != None else None
        if kind != REPOSITORY:
            refuse(
                "projects::repository::wrong_type",
                "%s is not a %s record in this board's own tree; it is %s" % (path, REPOSITORY, kind or "no record"),
                "name a record under /repositories/, such as /repositories/crumbkit/board",
                fields = {"path": path},
            )

def root_tasks(found, paths, owner):
    """Refuses each of `paths` that is not a root task a project can list: a
    v3 task in this board's own tree with no `parent`, which no project of
    this board but `owner` lists."""
    for path in paths:
        row = own(path)
        why = None
        if row == None:
            why = "it is no record in this board's own tree"
        elif row["type"] != TASK:
            why = "it is %s, not %s" % (row["type"] or "no record", TASK)
        elif type(row["body"]) == "dict" and "parent" in row["body"]:
            why = "it has a parent, so it is not the root of a tree"
        else:
            for held in found["projects"].values():
                if held["board"] == "/" and held["path"] != owner and path in held["body"].get("tasks", []):
                    why = "%s already lists it" % held["path"]
                    break
        if why != None:
            refuse(
                "projects::task::unfit",
                "%s cannot be a root task of this project: %s" % (path, why),
                "name a tasks/task/v3 task in this board's own tree with no parent that no other project lists",
                fields = {"path": path, "why": why},
            )

def reason(status, given):
    """The reason a project with `status` keeps: `given`, which paused and
    dropped require and the others refuse, as `projects::status::reason`."""
    needs = status in ["paused", "dropped"]
    if given != None and given.strip() == "":
        given = None
    if needs and given == None:
        refuse(
            "projects::status::reason",
            "a %s project needs a reason" % status,
            "give it with --reason, such as --status %s --reason '<why>'" % status,
            fields = {"status": status},
        )
    if not needs and given != None:
        refuse(
            "projects::status::reason",
            "a %s project takes no reason; only paused and dropped do" % status,
            "leave out --reason",
            fields = {"status": status},
        )
    return given
