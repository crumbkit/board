# Pins: the CLI rewrite of a journey's console output, the comparison of a
# run with a pin's snapshot and screenshot, the approval questions and
# answers about pins, and each journey's review state
# (plugins/journeys/README.md).

load("checks.star", "line_matches", "output_matches")
load("outs.star", "blob_of", "file_exists", "ratio_of", "read_file")

PIN = "journeys/pin/v1"
QUESTIONS = ["plans/question/v3", "plans/question/v2", "plans/question/v1"]
ANSWERS = ["plans/answer/v3", "plans/answer/v2", "plans/answer/v1"]
CHANGED = "%s as pinned: its blob is not the one the pin holds, so the pin was edited after it was taken"
UNMEASURED = "the screenshot's bytes differ from the pin's and no ratio was measured, so its look was not checked: write <out>/%s.diff.json as {\"ratio\": <share of pixels that differ>} and <out>/%s.diff.png yourself, then run again (plugins/journeys/README.md, Pins, gives a command)"

def _output(command):
    """A command's stdout and stderr as the lines the checker compares."""
    lines = (command["stdout"] + command["stderr"]).split("\n")
    if lines and lines[-1] == "":
        lines = lines[:-1]
    return lines

def _new_output(expected, actual, run):
    """The output lines to write for a command: `expected` when it matches,
    else each actual line, keeping an expected line at the same place that
    matches it and putting `[..]` over the run's id when it is 4 or more
    characters long, so a short id given with --var run= is left alone."""
    if output_matches(expected, actual):
        return expected
    lines = []
    for n, line in enumerate(actual):
        if n < len(expected) and expected[n].strip() != "..." and line_matches(expected[n].rstrip(), line.rstrip()):
            lines.append(expected[n])
        elif len(run) >= 4:
            lines.append(line.replace(run, "[..]"))
        else:
            lines.append(line)
    return lines

def _block(block, indent, commands, done, run):
    """The lines of one console block with each command's output replaced;
    `done` counts the step's commands before this block."""
    written = []
    current = None
    for raw in block:
        line = raw[len(indent):] if raw.startswith(indent) else raw.lstrip()
        if line.startswith("$ "):
            current = {"head": [raw], "status": None, "output": []}
            written.append(current)
        elif current != None and line.startswith("> ") and not current["output"] and current["status"] == None:
            current["head"].append(raw)
        elif current != None and line.startswith("? ") and not current["output"]:
            current["status"] = raw
        elif current != None:
            current["output"].append(line)
        else:
            written.append({"head": [raw], "status": None, "output": None})
    lines = []
    for entry in written:
        lines.extend(entry["head"])
        if entry["output"] == None:
            continue
        if entry["status"] != None:
            lines.append(entry["status"])
        got = entry["output"]
        if done < len(commands):
            got = _new_output(got, _output(commands[done]), run)
        done += 1
        lines.extend([indent + line for line in got])
    return lines, done

def rewrite(prose, own, results, run):
    """`prose` with the output of each console command of the journey's own
    steps, Before and After replaced by what the run gave. `own` is the ids
    of the journey's own steps in order, and `results` the run's steps by
    id. Steps from a steps record are left alone."""
    out = []
    section = ""
    step = None
    headings = 0
    counts = {}
    fence = None
    block = []
    for raw in prose.split("\n"):
        if fence != None:
            stripped = raw[len(fence):] if raw.startswith(fence) else raw.lstrip()
            if not stripped.startswith("```"):
                block.append(raw)
                continue
            if step != None and step in results:
                lines, counts[step] = _block(block, fence, results[step].get("commands") or [], counts.get(step, 0), run)
                out.extend(lines)
            else:
                out.extend(block)
            out.append(raw)
            fence = None
            block = []
            continue
        if raw.startswith("## "):
            section = raw[3:].strip().lower()
            step = section if section in ("before", "after") else None
        elif raw.startswith("### ") and section == "steps":
            step = own[headings] if headings < len(own) else None
            headings += 1
        elif raw.strip().startswith("```console"):
            fence = raw[:len(raw) - len(raw.lstrip())]
        out.append(raw)
    out.extend(block)
    return "\n".join(out)

def _entries(snapshot):
    """Each node of an accessibility snapshot as `role "name"`, or as the
    line without its ref and trailing colon for a node with no name."""
    found = []
    for line in snapshot.split("\n"):
        text = line.strip()
        if not text.startswith("- "):
            continue
        text = text[2:]
        at = text.find(" [ref=")
        if at >= 0:
            text = text[:at]
        if text.endswith(":"):
            text = text[:-1]
        text = text.strip()
        if text and text not in found:
            found.append(text)
    return found

def aria_missing(pinned, current):
    """Each node of the `pinned` snapshot that `current` lacks."""
    have = _entries(current)
    return [entry for entry in _entries(pinned) if entry not in have]

def stale(pin, journey, uses):
    """The paths whose blob differs from what `pin` holds: the journey, and
    each steps record the journey uses now or used then."""
    changed = []
    if pin["journey"]["blob"] != journey["blob"]:
        changed.append(journey["record"])
    now = {u["record"]: u["blob"] for u in uses}
    then = {u["record"]: u["blob"] for u in pin.get("uses") or []}
    for record in sorted(set(list(now) + list(then))):
        if now.get(record) != then.get(record):
            changed.append(record)
    return changed

def pin_changed(pin):
    """The pin and each pinned file whose blob differs from the one the
    approval rests on: the pin's against the blob its question named, and
    each file's against the blob the pin holds for it."""
    changed = []
    if pin.get("named") != pin["blob"]:
        changed.append(pin["path"])
    for step in pin["body"].get("steps") or []:
        for kept in [step.get("aria"), (step.get("shot") or {}).get("file")]:
            if kept != None:
                row = board.get(kept["record"])
                if row == None or row["blob"] != kept["blob"]:
                    changed.append(kept["record"])
    return changed

def _approves(pin, answer, approver):
    """Whether `answer` approves `pin`: the approver chose approve, on a
    question that named a pin blob."""
    return answer != None and _by(answer, approver) and answer.get("choice") == "approve" and pin.get("named") != None

def review(pins, asked, answers, approver):
    """The review of one journey: `pins` newest first, each a dict with
    `path`, `body`, `blob` and `named`, the blob its question named;
    `asked`, each pin's question; `answers`, each question's answer body.
    Gives the state and the pin it rests on, before the staleness check:
    unreviewed, awaiting_review, approved or changes_asked, and the newest
    approved pin. An approve answer on a question that named no pin blob
    approves nothing."""
    approved = None
    for pin in pins:
        if _approves(pin, answers.get(asked.get(pin["path"], "")), approver):
            approved = pin
            break
    for pin in pins:
        question = asked.get(pin["path"])
        if question == None:
            continue
        answer = answers.get(question)
        if answer == None or not _by(answer, approver):
            return "awaiting_review", pin, question, answer, approved
        if _approves(pin, answer, approver):
            return "approved", pin, question, answer, approved
        if answer.get("choice") == "changes":
            return "changes_asked", pin, question, answer, approved
        return "awaiting_review", pin, question, answer, approved
    return "unreviewed", None, None, None, approved

def _by(answer, approver):
    return (answer.get("by") or {}).get("person") == approver

def named_blob(text, pin):
    """The blob a question's text names for `pin`, after `<pin> at blob `
    where the pin's path starts the text or follows a space, or None."""
    key = pin + " at blob "
    at = text.find(key)
    for _ in range(len(text)):
        if at < 0 or at == 0 or text[at - 1] in " \n":
            break
        at = text.find(key, at + 1)
    if at < 0:
        return None
    blob = ""
    for c in text[at + len(key):].elems():
        if c not in "0123456789abcdef":
            break
        blob += c
    return blob if len(blob) in (40, 64) else None

def questions(pins, named = None):
    """Each pin's question, of those in `pins`: the newest question that
    names the pin in its refs and is not withdrawn. With `named`, it keeps
    the blob each pin's question names for that pin, by pin."""
    asked = {}
    for kind in QUESTIONS:
        for row in board.records(type = kind):
            body = row["body"] or {}
            if body.get("status") == "withdrawn":
                continue
            when = body.get("asked") or ""
            for ref in body.get("refs") or []:
                if ref in pins and (ref not in asked or asked[ref][1] < when):
                    asked[ref] = (row["path"], when)
                    if named != None:
                        named[ref] = named_blob(body.get("question") or "", ref)
    return {pin: found[0] for pin, found in asked.items()}

def answers(questions):
    """The answer to each question in `questions`, by question."""
    found = {}
    for kind in ANSWERS:
        for row in board.records(type = kind):
            body = row["body"] or {}
            if body.get("question") in questions:
                found[body["question"]] = body
    return found

def approvals(under = None):
    """The pins under `under` by journey, newest first, each pin's question,
    and each question's answer."""
    pins = {}
    for row in board.records(type = PIN, under = under):
        body = row["body"] or {}
        journey = (body.get("journey") or {}).get("record")
        if journey != None:
            pins.setdefault(journey, []).append({"path": row["path"], "body": body, "blob": row["blob"]})
    paths = {}
    for journey in list(pins):
        pins[journey] = sorted(pins[journey], key = lambda p: (p["body"].get("taken") or "", p["path"]), reverse = True)
        for p in pins[journey]:
            paths[p["path"]] = True
    named = {}
    asked = questions(paths, named)
    for journey in pins:
        for p in pins[journey]:
            p["named"] = named.get(p["path"])
    return pins, asked, answers({q: True for q in asked.values()})

def reapproval(journeys, pins, current, approver):
    """What a merge question needs to re-approve `journeys`: for each, the
    newest of its `pins` whose journey and steps blobs are `current`. With
    one for each, `text` names each journey, pin and pin blob, and `refs`
    each journey and pin; else `missing` gives the commands that make one."""
    lines = []
    refs = []
    missing = []
    for path in journeys:
        journey, uses = current(path)
        found = [p for p in pins.get(path, []) if not stale(p["body"], journey, uses)]
        if found:
            lines.append("- %s, pinned as %s at blob %s" % (path, found[0]["path"], found[0]["blob"]))
            refs.extend([path, found[0]["path"]])
        else:
            missing.append({
                "journey": path,
                "run": "board call journeys.run --path %s --out <out>" % (board.quote(path) or "<journey>"),
                "pin": "board call journeys.pin --out <out> --approver %s" % (board.quote(approver) or "<approver>"),
            })
    if missing:
        return {"ready": False, "text": None, "refs": [], "missing": missing}
    text = None
    if lines:
        text = "Approving also approves each journey this change edits, as the run pinned for it shows it:\n" + "\n".join(lines)
    return {"ready": True, "text": text, "refs": refs, "missing": []}

def pin_checks(result, pinned, folder):
    """Adds the pin's checks to a step's result: each node of the pinned
    accessibility snapshot the new one lacks fails, and a screenshot that
    differs past the threshold marks the step "looks different"."""
    aria = pinned.get("aria")
    if aria != None:
        kept = board.get(aria["record"])
        snapshot = read_file("%s/%s.yml" % (folder, result["id"]))
        if kept == None or kept.get("text") == None:
            result["checks"].append({"line": "pin: " + aria["record"], "ok": None, "missing": aria["record"]})
        elif kept["blob"] != aria["blob"]:
            result["checks"].append({"line": "pin: " + aria["record"], "ok": None, "missing": CHANGED % aria["record"]})
        elif snapshot == None:
            result["checks"].append({"line": "pin: " + aria["record"], "ok": None, "missing": "%s/%s.yml" % (folder, result["id"])})
        else:
            lost = aria_missing(kept["text"], snapshot)
            for entry in lost:
                result["checks"].append({"line": "pin: " + entry, "ok": False})
            if not lost:
                result["checks"].append({"line": "pin: " + aria["record"], "ok": True})
    shot = pinned.get("shot")
    kept = board.get(shot["file"]["record"]) if shot != None else None
    if shot != None and (kept == None or kept["blob"] != shot["file"]["blob"]):
        result["checks"].append({"line": "pin shot: " + shot["name"], "ok": None, "missing": shot["file"]["record"] if kept == None else CHANGED % shot["file"]["record"]})
    elif shot != None:
        name = shot["name"]
        blob = blob_of("%s/%s.png" % (folder, name))
        check = {"line": "pin shot: " + name, "ok": True, "pinned": shot["file"]["record"]}
        if blob == None:
            check["look"] = "not measured"
        elif blob == shot["file"]["blob"]:
            check["look"] = "same"
        else:
            ratio = ratio_of(folder, name)
            if ratio == None:
                check["look"] = "not measured"
                check["note"] = UNMEASURED % (name, name)
            elif ratio > shot["threshold"]:
                check["ratio"] = ratio
                check["look"] = "different"
                check["file"] = name + ".png"
                if file_exists("%s/%s.diff.png" % (folder, name)):
                    check["diff"] = name + ".diff.png"
            else:
                check["ratio"] = ratio
                check["look"] = "within threshold"
        result["checks"].append(check)

def looks(checks):
    found = [c["look"] for c in checks if c.get("look")]
    if "different" in found:
        return "different"
    if "not measured" in found:
        return "not measured"
    return None

def tidy_lines(input, now):
    """The removal lines of each old pin the approver never approved."""
    folder = "/journeys/" + input["app"]
    before = now - input.get("days", 14) * 86400
    pins, asked, answers = approvals(folder)
    lines = []
    for journey in sorted(pins):
        for pin in pins[journey]:
            question = asked.get(pin["path"])
            answer = answers.get(question) if question != None else None
            if question != None and answer == None:
                continue
            if answer != None and (answer.get("by") or {}).get("person") == input["approver"] and answer.get("choice") == "approve":
                continue
            taken = time.moment(pin["body"].get("taken") or "")
            if taken == None or taken > before:
                continue
            files = []
            for step in pin["body"].get("steps") or []:
                if step.get("aria"):
                    files.append(step["aria"]["record"])
                if step.get("shot"):
                    files.append(step["shot"]["file"]["record"])
            lines.append({"path": pin["path"], "remove": True})
            lines.extend([{"path": f, "remove": True} for f in sorted(files) if board.get(f) != None])
    return {"app": input["app"], "lines": lines}
