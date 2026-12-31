# Syncs the clone of each notes repo with its remote and moves this board's
# mount to it. A clone fetched under 30 s ago with nothing to push is not
# fetched again. It is the one call that reaches a network: every other call
# reads a repo at the commit its mount pins.

load("mounts.star", "BEHIND", "said", "scope", "suits", "unread")
load("repos.star", "located", "logical", "notes", "once")

# How many seconds a clone's last fetch stays fresh enough to skip.
FRESH = 30

def reported(out, err):
    """The report a command of the running Board printed, and Board's code
    for why it failed, or None."""
    if err != None:
        return None, err["code"]
    report = json.decode(out["stdout"], default = None)
    if type(report) != "dict":
        return None, "board::plugin::program_failed"
    if out["exit"] != 0:
        failures = report.get("failures") or [report]
        return report, failures[0].get("code") or "board::plugin::program_failed"
    return report, None

def ran(program, **inputs):
    """Board's code for why a command of the running Board failed, or
    None."""
    out, err = board.run(program, **inputs)
    return reported(out, err)[1]

def clone_of(at):
    return located(logical(at, "/notes-repo"))

def chosen(input, found, behind):
    """The notes repos that --repo or --remote choose, each with its clone,
    refused when they choose none; else every one this board mounts, since a
    write takes a task in any of them. `behind` holds those whose clone lacks
    the commit the mount names. A repo that only a mounted board mounts is
    left to that board, whose mount of it no call here can move."""
    name, remote = input.get("repo"), input.get("remote")
    if name != None and name.rstrip("/") in behind:
        return [(name.rstrip("/"), behind[name.rstrip("/")]["clone"])]
    if name == None and remote == None:
        every = [(at, clone_of(at)) for at in once(found) if at != "/"]
        every = [(at, where["clone"]) for at, where in every if where["mounts"] == 1]
    else:
        every = [(at, clone_of(at)["clone"]) for at in scope(found, name, remote) if at != "/"]
    if name == None:
        every = sorted(every + [(at, each["clone"]) for at, each in behind.items() if suits(each, remote)])
    if not every and (name != None or remote != None):
        repos = sorted([at for at in found if at != "/"])
        refuse(
            "tasks::sync::no_repo",
            "%s; nothing was synced (notes repos: %s)" % (
                "/ is this board's own tree and no notes repo" if name != None else "no notes repo covers %s" % remote,
                ", ".join(repos) or "none",
            ),
            "leave out --repo and --remote to sync every notes repo this board mounts, or run `board sync` for this board's own tree",
            fields = {"repos": repos},
        )
    return every

def sync(input):
    synced = []
    failed = []
    fresh = []
    push = input.get("push") != False
    found = notes()
    lost = unread(found)
    behind = {at: each for at, each in lost.items() if each["body"] != None and each["board"] == "/"}
    repos = chosen(input, found, behind)

    # Each clone syncs at once beside the others, since each mostly waits on
    # its remote; each mount then moves in turn, since that takes the
    # board's lock. A clone that lacks the commit its mount names always
    # fetches.
    program = programs.sync if push else programs.fetch
    inputs = [{"clone": clone, "within": 0 if at in behind else FRESH} for at, clone in repos]
    runs = board.run_each(program, inputs)
    for (at, clone), (out, err) in zip(repos, runs):
        report, code = reported(out, err)
        if code == None and (report.get("data") or {}).get("attempts") == 0:
            fresh.append(at)

        # A mount never moves back from a commit that this computer lacks,
        # which another one wrote, so it moves once the clone holds that one.
        if at in behind:
            if code == None:
                found_repo, err = board.locate(at + "/notes-repo")
                if err != None:
                    code = err["code"]
                elif found_repo == None:
                    code = "board::path::not_found"
            pinned = ran(programs.pin, mount = at) if code == None else None
        else:
            # Commits that only the clone holds still reach this board when
            # the remote does not answer.
            pinned = ran(programs.pin, mount = at)
        if code or pinned:
            failed.append({"repo": at, "code": code or pinned})
        else:
            synced.append(at)
    left = said({at: each for at, each in lost.items() if at not in behind}) if input.get("repo") == None else []
    if failed:
        hint = "run `board sync` in the clone of each repo that failed to see why, then run `board tasks sync` again"
        ahead = [each["repo"] for each in failed if each["code"] == BEHIND]
        if ahead:
            hint = "the remote of %s lacks the commit that the mount names: run `board tasks sync` on the computer that wrote it, then here; for any other repo, %s" % (", ".join(ahead), hint)
        refuse(
            "tasks::sync::failed",
            "these notes repos did not sync: %s; these did: %s" % (
                ", ".join(["%s (%s)" % (each["repo"], each["code"]) for each in failed]),
                ", ".join(synced) or "none",
            ),
            hint,
            fields = {"failed": failed, "synced": synced, "unreadable_repos": left},
        )
    return {"repos": synced, "fresh": [at for at in fresh if at in synced], "unreadable_repos": left}
