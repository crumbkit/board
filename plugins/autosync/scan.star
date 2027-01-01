# The gitleaks scan of exactly the commits a push sends, their messages and
# the paths they touch, and the checks around it: that the trusted gitleaks
# is new enough, and that the board holds no gitleaks file that could let a
# secret through. Both scans ignore `gitleaks:allow`, so only the
# fingerprints file on this Mac lets a finding through, and only a finding in
# a file's content. Every gitleaks runs from its trusted path, never from
# `PATH`, in an empty directory, without GITLEAKS_CONFIG.

# The oldest gitleaks whose `stdin` numbers lines from the start of its
# input.
OLDEST = (8, 27, 0)

# The files gitleaks reads from the root of the repository it scans, either
# of which could let a secret through.
BOARD_CONFIG = [".gitleaks.toml", ".gitleaksignore"]

# The fingerprints file, under the home.
FINGERPRINTS = ".config/board/autosync/gitleaksignore"

# The exit gitleaks is told to give for a finding.
FOUND = 3

# The first line of every `gitleaks stdin` input, so an input that starts
# like a file type gitleaks skips is still read.
LEAD = "board"

# The most characters of the input one window holds, and the fewest two
# neighbouring windows share, so a match up to OVERLAP long is whole in one
# window. gitleaks reads stdin in fragments that end at a blank line, and
# each window ends with one.
WINDOW = 20000
OVERLAP = 12000

# The scans of messages and paths in one call cost at most MAX_INPUT, counted
# across every board the call scans: each character of commit listing and
# commit objects they read costs 1, and each message line or path they scan
# costs LINE_COST more. Starlark frees nothing during a call, and a call's
# memory has no cap, so every board the call scans adds to one call's memory,
# and a call that exhausted memory would end the command and every board's
# round. MAX_INPUT bounds that memory. One board's dry run filled the 64 MiB
# heap that Board capped a call at before it moved to upstream Starlark, at a
# cost of about 9,500,000, measured on 9 December 2026 with lines of 40, 200
# and 800 characters, so MAX_INPUT keeps a call's scans to about two thirds of that
# memory: about 9,000 commits whose commits carry short messages and few
# paths. A board whose scan would pass what is left stops with scan_error,
# before it reads the messages when their size alone passes it, and the
# boards after it still have their rounds. What a stopped scan read stays in
# memory, so half of it is taken from what is left.
MAX_INPUT = 6000000
LINE_COST = 64

def budget():
    """What one call's scans of messages and paths may still cost, which
    every board's scan in the call takes from."""
    return {"left": MAX_INPUT}

def take(budget, cost):
    """Takes `cost` from `budget`, leaving at least 0."""
    budget["left"] = max(0, budget["left"] - cost)

# What stands for a line of only spaces, tabs and carriage returns, so the
# only blank lines gitleaks sees end windows.
BLANK = "`"

def version(text):
    """`8.30.1`, or `v8.30.1`, as three numbers, or None."""
    parts = text.strip().lstrip("v").split(".", 2)
    if len(parts) != 3:
        return None
    numbers = []
    for part in parts:
        digits = ""
        for c in part.elems():
            if not c.isdigit():
                break
            digits += c
        if digits == "":
            return None
        numbers.append(int(digits))
    return tuple(numbers)

def scanner():
    """None when the trusted gitleaks can scan, else why it cannot."""
    out, err = board.run(programs.gitleaks_version)
    if err != None or out["exit"] != 0:
        return "gitleaks is not installed at its trusted path, Homebrew's prefix"
    found = version(out["stdout"])
    if found == None or found < OLDEST:
        return "gitleaks %s is older than 8.27.0" % out["stdout"].strip()
    return None

def board_config(path, commit):
    """The first gitleaks file the board holds, in the tree at `commit` or
    in the working tree, or None."""
    out, err = board.run(programs.gitleaks_files, directory = path, commit = commit)
    if err != None or out["exit"] != 0:
        return BOARD_CONFIG[0]
    held = [line for line in out["stdout"].split("\n") if line in BOARD_CONFIG]
    return held[0] if held else None

def failure(err, out, what):
    """Why a scan said nothing, from a program's `(out, err)`."""
    if err != None:
        if err["code"] == "board::plugin::program_timeout":
            return "%s ran past its deadline" % what
        return "%s did not start" % what
    return "%s exited with %s" % (what, out["exit"])

def report(text):
    """The findings of gitleaks's JSON report, or None when it is not a list
    of findings."""
    found = json.decode(text, default = None)
    if type(found) != "list":
        return None
    for each in found:
        if type(each) != "dict" or type(each.get("RuleID")) != "string" or type(each.get("StartLine")) != "int":
            return None
    return found

def diffs(path, range, fingerprints):
    """The findings in what the commits `range` names change in files, from
    `gitleaks git`, with the fingerprint that lets each through, or a
    failure. `--text --no-textconv` shows every file as text whatever a
    `.gitattributes` says, and `--diff-merges=first-parent` shows what each
    merge changed, so a merge resolved by hand is scanned."""
    options = range + " --text --no-textconv --diff-merges=first-parent"
    out, err = board.run(programs.scan_diffs, board = path, range = options, fingerprints = fingerprints)
    if err != None or out["exit"] not in (0, FOUND):
        return None, failure(err, out, "gitleaks")
    if out["exit"] == 0:
        return [], None
    found = report(out["stdout"])
    if not found:
        return None, "gitleaks's report could not be read"
    findings = []
    for each in found:
        commit = each.get("Commit") or ""
        if commit == "":
            return None, "gitleaks's report names no commit for a finding"
        findings.append({
            "rule": each["RuleID"],
            "commit": commit,
            "file": each.get("File") or "",
            "line": each["StartLine"],
            "fingerprint": "%s:%s:%s:%d" % (commit, each.get("File") or "", each["RuleID"], each["StartLine"]),
        })
    return findings, None

def listed(text):
    """`git log --format=%x00%H --name-only` output as each commit's id and
    the paths it touches."""
    commits = []
    for chunk in text.split("\0"):
        lines = [line for line in chunk.split("\n") if line != ""]
        if lines:
            commits.append((lines[0].strip(), lines[1:]))
    return commits

def token():
    """A fresh random 36-character token, or None. It holds no letter l, in
    either case, so a scan of an input that gitleaks read is never reported
    as skipped because of the token."""
    out, err = board.run(programs.token)
    made = out["stdout"].strip() if err == None and out["exit"] == 0 else ""
    return made if len(made) == 36 else None

def too_long(left):
    """Why a scan stopped before it cost more than the `left` its call had
    left."""
    if left == MAX_INPUT:
        return "the commits to push have more commit messages and paths than one round scans, which is %d characters with each line costing %d more; scan and push them by hand, or push fewer at a time" % (MAX_INPUT, LINE_COST)
    return "the commits to push have more commit messages and paths than the %d of the round's %d that the boards before it left; a later round scans them once those boards are in step, or scan and push them by hand" % (left, MAX_INPUT)

def sizes(path, ids):
    """How many bytes `git cat-file --batch` prints for the commits `ids`
    names, from each commit's size, without reading them; None when git
    fails or names a commit it lacks."""
    if not ids:
        return 0
    out, err = board.run(programs.sizes, board = path, stdin = "\n".join(ids) + "\n")
    if err != None or out["exit"] != 0:
        return None
    lines = out["stdout"].split("\n")[:-1]
    if len(lines) != len(ids):
        return None
    total = 0
    for id, line in zip(ids, lines):
        if line == "" or not line.isdigit():
            return None
        # The header line `<id> commit <nonce>`, the object and the newline
        # cat-file adds after it.
        total += len(id) + len(" commit ") + 36 + 1 + int(line) + 1
    return total

def messages(path, ids, nonce, budget):
    """The message lines of each commit `ids` names, read from the commit
    object with `git cat-file --batch`: the lines after its headers, with
    each NUL read as a line break. `git log` prints a message re-encoded
    from the commit's own `encoding` header, which can print it empty, and
    cuts it at a NUL, so it is never what is scanned. Board hands the output
    over as text with each invalid UTF-8 byte replaced, so an object ends at
    the next object's header line, not by its byte size. Each header line
    ends with `nonce`, which no message can know, so a message cannot fake
    the next header. The output is split once, because Starlark frees
    nothing during a call and slicing what is left of it for each commit
    would copy it once per commit. None when git fails or prints something
    other than each commit in turn, and the failure when the output is
    longer than `budget`."""
    if not ids:
        return [], None
    out, err = board.run(programs.messages, directory = path, nonce = nonce, stdin = "\n".join(ids) + "\n")
    if err != None or out["exit"] != 0:
        return None, None
    if len(out["stdout"]) > budget:
        return None, "git printed more of the commits' messages than their sizes say, so they were not scanned"
    lines = out["stdout"].split("\n")
    headers = [id + " commit " + nonce for id in ids]
    bodies = []
    at = 0
    for line in lines:
        if len(bodies) < len(ids) and line == headers[len(bodies)]:
            bodies.append([])
            at = 0
            continue
        if not bodies:
            return None, None
        if at == 0:
            # The commit's own headers end at its first empty line.
            if line == "":
                at = 1
            continue
        if "\0" in line:
            bodies[-1].extend(line.split("\0"))
        else:
            bodies[-1].append(line)
    if len(bodies) != len(ids):
        return None, None
    for body in bodies:
        # Each object ends with the newline cat-file adds after it.
        for _ in range(len(body)):
            if not body or body[-1] != "":
                break
            body.pop()
    return bodies, None

def pieces(text):
    """`text` as itself, or as pieces of at most WINDOW characters each
    starting WINDOW - OVERLAP after the last, when it is longer."""
    if len(text) <= WINDOW:
        return [text]
    step = WINDOW - OVERLAP
    return [text[start:start + WINDOW] for start in range(0, len(text) - OVERLAP, step)]

def windows(lines):
    """The ranges of `lines` sent as windows: each at most WINDOW characters
    of whole lines, and each starting at a line that leaves at least OVERLAP
    characters shared with the window before."""
    sizes = [len(text) + 1 for text, _ in lines]
    found = []
    start = 0
    for _ in range(len(lines) + 1):
        end, size = start, 0
        for at in range(start, len(lines)):
            if size + sizes[at] > WINDOW and at > start:
                break
            size += sizes[at]
            end = at + 1
        found.append((start, end))
        if end >= len(lines):
            return found
        back, shared = end, 0
        for at in range(end - 1, start, -1):
            if shared >= OVERLAP:
                break
            shared += sizes[at]
            back = at
        start = back if back > start else start + 1
    return found

def layout(lines, token):
    """What `gitleaks stdin` reads for `lines`, each a text and where it
    came from: LEAD, then each window with its blank lines sent as BLANK,
    each followed by a blank line and LEAD, then `token`; with where each
    line it reads came from, by its number from 1, and the token's line."""
    split = []
    for text, origin in lines:
        for piece in pieces(text):
            split.append((BLANK if piece.strip(" \t\r") == "" else piece, origin))
    sent = [LEAD]
    origins = [None]
    for start, end in windows(split):
        for text, origin in split[start:end]:
            sent.append(text)
            origins.append(origin)
        sent.extend(["", LEAD])
        origins.extend([None, None])
    sent.append(token)
    return "\n".join(sent) + "\n", origins, len(sent)

def names(path, range, budget):
    """The findings in the messages of the commits `range` names, and in the
    paths each touches, from `gitleaks stdin`, or a failure. Its cost is
    taken from `budget`, and a scan that would cost more than is left stops,
    before it reads the messages when their size alone passes it. Its input
    ends with a fresh check token, and a report that lacks it is a skipped input.
    A finding names its commit, `commit message` or `file name` as its file,
    and its line among that commit's message lines or paths, and has no
    fingerprint: none lets it through."""
    out, err = board.run(programs.commits, board = path, range = range)
    if err != None or out["exit"] != 0:
        return None, "git could not list the commits to push"
    left = budget["left"]
    read = len(out["stdout"])
    take(budget, (read + 1) // 2)
    if read > left:
        return None, too_long(left)
    commits = listed(out["stdout"])
    ids = [id for id, _ in commits]
    size = sizes(path, ids)
    if size == None:
        return None, "git could not read the messages of the commits to push"
    if read + size > left:
        return None, too_long(left)
    nonce = token()
    check = token()
    if nonce == None or check == None:
        return None, "Board could not make the random tokens a scan needs"
    take(budget, (size + 1) // 2)
    bodies, failed = messages(path, ids, nonce, left - read)
    if failed != None:
        return None, failed
    if bodies == None:
        return None, "git could not read the messages of the commits to push"
    scanned = 0
    for (_, paths), body in zip(commits, bodies):
        scanned += len(paths) + len(body)
    cost = read + size + LINE_COST * scanned
    if cost > left:
        return None, too_long(left)
    budget["left"] = left - cost
    lines = []
    for (id, paths), body in zip(commits, bodies):
        for number, text in enumerate(body):
            lines.append((text, (id, "commit message", number + 1)))
        for number, text in enumerate(paths):
            lines.append((text, (id, "file name", number + 1)))
    if not lines:
        return [], None
    stdin, origins, token_line = layout(lines, "gh" + "p_" + check)
    out, err = board.run(programs.scan_names, stdin = stdin)
    if err != None or out["exit"] not in (0, FOUND):
        return None, failure(err, out, "gitleaks")
    found = report(out["stdout"]) if out["exit"] == FOUND else []
    if found == None:
        return None, "gitleaks's report could not be read"
    if not [each for each in found if each["StartLine"] == token_line]:
        return None, "gitleaks did not report the check token Board ends the commit messages and paths with, so it skipped them; a message's first bytes may look like a file type gitleaks does not read"
    findings = []
    seen = {}
    for each in found:
        line = each["StartLine"]
        origin = origins[line - 1] if line >= 1 and line <= len(origins) else None
        if line == token_line or origin == None:
            continue
        key = (origin, each["RuleID"])
        if key in seen:
            continue
        seen[key] = True
        findings.append({
            "rule": each["RuleID"],
            "commit": origin[0],
            "file": origin[1],
            "line": origin[2],
            "fingerprint": "",
        })
    return findings, None

def scan(path, range, fingerprints, budget):
    """Every finding in the commits `range` names, those in files first,
    or the failure that stopped the scan, taking what it reads from
    `budget`. Messages and paths are scanned first, so a range too long for
    one round stops before gitleaks reads every diff in it."""
    named, failed = names(path, range, budget)
    if failed != None:
        return None, failed
    files, failed = diffs(path, range, fingerprints)
    if failed != None:
        return None, failed
    return files + named, None
