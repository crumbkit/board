# The one task about boards that hold their own copy of a built-in plugin's
# code at /plugins/<name>/. Board runs such a copy only when somebody types
# `board plugin run`, so the sync goes on with the built-in code; the task
# says where the copies are and how to remove them. It is opened when a
# copy is found, rewritten when the list of plugins changes, and closed once
# the copies are gone or the other task lists them, after its text is
# rewritten so that a copy that comes back opens a new task. A task
# somebody closed stays closed until the list changes.

load("report.star", "MAX_NOTICE", "TASKS", "called")

# Every built-in plugin that ships starlark code, whose copy a call warns
# of. board-cli's tests check it against the plugins built into Board.
BUILT_IN = [
    "artifacts",
    "autosync",
    "boundary",
    "evals",
    "handoff",
    "journeys",
    "lint",
    "loops",
    "plans",
    "projects",
    "prompts",
    "review",
    "rules",
    "runs",
    "tasks",
    "workflow",
]

# Outcomes of a round whose board has no directory autosync can read.
UNREAD = ("invalid", "missing", "nested")

def held(path):
    """The built-in plugins with a folder under /plugins/ in the board at
    `path`, in BUILT_IN's order, read from the whole listing; [] when it
    has no /plugins/, and None when `board ls` cannot say or cut its
    listing short."""
    out, err = board.run(programs.plugins, board = path)
    if err != None:
        return None
    said = json.decode(out["stdout"], default = None)
    if type(said) != "dict":
        return None
    if out["exit"] != 0:
        return [] if said.get("code") == "board::path::not_found" else None
    rows = said.get("data")
    if type(rows) != "list" or said.get("truncated") != False:
        return None
    names = [row.get("name") for row in rows if type(row) == "dict"]
    return [name for name in BUILT_IN if name in names]

def found(boards):
    """The copies in this board and in the other boards of the round
    `boards`, each a list of plugin names in BUILT_IN's order."""
    root = board.context()["root"]
    here = (held(root) or []) if root != None else []
    elsewhere = {}
    for made in boards:
        if made["outcome"] in UNREAD or made["path"] == root:
            continue
        for name in held(made["path"]) or []:
            elsewhere[name] = True
    return here, [name for name in BUILT_IN if name in elsewhere]

def listed(names):
    """`a`, `a and b`, or `a, b and c`."""
    if len(names) < 2:
        return "".join(names)
    return "%s and %s" % (", ".join(names[:-1]), names[-1])

def here_title(machine):
    return "The personal board holds its own plugin code, seen on %s" % machine

def elsewhere_title(machine):
    return "One of the boards this Mac syncs holds its own plugin code, seen on %s" % machine

def here_text(names):
    """The task's text for copies in the personal board only."""
    logs = " ".join(["plugins/" + name for name in names])
    folders = listed(["`/plugins/%s/`" % name for name in names])
    return "\n\n".join([
        "The personal board holds its own copy of the code of these built-in plugins: %s." % ", ".join(names),
        "Board does not run a copy unless somebody types `board plugin run`. The sync goes on with Board's built-in code.",
        "If you do not know where a copy came from, run `git log -- %s` in the board's folder to see who added it, and remove the %s %s. This task then closes itself." % (
            logs,
            "folder" if len(names) == 1 else "folders",
            folders,
        ),
        "If you want to keep the copies, close this task. It comes back only when the list of plugins changes.",
    ]) + "\n"

def elsewhere_text(names, machine):
    """The task's text for copies in another board this Mac syncs, which it
    does not name."""
    return "\n\n".join([
        "One of the boards that %s syncs holds its own copy of the code of these built-in plugins: %s." % (machine, ", ".join(names)),
        "Board does not run a copy unless somebody types `board plugin run`. The sync goes on with Board's built-in code.",
        "To see which board it is, run this on %s. It prints the plugins that the personal board holds, then the folder of each board that %s syncs and, under it, the plugins that the board holds:" % (machine, machine),
        "```sh\necho 'The personal board:'; board --personal ls /plugins 2>/dev/null\nboard --personal --json call autosync.status | jq -r '.data.output.boards[].path' | while read -r b; do echo \"$b\" | cat -v; board -C \"$b\" ls /plugins 2>/dev/null; done\n```",
        "If you do not know where the copy came from, run `git log -- plugins` in that board's folder to see who added it, and ask them before you remove it, because others share the board. This task closes itself when the copy is gone.",
        "If the copy should stay, close this task. It comes back only when the list changes.",
    ]) + "\n"

# The text a task gets just before the job closes it, when no copy is left.
HERE_GONE = "The personal board no longer holds its own copy of a built-in plugin's code.\n"
ELSEWHERE_GONE = "The boards this Mac syncs no longer hold their own copy of a built-in plugin's code.\n"

def moved(title):
    """The text a task gets just before the job closes it, when the task
    titled `title` lists the copies that are left."""
    return "The task \"%s\" now lists the copies.\n" % title

def wanted(here, elsewhere, machine):
    """The task the copies call for, as (title, text, notification), or
    None when there are none. A copy in another board gives the other
    board's task, listing every copy."""
    if elsewhere:
        names = [name for name in BUILT_IN if name in here or name in elsewhere]
        notice = "The personal board or a board this Mac syncs holds its own code for these plugins: %s. Board did not run it. A task says what to do." % ", ".join(names)
        return elsewhere_title(machine), elsewhere_text(names, machine), notice
    if here:
        notice = "The personal board holds its own code for these plugins: %s. Board did not run it. A task says what to do." % ", ".join(here)
        return here_title(machine), here_text(here), notice
    return None

def tasks_titled(title):
    """Each task in this board's /tasks/ titled `title`, as `board.get`
    gives it, oldest first. tasks.add writes `<slug>.md`, then
    `<slug>-2.md` and on, so the shortest path is the first, and the
    number after it orders the rest."""
    paths = [
        each["path"]
        for each in board.records(type = "tasks/task/v3", under = TASKS)
        if each["board"] == "/" and type(each["body"]) == "dict" and each["body"].get("title") == title
    ]
    if not paths:
        return []
    stem = sorted(paths, key = len)[0][:-len(".md")]

    def number(path):
        rest = path[len(stem):-len(".md")]
        digits = rest[1:]
        if rest.startswith("-") and digits and not digits.lstrip("0123456789"):
            return int(digits)
        return 1

    return [board.get(path) for path in sorted(paths, key = number)]

def same(task, text):
    return (task.get("prose") or "").strip() == text.strip()

def closed(task, gone):
    """Rewrites the open `task` to `gone` and closes it: None, or the
    tasks plugin's refusal."""
    if not same(task, gone):
        warning = called("edit", {"path": task["path"], "text": gone})
        if warning != None:
            return warning
    return called("done", {"path": task["path"]})

def notify(text):
    """Shows `text` as a notification, as report.star's notify does."""
    if len(text) > MAX_NOTICE:
        text = text[:MAX_NOTICE - 1] + "…"
    board.run(programs.notify, text = " ".join(text.split()))

def report(boards, context, machine):
    """Opens, rewrites or closes the one task about copies after the round
    `boards`, with `context`, the first record under /autosync/boards/, as
    its context: None, or each refusal of the tasks plugin, joined."""
    here, elsewhere = found(boards)
    want = wanted(here, elsewhere, machine)
    titles = [(here_title(machine), HERE_GONE), (elsewhere_title(machine), ELSEWHERE_GONE)]
    warnings = []
    for title, gone in titles:
        if want != None and title == want[0]:
            continue
        if want != None:
            gone = moved(want[0])
        for task in tasks_titled(title):
            if task["body"].get("status") == "open":
                warnings.append(closed(task, gone))
    if want != None:
        title, text, notice = want
        kept = tasks_titled(title)
        latest = kept[-1] if kept else None
        if latest != None and same(latest, text):
            pass
        elif latest != None and latest["body"].get("status") == "open":
            warning = called("edit", {"path": latest["path"], "text": text})
            warnings.append(warning)
            if warning == None:
                notify(notice)
        else:
            warning = called("add", {
                "title": title,
                "text": text,
                "context": [context],
                "repo": "/",
                "reason": "the boards this Mac syncs are listed in this board",
            })
            warnings.append(warning)
            if warning == None:
                notify(notice)
    warnings = [warning for warning in warnings if warning != None]
    return "; ".join(warnings) if warnings else None
