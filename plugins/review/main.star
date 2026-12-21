# The review plugin (README.md): `run` reviews a brief with a clean-context
# agent and records the report, `post` comments a report on a pull request,
# `covered` checks that reports cover a range of commits, and `rounds` counts
# what each report of a `follows` chain closed, repeated and raised. Every git
# command is a program plugin.json declares, run in the caller's --checkout.
#
# Each capability's code lives in its own file: run here, post in post.star,
# covered in cover.star and rounds in rounds.star.

load("ask.star", "answered", "ask_agent", "prompt_for")
load("cover.star", _covered = "covered")
load("git.star", "diff", "full_commit", "merge_base_of", "patch_ids", "range_commits")
load("post.star", _post = "post")
load("records.star", "BRIEF", "REPORT", "named_findings", "not_found", "own_record", "readable")
load("rounds.star", _rounds = "rounds")

post = _post
covered = _covered
rounds = _rounds

def run(input):
    path = input["brief"]
    row = own_record(path, BRIEF)
    if row == None:
        not_found("brief", path, BRIEF)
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
        prompt = prompt_for(path, brief, earlier, "a record in a board", "record", shown)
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
        head = full_commit(checkout, head)

        # A base that moved on after the branch point would show its own
        # commits as reverted.
        base = merge_base_of(checkout, full_commit(checkout, base), head)
        commits = range_commits(checkout, base, head)
        ids = patch_ids(checkout, commits)
        reviewed = "%s..%s" % (base, head)
        shown = "Range: %s\n\n## Diff\n\n%s" % (reviewed, diff(checkout, base, head))
        prompt = prompt_for(path, brief, earlier, "a change to a git repository", "diff", shown)
        report["range"] = reviewed
        report["patch_ids"] = [ids[commit] for commit in commits if commit in ids]
        output["range"] = reviewed
    answer, by, cost = ask_agent(prompt)
    verdict, findings, closes = answered(answer)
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

def _earlier(follows):
    """The findings of the report at `follows` by name; none when the brief
    follows nothing, or, with a warning, when no readable report is there."""
    if follows == None:
        return {}
    for row in board.records(type = REPORT, paths = [follows]):
        if readable(row):
            return dict(named_findings(follows, row["body"]["findings"]))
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
