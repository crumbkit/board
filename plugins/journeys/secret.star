# The journeys plugin's secrets: `run --secret name=value` fills `{name}`
# like `--var`, and the run saves `{name}` in place of the value.

load("outs.star", "file_exists")

LOWER = "abcdefghijklmnopqrstuvwxyz"
DEPTH = 64
NOTE = "This run was given --secret. Pictures and page copies are saved as the page looked; look at each file below before you record this run."

def secrets(pairs):
    """Each `--secret name=value` as name to value, refusing a bad one by its name alone."""
    found = {}
    for pair in pairs:
        name, equals, value = pair.partition("=")
        if not equals or not value or not name or name[0] not in LOWER or name.lstrip(LOWER + "0123456789_"):
            shown = name if equals else None
            refuse("journeys::run::bad_secret", "the --secret %s is not name=value with a value and a name of a-z, 0-9 and _ that starts with a letter" % (shown or "with no ="), "give it as name=value, such as token=<value>", fields = {"name": shown})
        found[name] = value
    return found

def redact(state, found):
    """Puts `{name}` for each secret value, longest first, in every string and
    key of `state`; a part deeper than DEPTH becomes its redacted JSON text."""
    pairs = sorted(found.items(), key = lambda p: -len(p[1]))

    def clean(text):
        for name, value in pairs:
            text = text.replace(value, "{%s}" % name)
        return text

    level = [(state, k) for k in state] if pairs else []
    for _ in range(DEPTH):
        deeper = []
        for holder, key in level:
            item = holder[key]
            if type(item) == "string":
                holder[key] = clean(item)
            elif type(item) == "dict":
                holder[key] = {clean(k): v for k, v in item.items()}
                deeper.extend([(holder[key], k) for k in holder[key]])
            elif type(item) == "list":
                deeper.extend([(item, i) for i in range(len(item))])
        level = deeper
    for holder, key in level:
        holder[key] = clean(holder[key] if type(holder[key]) == "string" else json.encode(holder[key]))

def finish(summary, state, folder, found):
    """The summary, listing the pictures and page copies to look at after a run given a secret."""
    if found:
        files = []
        for step in state["steps"]:
            files.extend(["%s/%s" % (folder, c["file"]) for c in step["checks"] if c.get("file") and c["line"].startswith("shot: ")])
            if file_exists("%s/%s.yml" % (folder, step["id"])):
                files.append("%s/%s.yml" % (folder, step["id"]))
        summary["review"] = {"note": NOTE, "files": files}
    return summary
