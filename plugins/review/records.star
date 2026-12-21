# The records the review plugin reads and the helpers every part of it
# shares.

BRIEF = "review/brief/v1"
REPORT = "review/report/v1"

# The codes Board gives a record degraded only by what the tree around it
# holds, such as a reference to a record that is gone, which still reads.
TREE_CODES = [
    "board::ref::dangling",
    "board::ref::unreadable",
    "board::ref::wrong_type",
    "board::ref::through_mount",
]

HEX = "0123456789abcdef"

# How many uncovered commits a refusal names, and how much of a program's
# output a failure carries.
SHOWN = 20
TAIL = 4096

SEVERITIES = ("high", "medium", "low")

def tail(text, length = TAIL):
    return text[-length:] if len(text) > length else text

def _is_commit(text):
    return type(text) == "string" and 40 <= len(text) and len(text) <= 64 and text.lstrip(HEX) == ""

def is_range(text):
    if type(text) != "string":
        return False
    parts = text.split("..")
    return len(parts) == 2 and _is_commit(parts[0]) and _is_commit(parts[1])

def readable(row):
    """Whether Board reads the record whole, or degraded only by the tree."""
    return row != None and type(row["body"]) == "dict" and (row["degraded"] == None or row["degraded"] in TREE_CODES)

def own_record(path, record_type):
    """The readable record of `record_type` at `path` in the board's own
    tree, as `board.records` gives it, else None. A record reached through a
    mount is left out: a mounted board's tree can come from anyone."""
    folder = path[:path.rfind("/")]
    for row in board.records(type = record_type, under = folder):
        if row["path"] == path and row["repo"] == "worktree" and readable(row):
            return row
    return None

def not_found(area, path, record_type, where = "in the board's own tree"):
    refuse(
        "review::%s::not_found" % area,
        "no valid %s is %s at %s; `board get %s` and `board check` show what is there, and README.md says what the record holds" % (record_type, where, path, board.quote(path) or "<path>"),
        fields = {"path": path},
    )

def named_findings(path, findings):
    """Each of the `findings` of the report at `path` with its name: its `id`,
    or `f1` for the first, `f2` for the second and so on when it has none. The
    first finding with an id keeps it. A finding whose name another has goes
    by that name and the first of -2, -3 and so on that is free, and a warning
    says which finding the name means."""
    holders = {}
    for at, each in enumerate(findings):
        if "id" in each:
            holders.setdefault(each["id"], at)
    named = []
    for at, each in enumerate(findings):
        wanted = each.get("id", "f%d" % (at + 1))
        name = wanted
        for suffix in range(2, len(findings) + 2):
            if holders.setdefault(name, at) == at:
                break
            name = "%s-%d" % (wanted, suffix)
        if name != wanted:
            holder = holders[wanted] + 1
            print("finding %d of %s goes by %s, since finding %d has the id %s; a reference to %s means finding %d" % (at + 1, path, name, holder, wanted, wanted, holder))
        named.append((name, each))
    return named
