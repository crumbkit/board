# Syncs the clone of each notes repo with its remote and moves this board's
# mount to it. It is the one call that reaches a network: every other call
# reads a repo at the commit its mount pins.

load("repos.star", "located", "logical", "notes", "once", "scope")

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

def chosen(input):
    """The notes repos that --repo or --remote choose, refused when they
    choose none; else every one this board mounts, since a write takes a task
    in any of them. A repo that only a mounted board mounts is left to that
    board, whose mount of it no call here can move."""
    found = notes()
    if input.get("repo") == None and input.get("remote") == None:
        every = [(at, located(logical(at, "/notes-repo"))) for at in once(found) if at != "/"]
        return [(at, where["clone"]) for at, where in every if where["mounts"] == 1]
    roots = [at for at in scope(found, input.get("repo"), input.get("remote")) if at != "/"]
    if not roots:
        repos = sorted([at for at in found if at != "/"])
        refuse(
            "tasks::sync::no_repo",
            "%s; nothing was synced (notes repos: %s)" % (
                "/ is this board's own tree and no notes repo" if input.get("repo") != None else "no notes repo covers %s" % input["remote"],
                ", ".join(repos) or "none",
            ),
            "leave out --repo and --remote to sync every notes repo this board mounts, or run `board sync` for this board's own tree",
            fields = {"repos": repos},
        )
    return [(at, located(logical(at, "/notes-repo"))["clone"]) for at in roots]

def sync(input):
    synced = []
    failed = []
    push = input.get("push") != False
    for at, clone in chosen(input):
        code = ran(programs.sync if push else programs.fetch, clone = clone)

        # Commits that only the clone holds still reach this board when the
        # remote does not answer.
        pinned = ran(programs.pin, mount = at)
        if code or pinned:
            failed.append({"repo": at, "code": code or pinned})
        else:
            synced.append(at)
    if failed:
        refuse(
            "tasks::sync::failed",
            "these notes repos did not sync: %s; these did: %s" % (
                ", ".join(["%s (%s)" % (each["repo"], each["code"]) for each in failed]),
                ", ".join(synced) or "none",
            ),
            "run `board sync` in the clone of each repo that failed to see why, then run `board tasks sync` again",
            fields = {"failed": failed, "synced": synced},
        )
    return {"repos": synced}
