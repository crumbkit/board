# What a round leaves for the owner: one open task in this board for each
# board that failed on this machine, rewritten when what failed changes and
# closed once the board syncs cleanly, and a notification each time the task
# is written. Neither holds a secret's text, a rule or a commit: a task names
# the outcome and how many findings the scan made.

load("boards.star", "BOARDS")

# Where autosync's tasks go: this board's own tree, beside its records.
TASKS = "/tasks"

# The line of a task's text that names the outcome it was written for.
OUTCOME = "Outcome: "

# The most characters a notification shows.
MAX_NOTICE = 200

# How each outcome reads in a notification and a task, which names no path,
# rule or commit.
SENTENCES = {
    "synced": "is in step with its remote",
    "checked": "was checked and nothing changed",
    "invalid": "has a record that is not an autosync board record, so it was not synced",
    "missing": "is not at the path its record names",
    "nested": "is inside another checkout, so it was not synced",
    "origin_not_allowed": "pushes to a URL its record does not allow",
    "skipped": "was skipped: another branch, staged files or a git operation",
    "unreachable": "could not reach its remote",
    "refused": "needs a merge by hand, so nothing moved",
    "board_config": "holds a gitleaks file, so it was not pushed",
    "findings": "has commits the scan flagged, so they were not pushed",
    "scan_error": "could not be scanned, so it was not pushed",
    "scanner_missing": "was not pushed: gitleaks 8.27.0 or later is not installed",
    "push_failed": "could not be pushed",
}

def failed(outcome):
    """Whether a board with `outcome` failed its round, so the run exits
    non-zero and the board's task is open."""
    return outcome not in ("synced", "checked")

def title(name, machine):
    """The title of a board's task on `machine`."""
    return "Board sync stopped for the %s board on %s" % (name, machine)

def text(made, machine):
    """The task's text: what failed and how often, ending with the line that
    names the outcome, which `status` reads."""
    said = "autosync stopped syncing the %s board on %s: it %s." % (made["name"], machine, SENTENCES[made["outcome"]])
    if made["found"] > 0:
        said += " The scan made %d findings." % made["found"]
    return "%s\n\nRun `board --personal call autosync.run --dry-run` on %s to see each finding with its fingerprint. This task closes itself when the board next syncs cleanly on %s.\n\n%s%s\n" % (
        said,
        machine,
        machine,
        OUTCOME,
        made["outcome"],
    )

def open_task(name, machine):
    """The open task of the board `name` on `machine`, as `board.get` gives
    it, or None: the task whose title is its title and whose context names
    its record. Another machine's task has another title, so it is left."""
    wanted = title(name, machine)
    record = BOARDS + name
    for each in board.records(type = "tasks/task/v3", under = TASKS):
        body = each["body"]
        if each["board"] != "/" or type(body) != "dict":
            continue
        if body.get("status") == "open" and body.get("title") == wanted and record in (body.get("context") or []):
            return board.get(each["path"])
    return None

def outcome_of(task):
    """The outcome the task's text names, or None."""
    for line in (task.get("prose") or "").split("\n"):
        if line.startswith(OUTCOME):
            return line[len(OUTCOME):].strip()
    return None

def notify(made, machine):
    """Shows a notification of the board's round. The text reaches
    `osascript` as an argument, so no board text is read as AppleScript. A
    notification that fails is dropped."""
    said = "The %s board on %s %s." % (made["name"], machine, SENTENCES[made["outcome"]])
    if len(said) > MAX_NOTICE:
        said = said[:MAX_NOTICE - 1] + "…"
    said = " ".join(said.split())
    board.run(programs.notify, text = said)

def called(capability, input):
    """None, or the message of the tasks plugin's refusal."""
    _, err = board.call("tasks." + capability, input)
    return None if err == None else "tasks.%s refused with %s: %s" % (capability, err["code"], err["message"])

def task(made, machine):
    """Opens, rewrites or closes the board's task: one open task while it
    fails, rewritten when its text changes, and closed with `tasks.done`
    once it syncs cleanly. Each write shows a notification. A task write
    that fails is given back as a warning."""
    found = open_task(made["name"], machine)
    if failed(made["outcome"]):
        wanted = text(made, machine)
        if found == None:
            warning = called("add", {
                "title": title(made["name"], machine),
                "text": wanted,
                "context": [BOARDS + made["name"]],
                "repo": "/",
                "reason": "a failing sync of a board on this machine belongs with the board that lists it",
            })
        elif (found.get("prose") or "").strip() != wanted.strip():
            warning = called("edit", {"path": found["path"], "text": wanted})
        else:
            return None
    elif found != None:
        warning = called("done", {"path": found["path"]})
    else:
        return None
    if warning == None:
        notify(made, machine)
    return warning
