# What `dated` lists: the open tasks a day brings, which are those whose
# defer ended since a date and those due today or before.

load("dates.star", "ends", "plus", "start")
load("mounts.star", "listed", "missing", "scope")
load("read.star", "SHOWN", "grow", "scan", "unreadable")
load("repos.star", "logical")

def dated(input):
    clock = board.clock()
    today = clock["today"]
    since = input.get("since") or plus(today, -1)
    if start(since) == None:
        refuse(
            "tasks::dated::since_not_a_date",
            "--since %s is not a date" % since,
            "give a real date as YYYY-MM-DD, such as %s" % today,
            fields = {"since": since},
        )
    if since > today:
        refuse(
            "tasks::dated::since_after_today",
            "--since %s is after today, %s" % (since, today),
            "give a date on or before today, or leave --since out to list what came back today",
            fields = {"since": since, "today": today},
        )
    scanned = scan()
    repos = listed(scanned)
    roots = scope(repos, input.get("repo"), input.get("remote"))
    grown = grow(scanned, roots)
    tasks = grown["tasks"]
    sections = {"came_back": [], "due_today": [], "overdue": []}
    for path in sorted(tasks, key = lambda each: (grown["boards"][each], tasks[each]["title"], each)):
        body = tasks[path]
        if body["status"] != "open":
            continue
        due = body.get("due")
        back = ends(body, clock)
        if due != None and due < today:
            sections["overdue"].append(path)
        elif due == today:
            sections["due_today"].append(path)
        elif back != None and since < back and back <= today:
            sections["came_back"].append(path)
    found = {
        name: {"tasks": [entry(grown, path) for path in paths[:SHOWN]], "total": len(paths)}
        for name, paths in sections.items()
    }
    found["unreadable"] = unreadable(sorted(grown["unreadable"].items()))
    found["unreadable_repos"] = missing(repos, input.get("repo"), input.get("remote"))
    return found

def entry(grown, path):
    body = grown["tasks"][path]
    mount = grown["boards"][path]
    return {
        "repo": mount,
        "path": path,
        "title": body["title"],
        "due": body.get("due"),
        "defer": body.get("defer"),
        "context": [logical(mount, each) for each in body.get("context") or []],
    }
