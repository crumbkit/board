# The records a task belongs to, its `context`, and which tasks belong to one
# of them. A task stores the path of a record in its own repo, and for a
# record outside it the path of a foreign ref there, a `/foreign/<slug>`
# record that Board makes.

load("repos.star", "logical")

PROJECT = "projects/project/v1"
FOREIGN = "board/foreign/v1"
NAME = "abcdefghijklmnopqrstuvwxyz0123456789-"

def record(target):
    """The record that `target`, a path in this board, names: itself, or the
    record beside the folder it names. A project's folder that has no record
    is refused with the command that writes one, since a context names a
    record."""
    folder, names = spellings(target)
    if folder == "" or board.get(target) != None:
        return target
    if board.get(names[1]) != None:
        return names[1]
    mount, at, name = folder.rpartition("/projects/")
    if not at or not name or not all([c in NAME for c in name.elems()]):
        return target

    # Board refuses the folder when nothing is there.
    board.refs(folder)
    refuse(
        "tasks::context::no_record",
        "%s is a folder, and no project record is at %s; nothing was written" % (folder, names[1]),
        "write the project's record with `board projects new --name=%s --title '<title>'`%s, then run the command again" % (
            board.quote(name) or "<name>",
            " in the board mounted at %s" % mount if mount else "",
        ),
        fields = {"context": target, "record": names[1]},
    )

def stored(targets, into):
    """The `context` a task at `into` stores for `targets`, paths in this
    board, each once. Board refuses a target that names nothing, and queues
    each foreign ref that is not there yet."""
    found = []
    for target in targets:
        path = board.foreign(record(target), into)["path"]
        if path not in found:
            found.append(path)
    return found

def spellings(path):
    """A record and the folder beside it are one context: /projects/garden
    and /projects/garden.md."""
    folder = path.rstrip("/").removesuffix(".md")
    return folder, [folder, folder + ".md"]

def below(names):
    """`names` with each project whose chain of parents reaches one of
    them."""
    children = {}
    for row in board.records(type = PROJECT):
        parent = row["body"].get("parent") if type(row["body"]) == "dict" else None
        if type(parent) == "string":
            children.setdefault(logical(row["board"], parent), []).append(row["path"])
    found = {name: True for name in names}
    level = names
    for _ in range(len(children) + 1):
        level = [child for path in level for child in children.get(path, []) if child not in found]
        if not level:
            break
        found.update({path: True for path in level})
    return found

def belonging(tasks, boards, context):
    """The paths of `tasks` that belong to `context`, a path in this board:
    each task stored under it, and each whose own context names it or a
    project under it, as itself or through a foreign ref. Board refuses a
    context that names nothing."""
    folder, names = spellings(context)
    if folder == "":
        return {path: True for path in tasks}
    names = below(names)

    # `board.get` ends the call at a link to nothing, so it is asked only for
    # the foreign refs there are.
    refs = {row["path"]: True for row in board.records(type = FOREIGN)}
    ats = {}
    found = {}
    for path, body in tasks.items():
        if path.startswith(folder + "/"):
            found[path] = True
            continue
        for entry in body.get("context") or []:
            at = logical(boards[path], entry)
            if at not in names and entry.startswith("/foreign/"):
                if at not in ats:
                    held = board.get(at) if at in refs else None
                    ats[at] = (held.get("foreign") or {}).get("at") if held != None else None
                at = ats[at]
            if at in names:
                found[path] = True
                break
    if not found and not any([board.get(each) != None for each in spellings(context)[1]]):
        # A folder and a mount hold no file, so Board's own lookup decides.
        board.refs(folder)
    return found
