# The text of a task's file: a new file's name, and an edit that rewrites
# only the lines of the fields it sets, so every other byte, such as a
# comment, a key order or the body, stays as it is.

# The app that reads a notes repo names a note by the first 60 characters of
# its title's slug, and adds `-note` to a name Windows keeps for a device.
SLUG = 60
RESERVED = ["con", "prn", "aux", "nul"] + [port + str(n) for port in ["com", "lpt"] for n in range(1, 10)]

def slug(title):
    """The name of a task titled `title`, without `.md`: its letters and
    digits in lower case, with `-` for each run of spaces, `_` and `-`."""
    spaced = "".join([" " if c.isspace() or c in "_-" else c for c in title.lower().elems() if c.isalnum() or c.isspace() or c in "_-"])
    name = "-".join(spaced.split())[:SLUG].strip("-")
    if name == "":
        return "untitled"
    return name + "-note" if name in RESERVED else name

def value(held):
    """`held` as a new task writes it: JSON on one line, which is YAML, with
    a space after each comma of a list."""
    if type(held) == "list":
        return "[%s]" % ", ".join([json.encode(each) for each in held])
    return json.encode(held)

def fresh(fields, text):
    """A new task's file: its fields in their order, then its body."""
    head = "".join(["%s: %s\n" % (key, value(held)) for key, held in fields.items()])
    return "---\n%s---\n" % head + ("\n%s\n" % text.rstrip() if text != None else "")

def not_plain(path, why, hint, key = None):
    fields = {"path": path}
    if key != None:
        fields["key"] = key
    refuse("tasks::task::not_plain", "%s %s" % (path, why), hint, fields = fields)

def split(text, path):
    """The lines of `text`, each with its line ending, the index of the line
    that closes its frontmatter, and its line ending."""
    lines = [line + "\n" for line in text.split("\n")]
    lines[-1] = lines[-1][:-1]
    if bare(lines[0].removeprefix("﻿")) != "---":
        not_plain(path, "has no frontmatter", "start it with ---")
    for at in range(1, len(lines)):
        if bare(lines[at]) == "---":
            return lines, at, "\r\n" if lines[0].endswith("\r\n") else "\n"
    not_plain(path, "has no line --- closing its frontmatter", "add one after its last field")

def bare(line):
    return line.rstrip("\r\n")

def with_fields(text, values, path):
    """`text` with the line of each key of `values` set to its value as
    JSON; a missing key goes last, and None removes the key's line. It
    refuses a key whose value is not on one line."""
    lines, end, newline = split(text, path)
    added = []
    for key, held in values.items():
        line = "%s: %s%s" % (key, json.encode(held), newline) if held != None else ""
        found = [at for at in range(1, end) if keyed(lines[at], key)]
        if not found:
            added.append(line)
            continue
        at = found[0]
        kept = lines[at].partition(":")[2].strip()
        continued = at + 1 < end and lines[at + 1][:1] in (" ", "\t")
        if len(found) > 1 or continued or not one_line(kept):
            shape = "twice" if len(found) > 1 else ("with no value" if kept == "" and not continued else "as a block, a list or a tag")
            not_plain(
                path,
                "holds %s %s, and this call rewrites only one line holding one plain value" % (key, shape),
                "make it one line such as `%s: value`, then call again" % key,
                key,
            )
        lines[at] = line
    return "".join(lines[:end] + added + lines[end:])

def with_body(text, body, path):
    """`text` with `body` after its frontmatter; an empty one leaves the
    frontmatter alone."""
    lines, end, newline = split(text, path)
    head = "".join(lines[:end]) + bare(lines[end]) + newline
    body = body.replace("\r\n", "\n").rstrip()
    return head + (newline + body.replace("\n", newline) + newline if body else "")

def keyed(line, key):
    """Whether `line` is the top-level line of `key`."""
    if not line.startswith(key):
        return False
    rest = line[len(key):].lstrip()
    return rest.startswith(":") and (rest == ":" or rest[1].isspace())

def one_line(held):
    """Whether `held` is a value that a line holds on its own: a JSON object
    or list, a quoted string closed on the line, or a plain scalar, then an
    optional comment."""
    if type(json.decode(held, default = None)) in ("dict", "list"):
        return True
    if held == "" or held[0] in "|>[{&*!#":
        return False
    if held[0] not in "\"'":
        return True
    quote = held[0]
    skip = False
    for at in range(1, len(held)):
        if skip:
            skip = False
        elif (quote == "\"" and held[at] == "\\") or (quote == "'" and held[at:at + 2] == "''"):
            skip = True
        elif held[at] == quote:
            rest = held[at + 1:]
            return rest.strip() == "" or (rest[0].isspace() and rest.lstrip().startswith("#"))
    return False
