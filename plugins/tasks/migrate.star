# Rewrites tasks/task/v2 tasks as tasks/task/v3, which has no `kind` and
# takes `refs`.

load("lines.star", "with_fields")
load("mounts.star", "named")
load("read.star", "SHOWN", "placed")
load("repos.star", "TASK", "TASK_V2", "notes", "once")

# The most project tasks a refusal or a listing names.
SHOWN_PROJECTS = 20

# The most tasks one commit rewrites; Board takes at most 1,000 writes from
# one call.
MOST = 500

def old(roots):
    """The v2 tasks of each of `roots` by path, and every v2 project task
    in them, which no call makes v3."""
    tasks = {at: {} for at in roots}
    projects = []
    for row in board.records(type = TASK_V2):
        if row["board"] not in tasks or not placed(row["board"], row["path"]) or type(row["body"]) != "dict":
            continue
        if row["body"].get("kind") == "project":
            projects.append(row["path"])
        else:
            tasks[row["board"]][row["path"]] = row["body"]
    return tasks, projects

def rewrite(paths):
    """Queues each of `paths` as v3, changing only the lines of `$type` and
    `kind`."""
    for path in paths:
        record = board.get(path)
        board.put(path, text = with_fields(record["text"], {"$type": TASK, "kind": None}, path), expect = record["blob"])

def migrate(input):
    found = notes()
    if input.get("repo") != None:
        roots = [named(found, input["repo"])]
    else:
        roots = ["/"] + [at for at in once(found) if at != "/"]
    tasks, projects = old(roots)
    yes = input.get("yes") == True
    if yes and projects:
        refuse(
            "tasks::migrate::project_task",
            "%d project tasks are %s, such as %s, and each must become a project record before the tasks move to v3; nothing was written" % (
                len(projects),
                TASK_V2,
                ", ".join(projects[:SHOWN_PROJECTS]),
            ),
            "this Board cannot migrate a project task; migrate them with Board 0.1.12 or older: run its `board projects migrate --out <path>`, edit the proposal and apply it with `board projects migrate --plan <path> --yes`, which turns each project task into a project record; then run this again",
            fields = {"projects": projects[:SHOWN_PROJECTS], "projects_total": len(projects)},
        )
    repos = []
    for at in roots:
        refused = None
        wrote = 0
        if yes and input.get("repo") != None:
            paths = list(tasks[at])[:MOST]
            rewrite(paths)
            wrote = len(paths)
        elif yes:
            # One call commits to one repo, so each batch is a call of its
            # own, and a repo that refuses one leaves the others to land.
            for _ in range(0, len(tasks[at]), MOST):
                out, refused = board.call("tasks.migrate", {"repo": at, "yes": True})
                if refused != None:
                    break
                wrote += out["repos"][0]["wrote"]
        repos.append({
            "repo": at,
            "tasks": [{"path": path, "record": as_v3(body)} for path, body in list(tasks[at].items())[:SHOWN]],
            "total": len(tasks[at]),
            "wrote": wrote,
            "refused": {"code": refused["code"], "message": refused["message"]} if refused != None else None,
        })
    return {
        "repos": repos,
        "projects": projects[:SHOWN_PROJECTS],
        "projects_total": len(projects),
        "wrote": any([each["wrote"] > 0 for each in repos]),
        "unchanged": not any([each["total"] > 0 for each in repos]),
    }

def as_v3(body):
    record = {key: value for key, value in body.items() if key != "kind"}
    record["$type"] = TASK
    return record
