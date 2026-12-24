# `post`: comments a report on a pull request.

load("records.star", "REPORT", "not_found", "own_record", "tail")

def post(input):
    path, pr = input["report"], input["pr"]
    row = own_record(path, REPORT)
    if row == None:
        not_found("report", path, REPORT)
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
            why = "exited %s: %s" % ("on a signal" if exit == None else exit, tail(out["stderr"].strip(), 1000))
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
        # board.quote gives None for a part with a character that does not
        # print as itself, or a backtick, so the comment leaves that part out.
        parts = [by[key] for key in ("program", "agent", "person", "session") if by.get(key) != None and board.quote(by[key]) != None]
        if parts:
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
