# `covered`: checks that reports cover a range of commits.

load("git.star", "full_commit", "merge_base_of", "patch_ids", "range_commits", "within")
load("records.star", "REPORT", "SHOWN", "is_range", "readable")

def covered(input):
    checkout = input["checkout"]
    head = full_commit(checkout, input.get("head", "HEAD"))
    base = full_commit(checkout, input["base"])
    merge_base = merge_base_of(checkout, base, head)
    commits = range_commits(checkout, merge_base, head)
    ids = patch_ids(checkout, commits)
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
        if not readable(row) or not is_range(row["body"].get("range")):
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

def linked(report, target, by_path):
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
            at = linked(at, at.follows, by_path)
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
        reached = within(checkout, report.range)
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
