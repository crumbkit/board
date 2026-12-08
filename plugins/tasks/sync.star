# Syncs the clone of each notes repo with its remote and moves this board's
# mount to it. It is the one call that reaches a network: every other call
# reads a repo at the commit its mount pins.

load("repos.star", "located", "logical", "notes", "scope")

def ran(program, **inputs):
    """Board's code for why a command of the running Board failed, or
    None."""
    out, err = board.run(program, **inputs)
    if err != None:
        return err["code"]
    report = json.decode(out["stdout"], default = None)
    if type(report) != "dict":
        return "board::plugin::program_failed"
    if out["exit"] != 0:
        failures = report.get("failures") or [report]
        return failures[0].get("code") or "board::plugin::program_failed"
    return None

def sync(input):
    found = notes()
    repos = []
    for at in scope(found, input.get("repo"), input.get("remote")):
        if at == "/":
            continue
        clone = located(logical(at, "/notes-repo"))["clone"]
        push = input.get("push") != False
        code = ran(programs.sync if push else programs.fetch, clone = clone)

        # Commits that only the clone holds still reach this board when the
        # remote does not answer.
        pinned = ran(programs.pin, mount = at)
        repos.append({"repo": at, "code": code or pinned})
    return {"repos": repos, "failed": len([each for each in repos if each["code"] != None])}
