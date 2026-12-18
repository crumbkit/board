# The boundary plugin (plugins/boundary/README.md): `check` runs ripgrep
# with the pattern file of each boundary that covers a destination over the
# text that would go there. It writes nothing, and every failure refuses.

V2 = "boundary/boundary/v2"

# The findings a refusal's message names; `fields.findings` holds them all.
NAMED = 20

def _matches(entry, to):
    """Whether the destination entry names `to`, without case; a trailing * matches any rest."""
    entry = entry.lower()
    if entry.endswith("*"):
        return to.startswith(entry[:-1])
    return entry == to

def _any(entries, to):
    for entry in entries:
        if _matches(entry, to):
            return True
    return False

def _boundaries():
    """Every boundary under /boundaries/, refusing when any entry there is not a valid v2."""
    valid = []
    invalid = {}
    for record in board.records(under = "/boundaries"):
        if record["type"] != V2:
            invalid[record["path"]] = "not a " + V2
        elif record["degraded"] != None:
            invalid[record["path"]] = record["degraded"]
        else:
            valid.append(record)
    if invalid:
        named = ["%s (%s)" % (path, reason) for path, reason in invalid.items()]
        refuse(
            "boundary::boundary::invalid",
            "entries under /boundaries/ are not valid boundaries, so nothing was checked: " + ", ".join(named),
            "Next: fix each entry so `board check` passes it as a " + V2 + ", or move it out of /boundaries/; then check again.",
            fields = {"boundaries": invalid},
        )
    return valid

def _cannot_run(path, why, ran = False):
    """Refuses as cannot_run. `ran` says rg started but did not answer as
    ripgrep does, which a version manager's shim with no version set for
    the empty directory Board runs rg in also does."""
    if ran:
        next = "Next: Board runs rg in an empty directory, so when the rg on PATH is a version manager's shim, set a ripgrep version for every directory (for mise, a global ripgrep version) or put ripgrep's own folder ahead of the shim on PATH; otherwise fix the pattern file %s names so each line is a regular expression rg compiles; then check again." % path
    else:
        next = "Next: put ripgrep (rg) on PATH, or fix the pattern file %s names so each line is a regular expression rg compiles; then check again." % path
    refuse(
        "boundary::check::cannot_run",
        "the check of %s could not run, so the text does not pass: %s" % (path, why.strip()),
        next,
        fields = {"boundary": path, "error": why},
    )

def _findings(path, out):
    """Each match rg reported, as its boundary, line and matched text.

    Only ripgrep's own answer passes: exit 0 with matches, or exit 1 with
    its summary of no match. Any other answer, such as a shim or another
    program named rg that exits 1, refuses as cannot_run.
    """
    found = []
    summary = None
    for line in out["stdout"].splitlines():
        if not line.startswith("{"):
            _cannot_run(path, "rg printed a line that is not ripgrep's JSON: " + line[:200], ran = True)
        event = json.decode(line)
        if event.get("type") == "summary":
            summary = event["data"]["stats"]
        if event.get("type") != "match":
            continue
        data = event["data"]
        number = data["line_number"]
        texts = [submatch["match"].get("text", "") for submatch in data["submatches"]]
        if not texts:
            texts = [data["lines"].get("text", "").rstrip("\n")]
        for text in texts:
            found.append({"boundary": path, "line": number, "text": text})
    if out["exit"] == 0 and found:
        return found
    if out["exit"] == 1 and not found and summary != None and summary.get("matches") == 0:
        return found
    _cannot_run(path, out["stderr"] or "rg exited %d without ripgrep's answer" % out["exit"], ran = True)
    return found

def check(input):
    to = input["to"].lower()
    checked = []
    findings = []
    for record in _boundaries():
        body = record["body"]
        if not _any(body["to"], to) or _any(body.get("except", []), to):
            continue
        path = record["path"]
        out, err = board.run(programs.rg, patterns = body["patterns"], stdin = input["text"])
        if err != None:
            _cannot_run(path, err["message"])
        findings.extend(_findings(path, out))
        checked.append(path)
    if findings:
        named = ["%s line %d: %s" % (f["boundary"], f["line"], json.encode(f["text"])) for f in findings[:NAMED]]
        more = len(findings) - NAMED
        refuse(
            "boundary::check::failed",
            "%d match(es) stop this text for %s: %s%s" % (len(findings), input["to"], "; ".join(named), "; and %d more" % more if more > 0 else ""),
            "Next: remove or reword each quoted match, then check again. When a pattern misreads the text, tell the owner which boundary matched; the owner edits its pattern file.",
            fields = {"findings": findings},
        )
    note = None
    if not checked:
        note = "no boundary under /boundaries/ covers %s; nothing was checked" % input["to"]
    return {"boundaries": checked, "note": note}
