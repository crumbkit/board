# `rounds`: counts what each report of a `follows` chain closed, repeated
# and raised.

load("cover.star", "linked")
load("records.star", "REPORT", "SEVERITIES", "named_findings", "not_found", "readable")

def rounds(input):
    by_path = {}
    for row in board.records(type = REPORT):
        if readable(row):
            by_path[row["path"]] = struct(
                path = row["path"],
                own = row["repo"] == "worktree",
                repo = row["repo"],
                follows = row["body"].get("follows"),
                body = row["body"],
            )
    last = by_path.get(input["report"])
    if last == None:
        not_found("report", input["report"], REPORT, where = "in the board or its mounts")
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
        before = linked(at, at.follows, by_path)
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
            named = linked(report, reference["report"], by_path)
            return earlier.get((named.path, reference["finding"])) if named != None else None

        new = {severity: 0 for severity in SEVERITIES}
        opened, closed, unknown = {}, {}, []
        for name, finding in named_findings(report.path, report.body["findings"]):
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
