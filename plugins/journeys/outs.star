# Reading and writing the caller's run folder, through the programs
# plugin.json declares (plugins/journeys/README.md).

NOT_JSON = {"journeys": "not json"}

def read_file(file):
    """The file's text, or None when there is none."""
    out, err = board.run(programs.read, file = file)
    if err != None:
        refuse("journeys::out::unreadable", "%s could not be read: %s" % (file, err["message"]), err["hint"], fields = {"file": file})
    if out["exit"] == 3:
        return None
    if out["exit"] != 0:
        refuse("journeys::out::unreadable", "%s could not be read: %s" % (file, out["stderr"].strip()), "check the folder's permissions", fields = {"file": file})
    return out["stdout"]

def file_exists(file):
    out, err = board.run(programs.exists, file = file)
    return err == None and out["exit"] == 0

def write_file(file, text):
    out, err = board.run(programs.write, file = file, stdin = text)
    if err != None or out["exit"] != 0:
        why = err["message"] if err != None else out["stderr"].strip()
        refuse("journeys::out::unwritable", "%s could not be written: %s" % (file, why), "check that the folder can be written", fields = {"file": file})

def load_run(folder, needed = False):
    text = read_file(folder + "/steps.json")
    if text == None:
        if needed:
            refuse("journeys::out::not_run", "no journey has run into %s: it holds no steps.json" % folder, "run `board call journeys.run --path <journey> --out %s` first" % (board.quote(folder) or "<folder>"), fields = {"out": folder})
        return None
    state = json.decode(text, default = NOT_JSON)
    if state == NOT_JSON or type(state) != "dict" or "steps" not in state or "journey" not in state:
        refuse("journeys::out::not_run", "%s/steps.json is not a journey run's" % folder, "give the folder a journeys run wrote", fields = {"out": folder})
    return state

def blob_of(file):
    """The git blob id of the file, or None when it cannot be read."""
    out, err = board.run(programs.hash, file = file)
    if err != None or out["exit"] != 0:
        return None
    return out["stdout"].strip()

def ratio_of(folder, name):
    """The share of pixels that differ, from <shot>.diff.json, which the
    agent's browser tool writes; None when it is missing or unreadable."""
    text = read_file("%s/%s.diff.json" % (folder, name))
    if text == None:
        return None
    found = json.decode(text, default = NOT_JSON)
    if type(found) != "dict" or type(found.get("ratio")) not in ("int", "float"):
        return None
    return found["ratio"]

def hashed(file):
    """The git blob id of the file, refusing when git cannot give one."""
    blob = blob_of(file)
    if blob == None:
        refuse("journeys::out::unreadable", "%s could not be hashed with git hash-object" % file, "check that git is installed and the file can be read", fields = {"file": file})
    return blob

def _lines(text):
    lines = text.split("\n")
    if lines and lines[-1] == "":
        lines = lines[:-1]
    return lines

def snapshot_diff(before, after, old, new):
    """A unified diff with no context lines from the snapshot `before`,
    named `old`, to `after`, named `new`, as one hunk that replaces the
    lines between their common start and their common end; None when they
    are the same."""
    a = _lines(before)
    b = _lines(after)
    if a == b:
        return None
    start = 0
    for n in range(min(len(a), len(b))):
        if a[n] != b[n]:
            break
        start = n + 1
    end = 0
    for n in range(min(len(a), len(b)) - start):
        if a[len(a) - 1 - n] != b[len(b) - 1 - n]:
            break
        end = n + 1
    removed = a[start:len(a) - end]
    added = b[start:len(b) - end]
    first = [start if len(part) == 0 else start + 1 for part in (removed, added)]
    lines = ["--- " + old, "+++ " + new, "@@ -%d,%d +%d,%d @@" % (first[0], len(removed), first[1], len(added))]
    lines.extend(["-" + line for line in removed])
    lines.extend(["+" + line for line in added])
    return "\n".join(lines) + "\n"
