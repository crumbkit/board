# The review plugin (README.md): `run` reviews a brief with a clean-context
# agent and records the report, `post` comments a report on a pull request,
# `covered` checks that reports cover a range of commits, and `rounds` counts
# what each report of a `follows` chain closed, repeated and raised. Every git
# command is a program plugin.json declares, run in the caller's --checkout.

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

INSTRUCTIONS = """You review {what}. You have not seen it before.
Read the brief, then the {shown}. You have no tools and no copy of the repository, so the {shown} is all you have.

Answer with your review, and end your answer with one JSON object and nothing after it:
{"verdict": "approve" | "changes" | "comment",
 "findings": [{"severity": "high" | "medium" | "low", "file": "<path>", "line": <number>, "text": "<what is wrong>"}]}
Leave out "file" and "line" for a finding about the whole {shown}. Use "changes" when any finding must be fixed.
"""

# What the prompt adds when the brief follows a report with findings.
EARLIER = """
## Earlier findings

The report {report} found these, one JSON object a line:
{findings}
Judge each one against the {shown}, and say what you judged in your JSON object:
- Add "closes": ["<id>"] with the id of each earlier finding that is fixed. One that is partly fixed is not fixed.
- Add "repeats": "<id>" to a finding of yours that is an earlier finding still there.
- Name an earlier finding you cannot judge in neither.
"""

SEVERITIES = ("high", "medium", "low")

def _tail(text, length = TAIL):
    return text[-length:] if len(text) > length else text

def _is_commit(text):
    return type(text) == "string" and 40 <= len(text) and len(text) <= 64 and text.lstrip(HEX) == ""

def _is_range(text):
    if type(text) != "string":
        return False
    parts = text.split("..")
    return len(parts) == 2 and _is_commit(parts[0]) and _is_commit(parts[1])

def _readable(row):
    """Whether Board reads the record whole, or degraded only by the tree."""
    return row != None and type(row["body"]) == "dict" and (row["degraded"] == None or row["degraded"] in TREE_CODES)

def _own(path, record_type):
    """The readable record of `record_type` at `path` in the board's own
    tree, as `board.records` gives it, else None. A record reached through a
    mount is left out: a mounted board's tree can come from anyone."""
    folder = path[:path.rfind("/")]
    for row in board.records(type = record_type, under = folder):
        if row["path"] == path and row["repo"] == "worktree" and _readable(row):
            return row
    return None

def _not_found(area, path, record_type, where = "in the board's own tree"):
    refuse(
        "review::%s::not_found" % area,
        "no valid %s is %s at %s; `board get %s` and `board check` show what is there, and README.md says what the record holds" % (record_type, where, path, board.quote(path) or "<path>"),
        fields = {"path": path},
    )

# git

def _git_failed(command, checkout, why, stderr = None):
    fields = {"checkout": checkout}
    if stderr != None:
        fields["stderr"] = stderr
    refuse(
        "review::git::failed",
        "`git %s` failed in %s: %s; check that --checkout is a git repository that holds the commits, and fetch them if it does not" % (command, checkout, why),
        fields = fields,
    )

def _git(command, program, checkout, stdin = None, **placeholders):
    """What git printed, or `review::git::failed`."""
    out, err = board.run(program, stdin = stdin, checkout = checkout, **placeholders)
    if err != None:
        _git_failed(command, checkout, err["message"])
    if out["exit"] != 0:
        stderr = _tail(out["stderr"].strip())
        _git_failed(command, checkout, stderr, stderr)
    return out["stdout"]

def _commit(checkout, revision):
    """The full id of the commit `revision` names, `review::git::failed` when
    git cannot run in `checkout` or finds no repository there, else
    `review::range::unknown`."""
    out, err = board.run(programs.git_commit, checkout = checkout, revision = revision + "^{commit}")
    if err != None:
        _git_failed("rev-parse", checkout, err["message"])

    # A git that prints its messages in another language words this
    # otherwise, and such a checkout gets `review::range::unknown`.
    if out["exit"] != 0 and "not a git repository" in out["stderr"]:
        stderr = _tail(out["stderr"].strip())
        _git_failed("rev-parse", checkout, stderr, stderr)
    if out["exit"] != 0:
        refuse(
            "review::range::unknown",
            "'%s' names no commit in %s; fetch it, or name a commit `git log` shows" % (revision, checkout),
            fields = {"revision": revision},
        )
    return out["stdout"].strip()

def _merge_base(checkout, base, head):
    """The best common ancestor of `base` and `head`, or `review::range::unrelated`."""
    out, err = board.run(programs.git_merge_base, checkout = checkout, base = base, head = head)
    if err != None or out["exit"] != 0:
        refuse(
            "review::range::unrelated",
            "%s and %s share no commit; name the pull request's base commit as --base, and in a shallow clone fetch the full history first, as with `git fetch --unshallow` or `fetch-depth: 0`" % (base, head),
            fields = {"base": base, "head": head},
        )
    return out["stdout"].strip()

def _commits(checkout, base, head):
    """Every commit from `base` to `head`, merges among them, oldest first."""
    return _git("rev-list", programs.git_rev_list, checkout, range = "%s..%s" % (base, head)).split()

def _within(checkout, commits):
    """Every commit in the range `commits`, or none when git cannot list it,
    as for a commit not fetched."""
    if not _is_range(commits):
        return {}
    out, err = board.run(programs.git_rev_list, checkout = checkout, range = commits)
    if err != None or out["exit"] != 0:
        return {}
    return {commit: True for commit in out["stdout"].split()}

def _patch_ids(checkout, commits):
    """The patch id of each of `commits` that has one, by commit: `git
    diff-tree -p --full-index <commit> | git patch-id --verbatim`. A merge
    or an empty commit has none. The declared script pipes git to patch-id,
    so a patch larger than Board keeps of a program's output still has an
    id; it exits 2 when diff-tree failed and 3 when patch-id did."""
    if not commits:
        return {}
    out, err = board.run(programs.git_patch_ids, checkout = checkout, stdin = "\n".join(commits) + "\n")
    if err != None:
        _git_failed("diff-tree | git patch-id", checkout, err["message"])
    if out["exit"] != 0:
        command = {2: "diff-tree", 3: "patch-id"}.get(out["exit"], "diff-tree | git patch-id")
        stderr = _tail(out["stderr"].strip())
        _git_failed(command, checkout, stderr, stderr)
    ids = {}
    for line in out["stdout"].splitlines():
        parts = line.split(" ")
        if len(parts) == 2:
            ids[parts[1].strip()] = parts[0]
    return ids

# run

def run(input):
    path = input["brief"]
    row = _own(path, BRIEF)
    if row == None:
        _not_found("brief", path, BRIEF)
    brief = row["body"]
    report_path = path[:-len("brief")] + "report"
    if board.get(report_path) != None:
        refuse(
            "review::report::exists",
            "%s already holds a report; write a brief under a new /reviews/<id> whose `follows` is %s, and run that" % (report_path, report_path),
            fields = {"report": report_path},
        )
    report = {"$type": REPORT, "brief": path}
    output = {"report": report_path}
    earlier = _earlier(brief.get("follows"))
    subject = brief.get("subject")
    if subject != None:
        shown = _subject(subject)
        prompt = _prompt(path, brief, earlier, "a record in a board", "record", shown)
        report["subject"] = subject
        output["subject"] = subject
    else:
        checkout = input.get("checkout")
        if checkout == None:
            refuse(
                "review::checkout::missing",
                "the brief at %s names the range %s, and git reads a range only in a checkout; pass --checkout with the absolute path of a checkout that holds those commits" % (path, brief["range"]),
                fields = {"brief": path},
            )
        base, head = brief["range"].split("..")
        head = _commit(checkout, head)

        # A base that moved on after the branch point would show its own
        # commits as reverted.
        base = _merge_base(checkout, _commit(checkout, base), head)
        commits = _commits(checkout, base, head)
        ids = _patch_ids(checkout, commits)
        reviewed = "%s..%s" % (base, head)
        shown = "Range: %s\n\n## Diff\n\n%s" % (reviewed, _diff(checkout, base, head))
        prompt = _prompt(path, brief, earlier, "a change to a git repository", "diff", shown)
        report["range"] = reviewed
        report["patch_ids"] = [ids[commit] for commit in commits if commit in ids]
        output["range"] = reviewed
    answer, by, cost = _ask(prompt)
    verdict, findings, closes = _answered(answer)
    repeated, closed, dropped = _settled(findings, closes, earlier, brief.get("follows"))
    report["findings"] = findings
    report["verdict"] = verdict
    if closed:
        report["closes"] = closed
    if by != None:
        report["by"] = by
    if cost != None:
        report["cost"] = cost
    if brief.get("follows") != None:
        report["follows"] = brief["follows"]
    board.put(report_path, report, expect = "none")
    output["verdict"] = verdict
    output["findings"] = len(findings)
    output["closed"] = len(closed)
    output["repeated"] = len(repeated)
    output["dropped"] = dropped
    return output

def _named(path, findings):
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

def _earlier(follows):
    """The findings of the report at `follows` by name; none when the brief
    follows nothing, or, with a warning, when no readable report is there."""
    if follows == None:
        return {}
    for row in board.records(type = REPORT, paths = [follows]):
        if _readable(row):
            return dict(_named(follows, row["body"]["findings"]))
    print("no readable report is at %s, which the brief follows, so the agent was not shown its findings" % follows)
    return {}

def _settled(findings, closes, earlier, follows):
    """Names each of `findings` f1, f2 and so on, and turns the ids that the
    agent gave in `repeats` and in `closes` into references to the report at
    `follows`. Gives the ids repeated, the references closed and the ids
    dropped, which name none of the `earlier` findings or close one that the
    answer also repeats."""
    repeated, dropped = {}, []
    for at, finding in enumerate(findings):
        finding["id"] = "f%d" % (at + 1)
        given = finding.pop("repeats", None)
        if given == None:
            continue
        if given in earlier:
            finding["repeats"] = {"report": follows, "finding": given}
            repeated[given] = True
        else:
            dropped.append(given)
    closed = {}
    for given in closes:
        if given in earlier and given not in repeated:
            closed[given] = {"report": follows, "finding": given}
        else:
            dropped.append(given)
    if dropped:
        print("dropped %s from what the agent closed or repeated: each names no finding of the report the brief follows, or closes one the answer also repeats" % ", ".join(dropped))
    return repeated, closed.values(), dropped

def _diff(checkout, base, head):
    """The diff from `base` to `head`, or `review::range::too_large` when git
    printed more than Board keeps of a program's output."""
    out, err = board.run(programs.git_diff, checkout = checkout, base = base, head = head)

    # Board gives every program that did not finish one code, and says in
    # its message that the program wrote too much; a code of its own for
    # that would replace this test of the text.
    if err != None and "wrote more than" in err["message"]:
        refuse(
            "review::range::too_large",
            "the diff of %s..%s is larger than Board keeps of a program's output; narrow the brief's range and review it in parts" % (base, head),
            fields = {"range": "%s..%s" % (base, head)},
        )
    if err != None:
        _git_failed("diff", checkout, err["message"])
    if out["exit"] != 0:
        stderr = _tail(out["stderr"].strip())
        _git_failed("diff", checkout, stderr, stderr)
    return out["stdout"]

def _subject(subject):
    """The prompt's part for the subject: its path, blob, the references it
    makes and its content, else `review::subject::not_found`, or
    `review::subject::moved` when the record is off its pinned blob."""
    record = subject["record"]
    found = board.get(record) if record.startswith("/") else None
    if found == None or found["blob"] == None or (found.get("text") == None and found["body"] == None):
        refuse(
            "review::subject::not_found",
            "no record Board reads is at the subject %s; `board get %s` shows what is there, so fix the brief's subject" % (record, board.quote(record) or "<record>"),
            fields = {"record": record},
        )
    current = found["blob"]
    if current != subject["blob"]:
        pinned = subject["blob"]
        refuse(
            "review::subject::moved",
            "the subject %s is at blob %s, not the %s the brief pins; write a new brief that pins %s if that version is the one to review" % (record, current, pinned, current),
            fields = {"record": record, "pinned": pinned, "current": current},
        )
    refs = board.refs(record)
    listed = ["- %s: %s\n" % (each["pointer"], each["target"]) for each in (refs["from"] if refs != None else [])]
    text = found.get("text")
    if text == None:
        text = json.encode(found["body"])
    return "Record: %s at %s\n\nReferences it makes:\n%s\n## Record\n\n%s" % (record, current, "".join(listed) or "- none\n", text)

def _prompt(path, brief, earlier, what, shown, body):
    questions = "".join(["- %s\n" % question for question in brief.get("questions", [])])
    if questions:
        questions = "\nQuestions:\n" + questions
    instructions = INSTRUCTIONS.replace("{what}", what).replace("{shown}", shown)
    if earlier:
        listed = "".join(["- %s\n" % json.encode(_shown(name, earlier[name])) for name in earlier])
        section = EARLIER.replace("{shown}", shown).replace("{report}", brief["follows"])
        questions += section.replace("{findings}", listed)
    return "%s\n## Brief %s\n\nFocus: %s\n%s\n%s" % (instructions, path, brief["focus"], questions, body)

def _shown(name, finding):
    """What the agent reads of an earlier finding."""
    shown = {"id": name}
    shown.update([(key, finding[key]) for key in ("severity", "file", "line", "text") if key in finding])
    return shown

def _ask(prompt):
    """The agent's answer, who reviewed and what it cost, from what the
    agent printed, else the agent's refusal."""
    out, err = board.run(programs.agent, stdin = prompt)
    if err != None:
        code = err["code"]
        if code.startswith("review::"):
            refuse(code, err["message"], err["hint"])
        if code == "board::plugin::program_timeout":
            refuse("review::agent::timeout", "%s; narrow the brief's range, or make the agent BOARD_REVIEW_AGENT names answer sooner" % err["message"])
        if "wrote more than" in err["message"]:
            refuse("review::agent::failed", "%s; change BOARD_REVIEW_AGENT" % err["message"], fields = {"exit": None})
        refuse("review::agent::not_started", "%s; change BOARD_REVIEW_AGENT" % err["message"])
    stdout = out["stdout"]
    if out["exit"] != 0:
        exit = out["exit"]
        refuse(
            "review::agent::failed",
            "the agent BOARD_REVIEW_AGENT names exited %s; its stdout ends: %s; its stderr ends: %s" % (
                "on a signal" if exit == None else exit,
                _tail(stdout.strip(), 200),
                _tail(out["stderr"].strip(), 200),
            ),
            fields = {"exit": exit, "stdout": _tail(stdout), "stderr": _tail(out["stderr"])},
        )
    return _envelope(stdout)

def _envelope(stdout):
    """The answer, `by` and `cost` from Claude Code's JSON envelope, which
    `claude -p --output-format json` prints; else stdout with neither, since
    the code sees neither the agent's argv nor a running clock."""
    envelope = json.decode(stdout, default = None)
    if type(envelope) != "dict" or envelope.get("type") != "result" or type(envelope.get("result")) != "string" or envelope.get("is_error") == True:
        return stdout, None, None
    cost = None
    elapsed = envelope.get("duration_ms")
    if type(elapsed) in ("int", "float") and elapsed >= 0:
        cost = {"seconds": elapsed / 1000}
        usage = envelope.get("usage")
        if type(usage) == "dict":
            count = lambda key: usage.get(key) if type(usage.get(key)) == "int" and usage.get(key) >= 0 else 0
            cost["input_tokens"] = count("input_tokens") + count("cache_creation_input_tokens") + count("cache_read_input_tokens")
            cost["output_tokens"] = count("output_tokens")
    return envelope["result"], {"program": "claude-code"}, cost

def _last_object(answer):
    """The last JSON object holding a verdict that ends where the answer's
    last `}` does, so prose or a fence before it and a fence after it are
    skipped. This reads less than a JSON stream reader would: an object
    followed by more braces is missed, which the prompt's "nothing after
    it" rules out."""
    end = answer.rfind("}")
    if end < 0:
        return None
    at = end
    for _ in range(answer.count("{", 0, end)):
        start = answer.rfind("{", 0, at)
        if start < 0:
            return None
        found = json.decode(answer[start:end + 1], default = None)
        if type(found) == "dict" and "verdict" in found:
            return found
        at = start
    return None

def _answered(answer):
    """The verdict and findings the answer ends with, as the report's schema
    needs them, and the ids it closes, or `review::agent::bad_output`."""
    found = _last_object(answer)
    checked = _checked(found) if found != None else None
    if checked == None:
        refuse(
            "review::agent::bad_output",
            "the agent's answer does not end with a JSON object holding a verdict of approve, changes or comment and findings each with a severity of high, medium or low and a text; change the agent's command or prompt",
            fields = {"stdout": _tail(answer)},
        )
    return checked

def _checked(found):
    verdict = found.get("verdict")
    if verdict not in ("approve", "changes", "comment"):
        return None
    findings = found.get("findings", [])
    if type(findings) != "list":
        return None
    kept = []
    for item in findings:
        if type(item) != "dict" or item.get("severity") not in ("high", "medium", "low"):
            return None
        text = item.get("text")
        if type(text) != "string" or not text:
            return None
        finding = {"severity": item["severity"], "text": text}
        if type(item.get("file")) == "string" and item["file"]:
            finding["file"] = item["file"]
        if type(item.get("line")) == "int" and item["line"] >= 1:
            finding["line"] = item["line"]
        repeats = _ids([item.get("repeats")])
        if repeats:
            finding["repeats"] = repeats[0]
        kept.append(finding)
    return verdict, kept, _ids(found.get("closes"))

def _ids(given):
    """The ids an answer gives in `given`, once each: a list, one id alone or
    nothing. Anything else is written as JSON, which names no finding, so it
    is reported as dropped."""
    listed = given if type(given) == "list" else [given]
    ids = [each if type(each) == "string" else json.encode(each) for each in listed if each not in (None, "")]
    return {each: True for each in ids}.keys()

# post

def post(input):
    path, pr = input["report"], input["pr"]
    row = _own(path, REPORT)
    if row == None:
        _not_found("report", path, REPORT)
    report = row["body"]
    if report.get("source") != None:
        return {"comment": report["source"], "posted": False}
    url = _gh(pr, _comment(path, pr, report))

    # The put commits after this function returns; when it is refused, this
    # warning is what still names the comment.
    print("posted the comment %s; if setting the report's source is refused, set it with `board put %s`" % (url, board.quote(path) or "<path>"))
    posted = dict(report)
    posted["source"] = url
    board.put(path, posted, expect = row["blob"])
    return {"comment": url, "posted": True}

def _gh(pr, text):
    """The URL `gh pr comment` prints after posting `text` on `pr`, or
    `review::gh::failed`."""
    out, err = board.run(programs.gh_comment, stdin = text, pr = pr)
    exit = None
    if err != None:
        why = "did not finish, and may have posted the comment: %s" % err["message"]
    else:
        exit = out["exit"]
        url = out["stdout"].strip()
        if exit == 0 and url.startswith(pr + "#issuecomment-"):
            return url
        if exit == 0:
            why = "printed %r, not the comment's URL, and may have posted the comment" % url[:200]
        else:
            why = "exited %s: %s" % ("on a signal" if exit == None else exit, _tail(out["stderr"].strip(), 1000))
    refuse(
        "review::gh::failed",
        "`gh pr comment %s` %s; check gh on PATH and `gh auth status`, and look for the comment on %s before posting again, since a second post comments again" % (pr, why, pr),
        fields = {"pull_request": pr, "exit": exit},
    )

def _code(text):
    """`text` as a Markdown code span whose fence is longer than any run of
    backticks in it."""
    longest, run = 0, 0
    for character in text.elems():
        run = run + 1 if character == "`" else 0
        longest = max(longest, run)
    if longest == 0:
        return "`%s`" % text
    fence = "`" * (longest + 1)
    return "%s %s %s" % (fence, text, fence)

def _of(reference):
    return "%s of %s" % (reference["finding"], reference["report"])

def _comment(path, pr, report):
    """The comment: verdict, author, range or subject, findings, the earlier
    findings it closes and the report it follows, then its target. An agent wrote the report from an
    untrusted diff, so every @ is followed by a zero-width joiner and
    mentions no one."""
    heading = "**Review: %s**" % report["verdict"]
    by = report.get("by")
    if by != None:
        parts = [by[key] for key in ("program", "agent", "person", "session") if by.get(key) != None]
        heading += " by " + ", ".join(parts)
    subject = report.get("subject")
    if subject != None:
        reviewed = "Record `%s` at `%s`." % (subject["record"], subject["blob"])
    else:
        reviewed = "Commits `%s`." % report.get("range", "")
    lines = [heading, "", reviewed, ""]
    for finding in report["findings"]:
        place = finding.get("file", "")
        if finding.get("line") != None:
            place += ":%d" % finding["line"]
        if place:
            place = _code(place) + " "
        repeats = finding.get("repeats")
        if repeats != None:
            place += "(repeats %s) " % _of(repeats)
        lines.append("- **%s** %s%s" % (finding["severity"], place, finding["text"]))
    if not report["findings"]:
        lines.append("No findings.")
    if report.get("closes"):
        lines.extend(["", "Closes, in the reviewer's judgement: %s." % ", ".join([_of(each) for each in report["closes"]])])
    if report.get("follows") != None:
        lines.extend(["", "Follows %s." % report["follows"]])
    lines.extend(["", "---", "Report %s, for %s." % (path, pr), ""])
    return "\n".join(lines).replace("@", "@‍")

# covered

def covered(input):
    checkout = input["checkout"]
    head = _commit(checkout, input.get("head", "HEAD"))
    base = _commit(checkout, input["base"])
    merge_base = _merge_base(checkout, base, head)
    commits = _commits(checkout, merge_base, head)
    ids = _patch_ids(checkout, commits)
    reports = _reports()
    covering, uncovered = _cover(checkout, commits, ids, head, reports)
    output = {"head": head, "merge_base": merge_base, "commits": len(commits), "reports": covering}
    if uncovered:
        _uncovered(output, commits, uncovered, reports)
    return output

def _reports():
    """Every readable report of a range in the board or its mounts, in path
    order, as coverage reads it. A report of a subject reviews a record, not
    commits, so it is left out."""
    found = []
    for row in board.records(type = REPORT):
        if not _readable(row) or not _is_range(row["body"].get("range")):
            continue
        body = row["body"]
        verdict = body.get("verdict")
        findings = body.get("findings") if type(body.get("findings")) == "list" else []
        found.append(struct(
            path = row["path"],
            changes = verdict not in ("approve", "comment"),
            approves = verdict == "approve",
            # A high finding, one with no severity, or one this plugin does
            # not know blocks.
            blocking = any([type(each) != "dict" or each.get("severity") not in ("medium", "low") for each in findings]),
            range = body["range"],
            head = body["range"].split("..")[1],
            patch_ids = [each for each in body.get("patch_ids", []) if type(each) == "string"],
            follows = body.get("follows"),
            own = row["repo"] == "worktree",
            repo = row["repo"],
        ))
    return found

def _linked(report, target, by_path):
    """The report that `report` names as `target`, in its `follows` or in a
    finding it closes or repeats, else None. A mounted report names a path in
    its own board, so the report it names is the one from the same board, whose `repo` is the same, at a prefix of `report`'s path
    followed by that path. Code cannot ask Board where a mount is, so this
    tries each prefix, shortest first; a board mounted at two prefixes is
    told apart because the prefix must hold `report` too. A mounted
    report's link into a board mounted inside its own is not followed. A
    link that reaches no report in `by_path` ends the chain."""
    if target == None:
        return None
    if report.own:
        return by_path.get(target)
    parts = report.path.split("/")
    for at in range(2, len(parts)):
        found = by_path.get("/".join(parts[:at]) + target)
        if found != None and found.repo == report.repo:
            return found
    return None

def _chained(reports, head):
    """The paths of every report in a chain linked by `follows` whose last
    report approves `head` with no blocking finding. A link to a report
    outside `reports` ends the chain."""
    by_path = {report.path: report for report in reports}
    chained = {}
    for last in reports:
        if not (last.approves and not last.blocking and last.head == head):
            continue
        at = last
        for _ in range(len(reports)):
            if at == None or at.path in chained:
                break
            chained[at.path] = True
            at = _linked(at, at.follows, by_path)
    return chained

def _cover(checkout, commits, ids, head, reports):
    """The reports that cover at least one of `commits`, and the commits none
    covers, oldest first. A report covers on its own when it neither asks for
    changes nor has a blocking finding, or when it sits in a chain whose last
    report approves `head`. It covers each commit its range contains, and by
    patch id each commit whose id it lists, when every id it lists is one of
    the commits'. Git reads a report's range only when the range ends at a
    checked commit, its patch ids name one, or it is in such a chain."""
    checked = {commit: True for commit in commits}
    present = {patch_id: True for patch_id in ids.values()}
    uncovered = dict(checked)
    chain = _chained(reports, head)
    covering = []
    for report in reports:
        if not (report.path in chain or (not report.changes and not report.blocking)):
            continue
        listed = {patch_id: True for patch_id in report.patch_ids}
        named = [patch_id for patch_id in listed if patch_id in present]
        if not (report.head in checked or named or report.path in chain):
            continue
        reached = _within(checkout, report.range)
        if len(named) == len(listed):
            for commit in uncovered:
                if ids.get(commit) in listed:
                    reached[commit] = True
        if any([commit in checked for commit in reached]):
            covering.append(report.path)
        for commit in reached:
            uncovered.pop(commit, None)
    return covering, [commit for commit in commits if commit in uncovered]

def _uncovered(output, commits, missing, reports):
    """`review::head::uncovered`, naming the range still to review: from the
    commit before the first uncovered one to the head."""
    at = commits.index(missing[0])
    start = commits[at - 1] if at > 0 else output["merge_base"]
    reviewed = "%s..%s" % (start, output["head"])
    asking = len([report for report in reports if report.changes])
    blocking = len([report for report in reports if not report.changes and report.blocking])
    refuse(
        "review::head::uncovered",
        "%d of the %d commits from %s to %s are covered by no readable review/report/v1 in the board or its mounts; of %d reports, %d ask for changes and %d have a high finding. The first is %s. Run `board review run --brief <brief> --checkout <dir>` with a brief whose range is %s" % (
            len(missing),
            len(commits),
            output["merge_base"],
            output["head"],
            len(reports),
            asking,
            blocking,
            missing[0],
            reviewed,
        ),
        fields = {
            "head": output["head"],
            "merge_base": output["merge_base"],
            "reports": len(reports),
            "range": reviewed,
            "uncovered": missing[:SHOWN],
        },
    )

# rounds

def rounds(input):
    by_path = {}
    for row in board.records(type = REPORT):
        if _readable(row):
            by_path[row["path"]] = struct(
                path = row["path"],
                own = row["repo"] == "worktree",
                repo = row["repo"],
                follows = row["body"].get("follows"),
                body = row["body"],
            )
    last = by_path.get(input["report"])
    if last == None:
        _not_found("report", input["report"], REPORT, where = "in the board or its mounts")
    chain, stopped = _chain(last, by_path)
    return {"rounds": _counted(chain, by_path), "stopped": stopped}

def _chain(last, by_path):
    """The reports from the first that `last` leads back to by `follows`, to
    `last`, and why the walk stopped before a report that follows nothing,
    else None."""
    chain = {}
    at = last
    for _ in range(len(by_path)):
        chain[at.path] = at
        if at.follows == None:
            return reversed(chain.values()), None
        before = _linked(at, at.follows, by_path)
        if before == None:
            return reversed(chain.values()), "%s follows %s, where no readable report is, so earlier rounds are missing" % (at.path, at.follows)
        if before.path in chain:
            break
        at = before
    return reversed(chain.values()), "%s follows %s, which is already in the chain" % (at.path, at.follows)

def _counted(chain, by_path):
    """Each round of `chain`, oldest first. `raised` maps each finding so far,
    a report's path and a name, to the finding that first raised it, which is
    itself unless it repeats one. `standing` holds the first findings that no
    later round closed."""
    raised, standing = {}, {}
    counted = []
    for number, report in enumerate(chain):
        earlier = dict(raised)

        def first(reference):
            named = _linked(report, reference["report"], by_path)
            return earlier.get((named.path, reference["finding"])) if named != None else None

        new = {severity: 0 for severity in SEVERITIES}
        opened, closed, unknown = {}, {}, []
        for name, finding in _named(report.path, report.body["findings"]):
            own = (report.path, name)
            repeats = finding.get("repeats")
            found = first(repeats) if repeats != None else None
            if repeats != None and found == None:
                unknown.append(repeats)
            raised[own] = found or own

            # A repeat of a finding the chain does not hold is still the
            # reviewer's word that the finding is not new.
            if repeats != None:
                opened[raised[own]] = True
            else:
                new[finding["severity"]] += 1
                standing[own] = True
        for reference in report.body.get("closes", []):
            found = first(reference)
            if found == None:
                unknown.append(reference)
            elif found in standing and found not in opened:
                closed[found] = True
        fresh = [each for each in standing if each[0] == report.path]
        unmentioned = [each for each in standing if each not in opened and each not in closed and each not in fresh]
        for each in opened:
            standing[each] = True
        for each in closed:
            standing.pop(each)
        verdict = report.body["verdict"]
        counted.append({
            "report": report.path,
            "verdict": verdict,
            "closed": _references(closed),
            "open": _references(opened),
            "new": new,
            "unmentioned": _references(unmentioned),
            "unknown": unknown,
            "line": _line(number + 1, report.path, verdict, closed, opened, new, unmentioned, unknown),
        })
    return counted

def _references(findings):
    return [{"report": path, "finding": name} for path, name in findings]

def _line(number, path, verdict, closed, opened, new, unmentioned, unknown):
    by_severity = ", ".join(["%d %s" % (new[each], each) for each in SEVERITIES if new[each]])
    line = "round %d, %s (%s): %d closed (reviewer's judgement), %d still open, %d new%s, %d not mentioned" % (
        number,
        path,
        verdict,
        len(closed),
        len(opened),
        new["high"] + new["medium"] + new["low"],
        " (%s)" % by_severity if by_severity else "",
        len(unmentioned),
    )
    if unknown:
        line += ", %d reference%s to no earlier finding" % (len(unknown), "" if len(unknown) == 1 else "s")
    return line
