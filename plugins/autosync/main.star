# The autosync plugin: it keeps each board listed under /autosync/boards/ in
# step with its remote, one board at a time, and pushes only commits a
# gitleaks scan passed (plugins/autosync/README.md). Each function is a
# capability of plugin.json.

load("agent.star", _install = "install", _uninstall = "uninstall")
load("boards.star", "BOARDS", "TYPE", "directory", "home", "records")
load("copies.star", copies = "report")
load("report.star", "failed", "open_task", "outcome_of", "task")
load("round.star", "one_board")
load("scan.star", "budget")

install = _install
uninstall = _uninstall

def machine():
    """This machine's label, which names it in each task's title."""
    return board.context()["machine"] or "this machine"

def add(input):
    path = BOARDS + input["name"]
    record = {"$type": TYPE, "path": input["path"], "origins": input["origin"].split()}
    if input.get("branch") != None:
        record["branch"] = input["branch"]
    board.put(path, record)
    return {"path": path}

def run(input):
    dry_run = input.get("dry-run") == True
    found = home()
    named = machine()
    boards = []
    warnings = []
    # Every board's scan shares the call's heap, so one budget counts them
    # all.
    left = budget()
    listed = records()
    for name, record in listed:
        made = one_board(name, record, found, dry_run, left)
        boards.append(made)
        if not dry_run:
            warning = task(made, named)
            if warning != None:
                warnings.append(warning)
    # The task about boards that hold their own copy of a built-in
    # plugin's code goes beside the first board's record.
    if listed and not dry_run:
        warning = copies(boards, BOARDS + listed[0][0], named)
        if warning != None:
            warnings.append(warning)
    stopped = [made["name"] for made in boards if failed(made["outcome"])]
    if stopped:
        refuse(
            "autosync::run::failed",
            "%d of %d boards did not sync: %s" % (len(stopped), len(boards), ", ".join(stopped)),
            "run `board --personal call autosync.status` to see why each one stopped",
            fields = {"boards": boards, "warnings": warnings},
        )
    return {"boards": boards, "warnings": warnings}

def status(input):
    found = home()
    named = machine()
    boards = []
    for name, record in records():
        body = record["body"] if type(record["body"]) == "dict" else {}
        open = open_task(name, named)
        boards.append({
            "name": name,
            "path": directory(body.get("path") or "", found) if body.get("path") else None,
            "branch": body.get("branch") or "main",
            "outcome": outcome_of(open) if open != None else None,
            "task": open["path"] if open != None else None,
        })
    return {"machine": named, "boards": boards}
