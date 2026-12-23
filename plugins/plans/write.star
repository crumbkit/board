# What the capabilities that write share: the refs a record stores, the
# path of a new one and who wrote it.

load("read.star", "spelled")

def resolved(refs):
    """Each of `refs` once, in the spelling that has a file. Board refuses
    one that names nothing, before anything is written. A folder or a mount
    is found without `board.refs`, which reads the whole board, so it is
    asked only about a path that holds nothing, and refuses it."""
    found = {}
    for ref in refs:
        path, mark, fragment = ref.partition("#")
        path = spelled(path)
        if path != "/" and board.get(path, folder = True) == None:
            board.refs(path)
        found[path + mark + fragment] = True
    return list(found)

def own_context(refs):
    """Refuses a decision whose context, the first of the resolved `refs`, is
    in another board that enables this plugin: it belongs in that board."""
    context, mark, fragment = refs[0].partition("#")
    other = board.get(context, folder = True)["board"] if context != "/" else None
    if other == None:
        return
    refuse(
        "plans::decide::other_board",
        "the decision's context, %s, is in the board at %s, which records its own decisions" % (refs[0], other["root"]),
        "run `board -C %s plans decide --refs %s` and add the flags that hold no path as given; give each other path, in --refs or --decides, as that board spells it, or leave it out when that board does not have it; if the decision is this board's own, give a record of this board, or /, as the first --refs" % (
            board.quote(other["root"]) or "<board>",
            board.quote(other["path"] + mark + fragment) or "<ref>",
        ),
    )

# What to add when nothing names who wrote a record, in words an agent can
# copy: an agent outside Claude Code has no local_ session id.
NO_AUTHOR = "add --program and --agent, such as --program claude-code --agent 'release checker', or --person with your name; a session with a local_ id gives --session, or sets BOARD_SESSION"

def author(input, names):
    """The fields of an Actor that `input` gives among `names`; a blank one
    names no one."""
    return {name: input[name] for name in names if input.get(name) != None and input[name].strip() != ""}

def new(folder, now, content):
    """A path in `folder` that holds nothing: the minute of `now` and four
    hexadecimal digits taken from `content`, or the next free ones. The put
    expects none there, so a write that takes the path first makes this
    one's put stale."""
    minute = now[:16].replace("-", "").replace(":", "") + "Z-"
    seed = hash(json.encode(content) + now)
    for step in range(0x10000):
        number = (seed + step) % 0x10000
        digits = "".join(["0123456789abcdef"[(number >> shift) & 15] for shift in (12, 8, 4, 0)])
        path = folder + minute + digits
        if board.get(path) == None:
            return path
    return path
