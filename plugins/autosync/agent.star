# The launchd agent that runs `board --personal call autosync.run` on an
# interval and at load: `install` writes its plist with plutil and
# bootstraps it; `uninstall` boots it out and removes the plist.

load("boards.star", "home", "variable")

# The agent's launchd label, and its plist's name.
LABEL = "board.autosync"

# Seconds between runs when --interval is left out.
INTERVAL = 300

# What the agent runs under `/bin/sh -c`: with files only the owner can
# read, it makes the log directory, moves the log to `autosync.log.1` once
# it is past 1 MiB, replacing the older one, and appends the round's output
# and errors to the log. The log holds each round's report, at most about
# 2 MiB across the two files. The round runs even when the log cannot be
# made, moved or written: its output then goes to /dev/null, and each
# failing board still has its task in the board.
SCRIPT = " ".join([
    "umask 077;",
    "dir=\"$HOME/.local/state/board/autosync\";",
    "log=\"$dir/autosync.log\";",
    "mkdir -p -- \"$dir\" 2> /dev/null;",
    "if [ -f \"$log\" ] && [ \"$(wc -c 2> /dev/null < \"$log\" | tr -d ' ')\" -gt 1048576 ] 2> /dev/null; then mv -f -- \"$log\" \"$log.1\" 2> /dev/null; fi;",
    "if (: >> \"$log\") 2> /dev/null; then exec board --personal call autosync.run >> \"$log\" 2>&1; fi;",
    "exec board --personal call autosync.run > /dev/null 2>&1",
])

def plist_path(home):
    return home + "/Library/LaunchAgents/" + LABEL + ".plist"

def agent(interval, path, home):
    """The plist, as JSON: it runs SCRIPT, which runs the `board` that
    `path` finds, every `interval` seconds and at load, with `path` as its
    PATH and `home` as its HOME, so it finds git as this run did; gitleaks
    runs from its trusted path. Each round's output and errors go to the
    log under ~/.local/state/board/autosync; the shell's own errors go to
    /dev/null, and each failing board has its task in the board."""
    return json.encode({
        "Label": LABEL,
        "ProgramArguments": ["/bin/sh", "-c", SCRIPT],
        "StartInterval": interval,
        "RunAtLoad": True,
        "EnvironmentVariables": {"PATH": path, "HOME": home},
        "StandardOutPath": "/dev/null",
        "StandardErrorPath": "/dev/null",
    })

def failed(what, why, hint):
    refuse("autosync::agent::failed", "the agent was not %s: %s" % (what, why), hint)

def domain(what, hint):
    """The launchd domain of this user's agents, `gui/<uid>`."""
    out, err = board.run(programs.uid)
    uid = out["stdout"].strip() if err == None and out["exit"] == 0 else ""
    if uid == "" or not uid.isdigit():
        failed(what, "`id -u` printed no user id", hint)
    return "gui/" + uid

def bootout(target, what, hint):
    _, err = board.run(programs.bootout, target = target)
    if err != None:
        failed(what, "launchctl did not run: %s" % err["message"], hint)

def install(input):
    interval = input.get("interval") or INTERVAL
    found = home()
    hint = "run `board --personal call autosync.install` again; `--dry-run` shows the plist"
    plist = plist_path(found)
    out, err = board.run(programs.plist, stdin = agent(interval, variable("PATH") or "", found))
    if err != None or out["exit"] != 0:
        failed("installed", "plutil could not write the plist: %s" % (err["message"] if err != None else out["stderr"].strip()), hint)
    output = {"plist": plist, "text": out["stdout"], "loaded": False}
    if input.get("dry-run") == True:
        return output
    where = domain("installed", hint)

    # A loaded agent is booted out first, so the new plist is the one read.
    bootout(where + "/" + LABEL, "installed", hint)
    out, err = board.run(programs.write_plist, plist = plist, stdin = agent(interval, variable("PATH") or "", found))
    if err != None or out["exit"] != 0:
        failed("installed", "%s cannot be written: %s" % (plist, err["message"] if err != None else out["stderr"].strip()), hint)
    out, err = board.run(programs.bootstrap, domain = where, plist = plist)
    if err != None or out["exit"] != 0:
        failed("installed", "launchctl bootstrap exited with %s, so no agent is loaded now; the new plist is in place" % (err["code"] if err != None else out["exit"]), hint)
    output["loaded"] = True
    return output

def uninstall(input):
    found = home()
    hint = "run `board --personal call autosync.uninstall` again"
    plist = plist_path(found)
    output = {"plist": plist, "text": "", "loaded": False}
    if input.get("dry-run") == True:
        return output
    where = domain("uninstalled", hint)
    bootout(where + "/" + LABEL, "uninstalled", hint)
    out, err = board.run(programs.remove_plist, plist = plist)
    if err != None or out["exit"] != 0:
        failed("uninstalled", "%s cannot be removed: %s" % (plist, err["message"] if err != None else out["stderr"].strip()), hint)
    output["loaded"] = True
    return output
