# One board's round: check its record and checkout, sync it through
# `board sync --guarded --no-push`, scan exactly the commits the push would
# send, and push the scanned commit by its id under a lease, so a push URL
# whose branch is not the commit the scan started from refuses it and only
# scanned commits leave this Mac. git's `--atomic` covers the refs of one
# push URL, so one URL can take a push another refuses; a board with more
# than one push URL therefore pushes under the lease even when it is in step,
# and a URL left behind keeps the board failed, named, until the owner
# brings it up to date.

load("boards.star", "checkout", "directory", "normalised", "plain", "push_urls", "refused_urls")
load("scan.star", "FINGERPRINTS", "board_config", "scan", "scanner")

# How the guarded sync's refusals end a round.
SKIPPED = ["board::sync::other_branch", "board::sync::staged", "board::sync::merging", "board::sync::busy"]
UNREACHABLE = ["board::sync::failed", "board::sync::timeout", "board::sync::no_remote", "board::sync::no_branch"]

# A commit id as git prints it.
HEX = "0123456789abcdef"

def commit_id(text):
    """Whether `text` is a whole commit id."""
    return type(text) == "string" and len(text) in (40, 64) and all([c in HEX for c in text.elems()])

def entry(name, path, outcome, code, message):
    """One board's round, as `run` gives it."""
    made = {
        "name": name,
        "path": path,
        "time": board.clock()["now"],
        "outcome": outcome,
        "message": message,
        "merged": False,
        "pushed": False,
        "found": 0,
        "findings": [],
    }
    if code != None:
        made["code"] = code
    return made

def checked(name, record, home):
    """The board's directory and branch, and None, once its record and
    checkout pass every check; else None, None and the entry that says why."""
    if record["degraded"] != None or type(record["body"]) != "dict":
        message = "the record at %s is not an autosync board record, so the board was not fetched" % record["path"]
        return None, None, entry(name, record["path"], "invalid", "autosync::board::invalid", message)
    body = record["body"]
    branch = body.get("branch") or "main"
    path = directory(body["path"], home)
    if path == None or not plain(branch):
        message = "%s names no directory autosync can use, with no . or .. segment and a branch that does not start with -" % record["path"]
        return None, None, entry(name, record["path"], "invalid", "autosync::board::invalid", message)
    unfit = checkout(path)
    if unfit == "missing":
        return None, None, entry(name, path, "missing", "autosync::board::missing", "%s is not a directory" % path)
    if unfit == "nested":
        message = "%s is not the top of its own checkout, or lies inside another checkout whose .gitignore does not ignore its folder, or that tracks a file or a submodule there" % path
        return None, None, entry(name, path, "nested", "autosync::board::nested", message)
    remote, urls = push_urls(path, branch)
    refused = refused_urls(urls, body["origins"])
    if remote == None or not urls or refused:
        if not urls:
            message = "%s follows no remote with a push URL" % branch
        else:
            message = "it would push to %s, which its record does not allow" % ", ".join(refused)
        return None, None, entry(name, path, "origin_not_allowed", "autosync::origin::not_allowed", message)
    return path, branch, None

def rev(path, revision):
    """The commit `revision` names in the board at `path`, or None."""
    out, err = board.run(programs.head, board = path, revision = revision + "^{commit}")
    if err != None or out["exit"] != 0:
        return None
    found = out["stdout"].strip()
    return found if commit_id(found) else None

def synced(path, branch):
    """`board sync --guarded --no-push` of the board: its report, or None
    and Board's refusal with its code and message."""
    out, err = board.run(programs.sync, board = path, branch = branch)
    if err != None:
        return None, {"code": err["code"], "message": err["message"]}
    report = json.decode(out["stdout"], default = None)
    if type(report) != "dict":
        return None, {"code": "board::sync::failed", "message": "board sync printed no report: %s" % out["stderr"].strip()[-500:]}
    if out["exit"] != 0:
        failures = report.get("failures") or [report]
        failed = failures[0] if type(failures[0]) == "dict" else {}
        return None, {
            "code": failed.get("code") or "board::sync::failed",
            "message": failed.get("message") or "board sync failed",
        }
    data = report.get("data")
    if type(data) != "dict" or not commit_id(data.get("fetched")) or not commit_id(data.get("new")):
        return None, {"code": "board::sync::failed", "message": "board sync printed no fetched and new commit"}
    return data, None

def refusals(text):
    """Each push URL that refused the push in `git push --porcelain` output
    `text`, without its credentials, with git's reason."""
    found = []
    url = None
    for line in text.split("\n"):
        if line.startswith("To "):
            url = normalised(line[len("To "):])
        elif line.startswith("!\t") and url != None:
            fields = line.split("\t")
            found.append("%s (%s)" % (url, fields[2] if len(fields) > 2 else "rejected"))
    return found

def pushed(path, branch, remote, fetched, new):
    """Pushes `new` to `branch` of every push URL of `remote` under a lease
    that `branch` there is still `fetched`, or that it does not exist when
    `fetched` is None, with no tags and no submodules: None, or why it
    failed, naming each push URL that refused it."""
    out, err = board.run(
        programs.push,
        board = path,
        branch = branch,
        fetched = fetched or "none",
        remote = remote,
        new = new,
    )
    if err != None:
        return err["message"]
    if out["exit"] != 0:
        refused = refusals(out["stdout"])
        if refused:
            return "%s refused the push" % ", ".join(refused)
        said = (out["stderr"].strip() or out["stdout"].strip())[-500:]
        return "git push exited with %s: %s" % (out["exit"], said)
    return None

def held(made, outcome, code, message):
    """`made`, merged, with the outcome that held its push."""
    made["outcome"] = outcome
    made["code"] = code
    made["message"] = message
    return made

def guarded(name, path, branch, remote, fetched, new, home, budget):
    """Scans the commits from `fetched` to `new`, taking what it reads from
    `budget`, and pushes `new` when the scan is clean: the entry that says
    how it ended."""
    made = entry(name, path, "synced", None, "in step with its remote")
    made["merged"] = True
    unscanned = scanner()
    if unscanned != None:
        return held(made, "scanner_missing", "autosync::scan::scanner_missing", "%s, so the board merged and nothing was pushed" % unscanned)
    file = board_config(path, new)
    if file != None:
        message = "the board holds %s, which gitleaks would read; remove %s from the board, put any false-positive fingerprint in ~/%s on this Mac, then run `board --personal call autosync.run`" % (file, file, FINGERPRINTS)
        return held(made, "board_config", "autosync::scan::board_config", message)
    found, failed = scan(path, new if fetched == None else fetched + ".." + new, home + "/" + FINGERPRINTS, budget)
    if failed != None:
        return held(made, "scan_error", "autosync::scan::failed", "%s, so nothing was pushed" % failed)
    if found:
        made = held(made, "findings", "autosync::scan::found", "the scan made %d findings in the commits to push, so none were pushed" % len(found))
        made["found"] = len(found)
        made["findings"] = found
        return made
    failed = pushed(path, branch, remote, fetched, new)
    if failed != None:
        return held(made, "push_failed", "autosync::push::failed", "%s; every commit it would send was scanned" % failed)
    made["pushed"] = True
    return made

def dry(name, path, branch, home, budget):
    """What a dry run says of a board that passed its checks: the findings
    in the commits from its remote branch to its own, which it writes,
    fetches, merges and pushes nothing to find."""
    upstream = rev(path, branch + "@{upstream}")
    mine = rev(path, "refs/heads/" + branch)
    if mine == None:
        return entry(name, path, "checked", None, "%s has no commit, so there is nothing to scan" % branch)
    if upstream == mine:
        return entry(name, path, "checked", None, "%s has no commit its remote branch lacks" % branch)
    unscanned = scanner()
    if unscanned != None:
        return entry(name, path, "scanner_missing", "autosync::scan::scanner_missing", "%s, so nothing was scanned" % unscanned)
    found, failed = scan(path, mine if upstream == None else upstream + ".." + mine, home + "/" + FINGERPRINTS, budget)
    if failed != None:
        return entry(name, path, "scan_error", "autosync::scan::failed", failed)
    if found:
        made = entry(name, path, "findings", "autosync::scan::found", "the scan made %d findings in the commits a push would send" % len(found))
        made["found"] = len(found)
        made["findings"] = found
        return made
    return entry(name, path, "checked", None, "the commits a push would send scanned clean; nothing was changed")

def in_step(name, path, branch, remote, urls, new):
    """The entry of a board whose remote branch is its own commit `new`. A
    board with more than one push URL pushes `new` under the lease that each
    URL's branch is `new`, which sends nothing and fails at a URL that lags
    behind."""
    made = entry(name, path, "synced", None, "in step with its remote")
    if len(urls) < 2:
        return made
    failed = pushed(path, branch, remote, new, new)
    if failed != None:
        message = "%s, so a push URL lags behind the remote branch; push the branch to it by hand" % failed
        return held(made, "push_failed", "autosync::push::failed", message)
    return made

def one_board(name, record, home, dry_run, budget):
    """One board's round, as the entry `run` gives for it, its scan taking
    what it reads from `budget`."""
    path, branch, unfit = checked(name, record, home)
    if unfit != None:
        return unfit
    remote, urls = push_urls(path, branch)
    if dry_run:
        return dry(name, path, branch, home, budget)
    if not plain(remote):
        return entry(name, path, "origin_not_allowed", "autosync::origin::not_allowed", "%s follows the remote %s, which git cannot be given safely" % (branch, remote))
    report, refusal = synced(path, branch)
    if refusal != None and refusal["code"] == "board::sync::no_branch":
        # The remote has no branch yet: the push that starts it sends every
        # commit, and the lease refuses it once the branch exists.
        new = rev(path, "HEAD")
        if new == None:
            return entry(name, path, "unreachable", refusal["code"], refusal["message"])
        made = guarded(name, path, branch, remote, None, new, home, budget)
        made["merged"] = False
        return made
    if refusal != None:
        code = refusal["code"]
        outcome = "skipped" if code in SKIPPED else "unreachable" if code in UNREACHABLE else "refused"
        return entry(name, path, outcome, code, refusal["message"])
    fetched, new = report["fetched"], report["new"]
    if new == fetched:
        made = in_step(name, path, branch, remote, urls, new)
        made["merged"] = report.get("merged") == True or report.get("old") != new
        return made
    made = guarded(name, path, branch, remote, fetched, new, home, budget)
    made["merged"] = report.get("merged") == True or report.get("old") != new
    return made
