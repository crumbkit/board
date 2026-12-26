# Writes a new open task to the repo it is about.

load("context.star", "stored")
load("dates.star", "until")
load("lines.star", "fresh", "slug")
load("mounts.star", "named", "refuse_unread", "unread")
load("repos.star", "TASK", "covers", "github", "logical", "notes", "personal", "routed", "unparsed")
load("write.star", "in_repo", "joined", "local_ref", "parented", "written")

# How many names a new task tries, `<slug>.md`, then `<slug>-2.md` and on.
NAMES = 10
ABSENT = ["board::plugin::not_enabled", "board::plugin::not_installed", "board::plugin::no_capability"]

def prefix():
    root = board.context()["root"]
    return "board -C %s" % (board.quote(root) or "<dir>") if root != None else "board"

def command(input, repo):
    """The command that adds the task to `repo` from any directory. The
    title is given with `=`, so one that starts with `-` is no flag."""
    contexts = input.get("context")
    context = "".join([" --context " + (board.quote(each) or "<record>") for each in contexts]) if contexts else " --context <record>"
    return "`%s tasks add --title=%s%s --repo %s%s`" % (
        prefix(),
        board.quote(input["title"]) or "<title>",
        context,
        board.quote(repo) or "<repo>",
        " --reason '<why it belongs with this board>'" if repo == "/" else "",
    )

def ways(input, found):
    """The root of the one personal notes repo, or None, and the commands
    that name a repo for the task, that one's first."""
    homes = [repo["root"] for repo in routed(found) if personal(repo)]
    home = homes[0] if len(homes) == 1 else None
    each = ["%s to keep it in this board's own tree" % command(input, "/")]
    if home != None:
        each = ["%s to file it in the personal notes repo" % command(input, home)] + each
    return home, each

def origin(input, found):
    """The caller's origin, which routes a task, or None outside a git
    repository and in this board's own. Any other place without one is
    refused, a bare repository and one where git fails included: it may be
    about work, so its task must not go to the personal repo."""
    remote = board.context()["remote"]
    root = board.context()["root"]
    if remote != None or root == None:
        return remote
    out, err = board.run(programs.caller, root = root)
    lines = out["stdout"].splitlines() if out != None else []
    if out != None and out["exit"] == 0 and (lines == ["outside"] or (len(lines) == 2 and lines[0] == lines[1])):
        return None
    if out != None and out["exit"] == 0 and len(lines) == 2:
        why = "the git repository %s has no origin" % lines[0]
    elif out != None:
        said = out["stderr"].strip() or "it exited with %s" % out["exit"]
        why = "git gives no origin for %s (%s)" % (lines[0] if lines else "the caller's directory", said)
    else:
        why = "git cannot be asked where the caller is (%s)" % err["message"]
    refuse(
        "tasks::repo::origin_unread",
        "%s, so the repo the task belongs to is not known; nothing was written" % why,
        "name it with `--remote <owner/name>`, or run %s, with the call's other flags" % ", or ".join(ways(input, found)[1]),
        fields = {"repository": lines[0] if lines else None},
    )

def reason_needed(input, found):
    home, each = ways(input, found)
    refuse(
        "tasks::repo::reason_needed",
        "--repo / writes the task to this board's own tree; give --reason to say why it belongs with this board%s" % (
            ", or file it in the personal notes repo %s" % home if home != None else ""
        ),
        "run %s, with the call's other flags" % ", or ".join(each),
        fields = {"personal": home},
    )

def choose(input, found, remote):
    """The root of the repo a new task goes to: the one named; else the one
    that covers the remote; else the personal one; else `/`. Two that could
    hold it are refused, since a task must not go to the wrong one, and so is
    one that Board cannot read now, and every call while a repo's record
    cannot be read."""
    if input.get("repo") != None:
        return named(found, input["repo"])
    unparsed(found)
    lost = unread(found)
    repos = routed(found) + [dict(each, root = at) for at, each in lost.items() if each["body"] != None]
    homes = [repo["root"] for repo in repos if covers(repo, github(remote))] or [repo["root"] for repo in repos if personal(repo)]
    if len(homes) > 1:
        refuse(
            "tasks::repo::ambiguous",
            "%s could each hold the task, so none was written" % ", ".join(homes),
            "run one of %s, with the call's other flags" % " or ".join([command(input, at) for at in homes]),
            fields = {"candidates": homes},
        )
    if homes and homes[0] in lost:
        refuse_unread(homes[0], lost[homes[0]])
    return homes[0] if homes else "/"

def free(root, title):
    """The first path for a task titled `title` that holds nothing."""
    stem = logical(root, "/tasks/" + slug(title))
    for number in range(1, NAMES + 1):
        path = stem + ("-%d" % number if number > 1 else "") + ".md"
        if board.get(path) == None:
            return path
    refuse(
        "tasks::add::names_taken",
        "%s.md and the %d names after it are taken; nothing was written" % (stem, NAMES - 1),
        "give the task another title",
        fields = {"path": stem + ".md"},
    )

def about(input, path, root, remote):
    """One sentence that says which repo holds the new task, and why."""
    reason = (input.get("reason") or "").strip().rstrip(".")
    if root != "/":
        return "Wrote %s to %s. `board tasks sync --repo %s` pushes it." % (path, root, board.quote(root) or "<repo>")
    why = ""
    if input.get("repo") == None:
        why = ", because %s and the board lists no personal notes repo" % (
            "no notes repo covers %s" % (github(remote) or "the caller's remote") if remote != None else "the call gave no git remote"
        )
    said = "Wrote %s to this board's own tree%s. It leaves this computer when this board is pushed." % (path, why)
    return said + (" The reason given: %s." % reason if reason else "")

def no_context(input):
    """Refuses a task without a context, naming a command that runs on this
    board: enabling projects, making one, or listing those it holds."""
    out, err = board.call("projects.list", {})
    new = "`%s projects new --name <name> --title '<title>'`, then give --context /projects/<name>.md" % prefix()
    hint = "give --context for each, such as --context /projects/<name>.md; `board projects list` lists the projects"
    if err != None and err["code"] in ABSENT:
        hint = "run `%s plugin enable projects`, then %s" % (prefix(), new)
    elif err == None and not out["projects"]:
        hint = "run " + new
    message = "the task %s names no record it belongs to; nothing was written" % json.encode(input["title"])
    refuse("tasks::add::no_context", message, hint, fields = {"title": input["title"]})

def add(input):
    if not input.get("context"):
        no_context(input)
    if input.get("kind") == "project":
        refuse(
            "tasks::add::project_kind",
            "a project is a projects/project/v1 record, not a task, so tasks add does not write %s as one; nothing was written" % json.encode(input["title"]),
            "write the project with `board projects new --name <slug> --title '<title>'`, or leave out --kind for a task",
            fields = {"title": input["title"]},
        )
    found = notes()
    remote = input.get("remote") or (origin(input, found) if input.get("repo") == None else None)
    root = choose(input, found, remote)
    if input.get("repo") != None and root == "/" and not (input.get("reason") or "").strip():
        reason_needed(input, found)
    today = board.clock()["today"]
    path = free(root, input["title"])
    fields = {"$type": TASK, "title": input["title"], "status": "open", "context": stored(input["context"], path)}
    for key in ["brief", "parent"]:
        if input.get(key) != None:
            fields[key] = in_repo(found, root, input[key], "add", {key: input[key]})
    if input.get("parent") != None:
        parented(root, input["parent"], "add", {"parent": input["parent"]})
    if input.get("after") != None:
        after = [in_repo(found, root, each, "add", {"after": input["after"]}) for each in input["after"]]
    for key in ["due", "defer", "after", "repeat", "ephemeral", "from_hour", "refs"]:
        if input.get(key) == None:
            continue
        fields[key] = input[key]
        if key == "defer":
            fields[key] = until(input[key], today)
        elif key == "after":
            fields[key] = after
        elif key == "refs":
            fields[key] = joined("the new task", [], [local_ref(root, each) for each in input[key]], None)
    if input.get("tag") != None:
        fields["tags"] = input["tag"]
    fields["reviewed"] = today
    board.put(path, text = fresh(fields, input.get("text")), expect = "none")
    answer = written(root, path, fields)
    answer["context"] = [logical(root, each) for each in fields["context"]]
    answer["about"] = about(input, path, root, remote)
    return answer
