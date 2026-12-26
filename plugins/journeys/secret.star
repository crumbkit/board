# The journeys plugin's secrets: `run --secret name=value` fills `{name}`
# like `--var`, and the run saves `{name}` in place of the value.

load("outs.star", "file_exists")

LOWER = "abcdefghijklmnopqrstuvwxyz"
DEPTH = 64
OUTPUT = ("got", "vars")
KEEP = ("journey", "changes", "journey_blob", "uses", "pin", "started", "finished", "verdict", "id", "from", "cause", "looks", "look", "pinned", "ratio", "status", "ms")
NOTE = "This run was given --secret. Pictures and page copies are saved as the page looked; look at each file below before you record or pin this run."

def secrets(pairs):
    """Each `--secret name=value` as name to value, refusing a bad one by its name alone."""
    found = {}
    for pair in pairs:
        name, equals, value = pair.partition("=")
        shown = name if equals and name and name[0] in LOWER and not name.lstrip(LOWER + "0123456789_") else None
        if not shown or not value:
            refuse("journeys::run::bad_secret", "the --secret %s is not name=value with a value and a name of a-z, 0-9 and _ that starts with a letter" % (shown or ("with no =" if not equals else "with no name" if not name else "with a bad name")), "give it as name=value, such as token=<value>", fields = {"name": shown})
        found[name] = value
    return found

def redact(state, found):
    """Puts `{name}` for each secret value, longest first, in each string and number
    of `state` outside the KEEP fields; a part deeper than DEPTH becomes redacted JSON.
    A value under an OUTPUT field came from a command's output, so its dict keys are
    cleaned too and its fields are never KEEP; the run's own field names stay whole."""
    pairs = sorted([(n, w) for n, v in found.items() for w in (v, json.encode(v)[1:-1], json.decode('"%s"' % v, default = v), json.encode(json.decode('"%s"' % v, default = v))[1:-1])], key = lambda p: -len(p[1]))

    def clean(text):
        for name, value in pairs:
            text = text.replace(value, "{%s}" % name)
        return text

    level = [(state, k, False) for k in state] if pairs else []
    for _ in range(DEPTH):
        deeper = []
        for holder, key, output in [e for e in level if e[2] or e[1] not in KEEP]:
            item = holder[key]
            if type(item) in ("string", "int", "float"):
                holder[key] = clean(item) if type(item) == "string" else (item if clean(str(item)) == str(item) else clean(str(item)))
            elif type(item) == "dict":
                item.update([(clean(k), item.pop(k)) for k in list(item)] if output else [])
                deeper.extend([(item, k, output or key in OUTPUT) for k in item])
            elif type(item) == "list":
                deeper.extend([(item, i, output or key in OUTPUT) for i in range(len(item))])
        level = deeper
    for holder, key, _ in level:
        holder[key] = clean(holder[key] if type(holder[key]) == "string" else json.encode(holder[key]))

def finish(summary, state, folder, found):
    """The summary, listing the pictures and page copies to look at after a run given a secret."""
    if found:
        files = []
        for step in state["steps"]:
            files.extend(["%s/%s" % (folder, f) for c in step["checks"] for f in [c.get("file"), c.get("diff")] if f and file_exists("%s/%s" % (folder, f))])
            if file_exists("%s/%s.yml" % (folder, step["id"])):
                files.append("%s/%s.yml" % (folder, step["id"]))
        summary["review"] = {"note": NOTE, "files": list({f: None for f in files}.keys())}
    return summary
