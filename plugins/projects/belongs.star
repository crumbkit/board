# What belongs to a project: the trees of the root tasks it lists, every
# record under its folder, and every record anywhere whose references name
# it. `list` counts these and `show` lists them.

load("read.star", "TASK", "TASK_V2", "logical", "walk")

QUESTIONS = ["plans/question/v1", "plans/question/v2", "plans/question/v3"]
ANSWERS = ["plans/answer/v1", "plans/answer/v2", "plans/answer/v3"]
DECISION = "plans/decision/v1"

# Body fields read by `list` (counts and `last_activity` only) vs `show`.
LIST_TASK_FIELDS = ["status", "parent"]
SHOW_TASK_FIELDS = ["title", "status", "owner", "due", "parent"]
LIST_ANSWER_FIELDS = ["question", "words", "answered"]
SHOW_ANSWER_FIELDS = ["question", "choice", "words", "answered"]
LIST_FIELDS = ["status", "question", "asked", "decided", "words", "answered"]
SHOW_FIELDS = [
    "status",
    "question",
    "asked",
    "by",
    "options",
    "recommendation",
    "why",
    "blocks",
    "decision",
    "decided",
    "choice",
    "words",
    "answered",
]

# How many paths each batched `board.records(paths = ...)` query names.
PATH_CHUNK = 500

# The folder that the plans plugin files a record of each type in, by the
# type without its version.
FILED = {"plans/question": "/questions/", "plans/answer": "/answers/", "plans/decision": "/decisions/"}

def text(body, key):
    value = body.get(key) if type(body) == "dict" else None
    return value if type(value) == "string" else None

def utc(value):
    """`value`, a time at any offset, in UTC to the second, or None when it
    is no time."""
    if type(value) != "string":
        return None
    at = time.moment(value)
    return time.utc(at) if at != None else None

def records_by_paths(paths, fields):
    """The indexed records at `paths`, keyed by logical path, fetched in
    chunks with only `fields` projected."""
    found = {}
    ordered = sorted(paths)
    for start in range(0, len(ordered), PATH_CHUNK):
        for row in board.records(paths = ordered[start:start + PATH_CHUNK], fields = fields):
            found[row["path"]] = row
    return found

def scan(for_list = False, mount = None):
    """What every project's sections read once: each task of either format
    with its children by title, and each question that an answer names, with
    those answers. When `mount` is given, boards that cannot hold or refer
    to projects in `mount` are skipped."""
    allowed = None if mount == None else (["/"] if mount == "/" else ["/", mount])
    tasks = {}
    task_fields = LIST_TASK_FIELDS if for_list else SHOW_TASK_FIELDS
    for row in board.records(type = [TASK, TASK_V2], fields = task_fields):
        if allowed != None and row["board"] not in allowed:
            continue
        if row["type"] == TASK_V2 and not reads_v2(row):
            continue
        body = row["body"] if type(row["body"]) == "dict" else {}
        parent = text(body, "parent")
        tasks[row["path"]] = {
            "type": row["type"],
            "board": row["board"],
            "title": text(body, "title"),
            "status": text(body, "status"),
            "owner": body.get("owner") if type(body.get("owner")) == "dict" else None,
            "due": text(body, "due"),
            "parent": logical(row["board"], parent) if parent != None else None,
            "code": unread(row),
        }
    # A v2 task's parent in another board is not followed.
    for task in tasks.values():
        above = tasks.get(task["parent"])
        if task["type"] == TASK_V2 and above != None and above["board"] != task["board"]:
            task["parent"] = None
    children = {}
    for path in sorted(tasks, key = lambda each: (tasks[each]["title"] or "", each)):
        parent = tasks[path]["parent"]
        if parent in tasks and parent != path:
            children.setdefault(parent, []).append(path)
    answered = {}
    answers = {}
    answer_fields = LIST_ANSWER_FIELDS if for_list else SHOW_ANSWER_FIELDS
    for row in board.records(type = ANSWERS, fields = answer_fields):
        if allowed != None and row["board"] not in allowed:
            continue
        answers[row["path"]] = row
        question = text(row["body"], "question")
        if question != None:
            answered.setdefault(logical(row["board"], question), []).append(row)
    return {"tasks": tasks, "children": children, "answered": answered, "answers": answers}

def reads_v2(row):
    """Whether the trees hold the v2 task `row`, as the tasks plugin reads
    one: a Markdown file under a `tasks/` folder that Board reads whole."""
    return row["path"].endswith(".md") and "/tasks/" in row["path"] and unread(row) == None

def task_row(tasks, path, depth, parent):
    task = tasks[path]
    return {
        "path": path,
        "title": task["title"],
        "status": task["status"],
        "depth": depth,
        "parent": parent,
        "code": task["code"],
        "claimed_by": task["owner"],
        "due": task["due"],
    }

def broken(path, code):
    """A root task that cannot be read."""
    return {
        "path": path,
        "title": None,
        "status": None,
        "depth": 0,
        "parent": None,
        "code": code,
        "claimed_by": None,
        "due": None,
    }

def tree_rows(scanned, listed, belonging):
    """The rows of each listed root's tree, each a (path, code) pair, then of
    each task in `belonging` that no other of them sits under, each with
    its subtree. A task is listed once, where it first appears."""
    tasks = scanned["tasks"]
    rows = []
    seen = {}
    for path, code in listed:
        if path in seen:
            continue
        if code != None or path not in tasks:
            seen[path] = True
            rows.append(broken(path, code or "projects::task::unreadable"))
            continue
        for at, depth, parent in walk([path], scanned["children"], seen):
            rows.append(task_row(tasks, at, depth, parent if depth > 0 else None))
    for path in sorted(belonging):
        if path in seen or under(tasks, path, belonging):
            continue
        for at, depth, parent in walk([path], scanned["children"], seen):
            rows.append(task_row(tasks, at, depth, parent if depth > 0 else None))
    return rows

def under(tasks, path, belonging):
    """Whether a task above the one at `path` is in `belonging`."""
    at = tasks[path]["parent"]
    passed = {}
    for _ in range(len(tasks)):
        if at == None or at not in tasks or at in passed:
            return False
        if at in belonging:
            return True
        passed[at] = True
        at = tasks[at]["parent"]
    return False

def unread(row):
    """Board's code for a record it cannot read, or None for one it reads
    whole, as it reads a record whose only fault is a broken reference."""
    code = row["degraded"]
    return code if code not in TREE_CODES else None

def prefetch(scanned, projects, for_list = False):
    """Fetches each project's references, its folder's projected records,
    and every unique non-task incoming referrer across `projects` once."""
    fields = LIST_FIELDS if for_list else SHOW_FIELDS
    refs_by = {}
    under_by = {}
    need = {}
    for held in projects:
        path = held["path"]
        folder = path[:-len(".md")]
        refs = board.refs(path)
        refs_by[path] = refs
        under = board.records(under = folder, fields = fields)
        under_by[path] = under
        in_folder = {row["path"]: True for row in under}
        for incoming in refs["to"]:
            target = incoming["path"]
            if target == None or target == path or target in in_folder or target in scanned["tasks"] or target in scanned["answers"]:
                continue
            need[target] = True
    records = records_by_paths(need.keys(), fields) if need else {}
    return {"refs": refs_by, "under": under_by, "records": records}

def gather(scanned, held, prefetched = None, for_list = False):
    """Everything that belongs to the project `held`, in sections."""
    body = held["body"]
    fields = LIST_FIELDS if for_list else SHOW_FIELDS
    folder = held["path"][:-len(".md")]
    if prefetched != None:
        refs = prefetched["refs"][held["path"]]
        under = prefetched["under"][held["path"]]
    else:
        refs = board.refs(held["path"])
        under = board.records(under = folder, fields = fields)
    outgoing = {each["pointer"]: each for each in refs["from"] if not each["link"]}
    listed = []
    for index, stored in enumerate(body.get("tasks", [])):
        out = outgoing.get("/tasks/%d" % index)
        listed.append((logical(held["board"], stored), out["code"] if out != None else None))
    found = {}
    for row in under:
        found[row["path"]] = {"type": row["type"], "body": row["body"], "pointers": [], "member": True, "board": held["board"], "code": unread(row)}
    incoming_records = prefetched["records"] if prefetched != None else None
    if incoming_records == None:
        need = {}
        for incoming in refs["to"]:
            path = incoming["path"]
            if path == None or path == held["path"] or path in found or path in scanned["tasks"] or path in scanned["answers"]:
                continue
            need[path] = True
        incoming_records = records_by_paths(need.keys(), fields) if need else {}
    for incoming in refs["to"]:
        path = incoming["path"]
        if path == None or path == held["path"]:
            continue
        if path in found:
            found[path]["pointers"] = incoming["pointers"]
            continue
        if path in scanned["tasks"]:
            found[path] = {"type": scanned["tasks"][path]["type"], "body": None, "pointers": incoming["pointers"], "member": False, "board": None, "code": None}
            continue
        record = scanned["answers"].get(path) or incoming_records.get(path)
        if record == None and not for_list:
            record = board.get(path)
        found[path] = {
            "type": record["type"] if record != None else None,
            "body": record["body"] if record != None else None,
            "pointers": incoming["pointers"],
            "member": record != None and filed(held, path, record["type"]),
            "board": None,
            "code": unread(record) if record != None else None,
        }

    # An answer names its question alone, so one the plans plugin filed is
    # found through the question.
    for path in [path for path, each in found.items() if each["type"] in QUESTIONS]:
        for row in scanned["answered"].get(path, []):
            if row["path"] not in found and filed(held, row["path"], row["type"]):
                found[row["path"]] = {"type": row["type"], "body": row["body"], "pointers": [], "member": True, "board": row["board"], "code": unread(row)}
    gathered = sections(scanned, held, listed, found, for_list = for_list)
    gathered["outgoing"] = outgoing
    return gathered

def filed(held, path, kind):
    """Whether the plans plugin filed the record of type `kind`, None for a
    file that claims no type, at `path`: in
    its type's own folder at the root of this board or of the board that
    holds the project `held`. Such a record belongs to a project it names as
    one under the project's folder does."""
    folder = FILED.get(kind.rpartition("/")[0]) if type(kind) == "string" else None
    return folder != None and (path.startswith(folder) or path.startswith(logical(held["board"], folder)))

def sections(scanned, held, listed, found, for_list = False):
    tasks = {}
    questions = []
    decisions = []
    answers = []
    records = []
    stamps = []
    for path in sorted(found):
        each = found[path]
        kind = each["type"]
        body = each["body"] if type(each["body"]) == "dict" else {}
        if each["member"] and (kind in QUESTIONS or kind in ANSWERS or kind == DECISION):
            stamp = utc(body.get("decided") or body.get("answered") or body.get("asked"))
            if stamp != None:
                stamps.append(stamp)
        if kind == "projects/project/v1" and not each["member"]:
            continue
        elif kind == TASK:
            tasks[path] = True
        elif kind in QUESTIONS and body.get("status") == "open" and text(body, "question") != None and path not in scanned["answered"]:
            questions.append(question_row(path, body))
        elif kind == DECISION and each["member"]:
            decisions.append({
                "path": path,
                "decision": text(body, "decision"),
                "decided": text(body, "decided"),
                "by": body.get("by") if type(body.get("by")) == "dict" else None,
                "utc": utc(body.get("decided")),
            })
        elif kind in ANSWERS and each["member"] and text(body, "words") != None and utc(body.get("answered")) != None:
            answers.append({
                "path": path,
                "question": text(body, "question"),
                "option": text(body, "choice"),
                "text": text(body, "words"),
                "answered": utc(body.get("answered")),
                "board": each["board"],
            })
        else:
            records.append({"path": path, "type": kind, "pointers": each["pointers"], "code": each["code"]})
    if not for_list:
        missing_questions = {}
        for answer in answers:
            asked = answer["question"]
            mount = answer["board"]
            if asked != None and asked.startswith("/"):
                qpath = logical(mount, asked)
                if qpath not in found:
                    missing_questions[qpath] = True
        fetched_questions = records_by_paths(missing_questions.keys(), ["question"]) if missing_questions else {}
        for answer in answers:
            asked = answer["question"]
            mount = answer.pop("board")
            if asked != None and asked.startswith("/"):
                qpath = logical(mount, asked)
                record = found.get(qpath) or fetched_questions.get(qpath)
                if record == None:
                    record = board.get(qpath)
                answer["question"] = text(record["body"], "question") if record != None and record["type"] in QUESTIONS else None
            else:
                answer["question"] = None
    decisions = sorted(decisions, key = lambda each: each["utc"] or "", reverse = True)
    for decision in decisions:
        decision.pop("utc")
    return {
        "tasks": tree_rows(scanned, listed, tasks),
        "listed": listed,
        "questions": sorted(questions, key = lambda each: (each["asked"] or "", each["path"])),
        "decisions": decisions,
        "answers": sorted(answers, key = lambda each: each["answered"], reverse = True),
        "records": records,
        "last_activity": max(stamps) if stamps else None,
    }

def question_row(path, body):
    by = body.get("by") if type(body.get("by")) == "dict" else {}
    return {
        "path": path,
        "question": text(body, "question"),
        "asked": text(body, "asked"),
        "session": text(by, "session"),
        "person": text(by, "person"),
        "options": body.get("options", []),
        "recommendation": text(body, "recommendation"),
        "why": text(body, "why"),
        "blocks": text(body, "blocks"),
    }

def counts(gathered, children):
    rows = gathered["tasks"]
    return {
        "children": children,
        "tasks": len(gathered["listed"]),
        "tasks_open": len([row for row in rows if row["status"] != None and row["status"] not in ["done", "dropped"]]),
        "tasks_done": len([row for row in rows if row["status"] == "done"]),
        "questions": len(gathered["questions"]),
        "decisions": len(gathered["decisions"]),
        "answers": len(gathered["answers"]),
        "records": len(gathered["records"]),
    }
