# The boards autosync keeps in step: their records, the directory each names
# on this Mac, and the checks before one is fetched, that it is a checkout of
# its own and that it pushes only to URLs its record allows.

BOARDS = "/autosync/boards/"
TYPE = "autosync/board/v1"

# What a branch, a remote or a ref name may hold, as the programs that take
# one admit it.
NAME = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789._/-"

def variable(name):
    """`name` from Board's environment, `HOME` or `PATH`, or None."""
    out, err = board.run(programs.printenv, variable = name)
    if err != None or out["exit"] != 0:
        return None
    return out["stdout"].rstrip("\n")

def home():
    """The owner's home, which a record's `~/` and the fingerprints file are
    under."""
    found = variable("HOME")
    if found == None or not found.startswith("/"):
        refuse(
            "autosync::state::no_home",
            "HOME is not set to an absolute directory, so autosync cannot find a board or a file under ~/",
            "run board with HOME set to your home directory",
        )
    return found.rstrip("/")

def records():
    """Every record under /autosync/boards/ in this board, with its name, in
    path order."""
    found = board.records(type = TYPE, under = BOARDS.rstrip("/"))
    return [
        (each["path"][len(BOARDS):], each)
        for each in found
        if each["board"] == "/" and each["path"].startswith(BOARDS)
    ]

def plain(text):
    """Whether `text` is a name the programs admit: only NAME's characters,
    not starting with `-`."""
    return text != "" and not text.startswith("-") and all([c in NAME for c in text.elems()])

def directory(named, home):
    """The absolute directory a record's `path` names, under `home` for
    `~/`, without empty segments; None when it holds a `.` or `..` segment,
    which no program takes."""
    if named.startswith("~/"):
        named = home + "/" + named[2:]
    segments = [segment for segment in named.split("/") if segment != ""]
    if "." in segments or ".." in segments or not named.startswith("/"):
        return None
    return "/" + "/".join(segments)

def checkout(path):
    """None when `path` is the top of its own git checkout and either no
    checkout holds its parent or the nearest one that does ignores its
    folder and tracks nothing under it; else `missing`, or `nested` for
    anything else, including when git fails or a program exits with a code
    autosync does not expect."""
    out, err = board.run(programs.checkout, directory = path)
    if err != None:
        return "nested"
    if out["exit"] == 3:
        return "missing"
    lines = out["stdout"].split("\n")
    if out["exit"] != 0 or len(lines) < 3:
        return "nested"
    here, top, parent = lines[0], lines[1], lines[2]
    if top == "" or top != here or parent not in ("alone", "ignored"):
        return "nested"
    return None

def push_urls(path, branch):
    """The remote `branch` follows and each URL git would push it to, with
    `pushInsteadOf` applied, or (None, []) when it follows none."""
    out, err = board.run(programs.push_urls, directory = path, branch = branch)
    if err != None or out["exit"] != 0:
        return None, []
    lines = [line for line in out["stdout"].split("\n") if line != ""]
    if not lines:
        return None, []
    return lines[0], lines[1:]

def scp_like(url):
    """`[user@]host:path`, git's scp-like form, as (authority, path), or
    None for a URL that is not one, such as a local path."""
    if url.startswith("/") or url.startswith(".") or ":" not in url:
        return None
    authority, path = url.split(":", 1)
    if "/" in authority:
        return None
    return authority, path.lstrip("/")

def normalised(url):
    """`url` in one form for comparison: no scheme, no user or password, the
    host in lower case, and no `.git` suffix or trailing slash, so
    `git@host:o/r.git`, `ssh://git@host/o/r` and `https://user:token@host/o/r/`
    are all `host/o/r`. A local path keeps its path."""
    url = url.strip()
    scp = scp_like(url)
    if "://" in url:
        scheme, rest = url.split("://", 1)
        parts = rest.split("/", 1)
        authority, path = parts[0], parts[1] if len(parts) == 2 else ""
        if scheme == "file":
            joined = "/" + path
        else:
            joined = authority.rsplit("@", 1)[-1].lower() + "/" + path
    elif scp != None:
        joined = scp[0].rsplit("@", 1)[-1].lower() + "/" + scp[1]
    else:
        joined = url
    trimmed = joined.rstrip("/")
    if trimmed.endswith(".git"):
        trimmed = trimmed[:-len(".git")]
    return trimmed.rstrip("/").replace("//", "/")

def refused_urls(urls, origins):
    """Each of `urls` not among `origins` once both are normalised, without
    its credentials."""
    allowed = [normalised(origin) for origin in origins]
    return [normalised(url) for url in urls if normalised(url) not in allowed]
