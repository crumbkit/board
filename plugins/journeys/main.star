# The journeys plugin: user journeys as journeys/journey/v1 Markdown records,
# shared step sequences as journeys/steps/v1, and capabilities that check,
# run, judge, record and draw them (plugins/journeys/README.md).

load("parse.star", "lint", "parse")
load("step.star", "run_step", "step_verdict")
load("secret.star", "finish", "redact", "secrets")
load("tree.star", "build", "groups_left_out", "stem")
load("outs.star", "hashed", "load_run", "read_file", "snapshot_diff", "write_file")
load("pin.star", "PIN", "approvals", "pin_changed", "questions", "reapproval", "review", "rewrite", "stale", "tidy_lines")

JOURNEY = "journeys/journey/v1"
STEPS = "journeys/steps/v1"
RUN = "runs/run/v1"
BAD = ("fail", "blocked")

# Reading records.

def _get(path, kind):
    """The record at `path`, refusing unless it is a valid `kind`."""
    row = board.get(path, folder = True)
    if row == None or (row["type"] == None and row.get("blob") == None):
        refuse("journeys::journey::not_found", "nothing is at %s" % path, "run `board ls %s` to see what is there" % (board.quote(path.rpartition("/")[0] or "/") or "<folder>"), fields = {"path": path})
    if row["type"] != kind:
        refuse("journeys::journey::wrong_type", "%s is not a %s but a %s" % (path, kind, row["type"] or "file with no type"), "name a %s record" % kind, fields = {"path": path, "type": row["type"]})
    return row

def _resolver(blobs = None):
    """A function that reads a steps record for `parse`, keeping each
    record's blob in `blobs` when given."""
    seen = {}

    def resolve(path):
        if path not in seen:
            row = board.get(path)
            if row == None:
                seen[path] = "no steps record is at " + path
            elif row["type"] != STEPS:
                seen[path] = "%s is not a %s" % (path, STEPS)
            else:
                seen[path] = (row["prose"] or "", row["body"] or {})
                if blobs != None:
                    blobs[path] = row["blob"]
        return seen[path]

    return resolve

def _parsed(row, blobs = None):
    body = row["body"] or {}
    return parse(row["prose"] or "", body.get("changes", "reads"), _resolver(blobs))

def _uses(journey, blobs):
    """Each steps record the journey uses, in order, with its blob."""
    found = []
    for step in journey["steps"]:
        source = step["source"]
        if source != None and source in blobs and source not in [u["record"] for u in found]:
            found.append({"record": source, "blob": blobs[source]})
    return found

def _seconds():
    """The call's start, in Unix seconds."""
    return time.moment(board.clock()["now"])

def _now():
    return time.utc(_seconds())

def _hex(number, digits):
    out = ""
    for _ in range(digits):
        out = "0123456789abcdef"[number % 16] + out
        number = number // 16
    return out

# Verdicts.

def _journey_verdict(steps):
    verdicts = [s["verdict"] for s in steps]
    for verdict in ["fail", "blocked", "unjudged"]:
        if verdict in verdicts:
            return verdict
    return "pass" if "pass" in verdicts else "skipped"

def _summary(state, folder):
    steps = []
    for step in state["steps"]:
        steps.append({
            "id": step["id"],
            "verdict": step["verdict"],
            "from": step.get("from"),
            "reason": step.get("reason"),
            "cause": step.get("cause"),
            "looks": step.get("looks"),
            "failed": [c["line"] for c in step["checks"] if c["ok"] == False],
            "judge": [c["line"] for c in step["checks"] if c.get("judge") and c["ok"] == None],
        })
    return {"journey": state["journey"], "verdict": state["verdict"], "file": folder + "/steps.json", "steps": steps}

def _save(folder, state):
    state["verdict"] = _journey_verdict(state["steps"])
    write_file(folder + "/steps.json", json.encode(state) + "\n")

# Capabilities.

def _mounted(path):
    for mount in board.records(type = "board/mount/v1"):
        if path.startswith(mount["path"] + "/"):
            return mount["path"]
    return None

def _problems_refusal(path, problems):
    refuse(
        "journeys::journey::invalid",
        "%s has %d problem%s, so nothing ran: %s" % (path, len(problems), "" if len(problems) == 1 else "s", "; ".join(problems[:5])),
        "run `board call journeys.check --path %s` and fix each problem" % (board.quote(path) or "<journey>"),
        fields = {"path": path, "problems": problems},
    )

def run(input):
    path = input["path"]
    folder = input["out"].rstrip("/")
    mount = _mounted(path)
    if mount != None:
        refuse("journeys::run::mounted", "%s is reached through the mount %s, and a mount brings data, never commands to run" % (path, mount), "run the journey from the board that holds it, with `board -C <that board> call journeys.run`", fields = {"path": path, "mount": mount})
    row = _get(path, JOURNEY)
    blobs = {}
    journey = _parsed(row, blobs)
    problems = lint(journey)
    if problems:
        _problems_refusal(path, problems)
    pinned = {}
    if input.get("pin"):
        pin = _get(input["pin"], PIN)
        if pin["body"]["journey"]["record"] != path:
            refuse("journeys::run::other_pin", "%s pins %s, not %s" % (input["pin"], pin["body"]["journey"]["record"], path), "give a pin of this journey, from `board ls %s`" % (board.quote(_pins_folder(path)) or "<pins folder>"), fields = {"pin": input["pin"], "journey": pin["body"]["journey"]["record"]})
        pinned = {s["step"]: s for s in pin["body"].get("steps") or []}
    for step in journey["steps"]:
        source = step["source"]
        mount = _mounted(source) if source != None else None
        if mount != None:
            refuse("journeys::run::mounted", "%s uses %s, which is reached through the mount %s, and a mount brings data, never commands to run" % (path, source, mount), "copy the steps into a steps record in this board, or run the journey from the board that holds them", fields = {"path": source, "mount": mount})
    if input.get("stop") and input.get("continue"):
        refuse("journeys::run::both", "--stop and --continue were both given", "give one of them, or neither for the journey's own rule", fields = {})
    state = load_run(folder) or {"journey": path, "changes": journey["changes"], "started": _now(), "steps": []}
    if state["journey"] != path:
        refuse("journeys::out::other_journey", "%s holds the run of %s, not of %s" % (folder, state["journey"], path), "give each journey a folder of its own, such as <dir>/<journey name>", fields = {"out": folder, "journey": state["journey"]})
    state["journey_blob"] = row["blob"]
    state["uses"] = _uses(journey, blobs)
    if input.get("pin"):
        state["pin"] = input["pin"]
    values = {"run": _hex(_seconds(), 6), "board": board.context()["root"] or ""}
    values.update(state.get("vars", {}))
    for pair in input.get("var", []):
        key, _, value = pair.partition("=")
        values[key] = value
    found = secrets(input.get("secret", []))
    values.update(found)
    stop = input.get("stop", False) or (not input.get("continue", False) and journey["changes"] != "reads")
    parts = input.get("parts") or ["before", "steps", "after"]
    done = {s["id"]: s for s in state["steps"]}
    before_failed = done.get("before", {}).get("verdict") in BAD
    failed = False
    if "before" in parts and (journey["before"]["commands"] or journey["before"]["lines"]):
        done["before"] = run_step(journey["before"], folder, values)
        before_failed = done["before"]["verdict"] in BAD
    if "steps" in parts:
        for step in journey["steps"]:
            if before_failed or (failed and stop):
                done[step["id"]] = {"id": step["id"], "verdict": "skipped", "checks": [], "reason": "an earlier step failed"}
                if step["source"] != None:
                    done[step["id"]]["from"] = step["source"]
                continue
            done[step["id"]] = run_step(step, folder, values, pinned.get(step["id"]))
            failed = failed or done[step["id"]]["verdict"] in BAD
    if "after" in parts and (journey["after"]["commands"] or journey["after"]["lines"]):
        done["after"] = run_step(journey["after"], folder, values)
    ids = ["before"] + [s["id"] for s in journey["steps"]] + ["after"]
    state["steps"] = [done[i] for i in ids if i in done]
    state["vars"] = {k: v for k, v in values.items() if not k.startswith("url:") and not k.startswith("port:") and k != "board" and k not in found}
    state["finished"] = _now()
    redact(state, found)
    _save(folder, state)
    return finish(_summary(state, folder), state, folder, found)

def judge(input):
    folder = input["out"].rstrip("/")
    state = load_run(folder, needed = True)
    found = [s for s in state["steps"] if s["id"] == input["step"]]
    if not found:
        refuse("journeys::judge::no_step", "%s/steps.json has no step %s" % (folder, input["step"]), "name one of: " + ", ".join([s["id"] for s in state["steps"]]), fields = {"step": input["step"], "steps": [s["id"] for s in state["steps"]]})
    step = found[0]
    verdict = input.get("verdict")
    if verdict != None and not [c for c in step["checks"] if c.get("judge")]:
        refuse("journeys::judge::no_expect", "step %s has no expect line to judge; it is %s" % (step["id"], step["verdict"]), "judge a step the run's summary lists under judge, or give only --cause for a failed step", fields = {"step": step["id"], "verdict": step["verdict"]})
    if verdict != None:
        for check in step["checks"]:
            if check.get("judge"):
                check["ok"] = verdict == "pass"
                check["why"] = input.get("why", "")
        step["verdict"] = step_verdict(step)
    if input.get("cause"):
        step["cause"] = input["cause"]
    _save(folder, state)
    return _summary(state, folder)

def _note(state):
    bad = [s for s in state["steps"] if s["verdict"] in BAD]
    if state["verdict"] == "pass" or not bad:
        return None
    first = bad[0]
    lines = [c["line"] for c in first["checks"] if c["ok"] == False] or [first.get("reason", "")]
    prefix = "blocked: " if state["verdict"] == "blocked" else "%s defect " % first.get("cause", "unclassified")
    return prefix + "at step %s: " % first["id"] + "; ".join(lines)

def _snapshot(step, folder, base, previous, lines):
    """Adds the step's accessibility snapshot to the evidence lines: the
    whole snapshot for a failed step, else a diff from the snapshot of the
    step before it that has one. Gives the step's `snapshot` field and the
    snapshot it read, as the next step's `previous`."""
    text = read_file("%s/%s.yml" % (folder, step["id"]))
    if text == None:
        return None, previous
    against = previous[0] if previous != None else None
    if step["verdict"] == "fail":
        path = "%s/%s.yml" % (base, step["id"])
        lines.append({"path": path, "text": text})
        return {"kind": "full", "file": path, "against": None}, (step["id"], text)
    diff = snapshot_diff(previous[1] if previous != None else "", text, against + ".yml" if against != None else "/dev/null", step["id"] + ".yml")
    if diff == None:
        return {"kind": "same", "file": None, "against": against}, (step["id"], text)
    path = "%s/%s.aria.diff" % (base, step["id"])
    lines.append({"path": path, "text": diff})
    return {"kind": "diff", "file": path, "against": against}, (step["id"], text)

def _evidence(state, base, folder):
    """The batch lines of one journey's evidence: each command's stdout and
    stderr as its own file, `<step>/<n>.stdout` and `.stderr`, each step's
    accessibility snapshot as a diff from the step before, or whole for a
    failed step, then the steps.json that names them in place of their
    text."""
    lines = []
    steps = []
    previous = None
    for step in state["steps"]:
        commands = []
        for n, command in enumerate(step.get("commands", [])):
            kept = {k: v for k, v in command.items() if k not in ("stdout", "stderr")}
            for stream in ["stdout", "stderr"]:
                path = "%s/%s/%d.%s" % (base, step["id"], n + 1, stream)
                if command.get(stream):
                    lines.append({"path": path, "text": command[stream]})
                    kept[stream] = path
                else:
                    kept[stream] = None
            commands.append(kept)
        copy = dict(step)
        if "commands" in step:
            copy["commands"] = commands
        snapshot, previous = _snapshot(step, folder, base, previous, lines)
        if snapshot != None:
            copy["snapshot"] = snapshot
        steps.append(copy)
    written = {"$type": "journeys/evidence/v1"}
    written.update(state)
    written["steps"] = steps
    lines.append({"path": base + "/steps", "record": written})
    return lines

def record(input):
    suite = input["suite"].rstrip("/")
    now = _seconds()
    stamp = time.utc(now)
    run_id = input.get("run") or "%sT%sZ-%s" % (stamp[0:10].replace("-", ""), stamp[11:16].replace(":", ""), _hex(now, 4))
    lines = []
    results = []
    shots = []
    started = []
    finished = []
    for given in input["outs"]:
        folder = given.rstrip("/")
        state = load_run(folder, needed = True)
        if state["verdict"] == "unjudged":
            waiting = [s["id"] for s in state["steps"] if s["verdict"] == "unjudged"]
            refuse("journeys::record::unjudged", "%s has expect lines no one judged, in %s" % (folder, ", ".join(waiting)), "run `board call journeys.judge --out %s --step <step> --verdict pass|fail --why '<evidence>'` for each" % (board.quote(folder) or "<folder>"), fields = {"out": folder, "steps": waiting})
        case = stem(state["journey"])
        base = "%s/evidence/%s/%s" % (suite, run_id, case)
        lines.extend(_evidence(state, base, folder))
        failed = [s["id"] for s in state["steps"] if s["verdict"] == "fail"]
        for step in state["steps"]:
            for check in step["checks"]:
                kept = []
                if step["id"] in failed and check.get("file") and not check.get("look"):
                    kept.append(check["file"])
                if check.get("look") == "different":
                    kept.extend([f for f in [check.get("file"), check.get("diff")] if f])
                for file in kept:
                    shot = {"file": folder + "/" + file, "path": base + "/" + file}
                    if shot not in shots:
                        shots.append(shot)
        outcome = {"pass": "pass", "fail": "fail"}.get(state["verdict"], "skipped")
        result = {"case": case, "outcome": outcome, "evidence": [base + "/steps"]}
        note = _note(state)
        if note != None:
            result["note"] = note
        results.append(result)
        if state.get("started"):
            started.append(state["started"])
        if state.get("finished"):
            finished.append(state["finished"])
    counts = {o: len([r for r in results if r["outcome"] == o]) for o in ["pass", "fail", "skipped"]}
    summary = "%d passed, %d failed, %d blocked or skipped, of %d journeys." % (counts["pass"], counts["fail"], counts["skipped"], len(results))
    run_record = {
        "$type": RUN,
        "suite": suite,
        "started": min(started) if started else stamp,
        "finished": max(finished) if finished else stamp,
        "scope": "full" if input.get("full") else "targeted",
        "summary": summary,
        "results": results,
    }
    if input.get("session"):
        run_record["by"] = {"session": input["session"]}
    versions = {}
    for pair in input.get("version", []):
        key, _, value = pair.partition("=")
        versions[key] = value
    if versions:
        run_record["versions"] = versions
    if input.get("setup"):
        run_record["setup"] = input["setup"]
    path = "%s/runs/%s" % (suite, run_id)
    lines.append({"path": path, "record": run_record})
    return {"run": path, "summary": summary, "lines": lines, "shots": shots}

def check(input):
    path = input["path"]
    row = _get(path, JOURNEY)
    journey = _parsed(row)
    problems = lint(journey)
    for ref in board.refs(row)["from"]:
        if ref["code"] != None:
            problems.append("%s: %s (%s)" % (ref["pointer"], ref["target"], ref["code"]))
    steps = []
    for step in [journey["before"]] + journey["steps"] + [journey["after"]]:
        if step["commands"] or step["lines"] or step["id"] not in ("before", "after"):
            kinds = sorted(set([l["kind"] for l in step["lines"]] + (["console"] if step["commands"] else [])))
            steps.append({"id": step["id"], "title": step["title"], "from": step["source"], "lines": kinds})
    return {"path": path, "steps": steps, "problems": problems}

def _last_results(app):
    last = {}
    for row in board.records(type = RUN, under = "/suites/journeys-%s/runs" % app):
        body = row["body"] or {}
        when = body.get("finished") or body.get("started") or ""
        for result in body.get("results", []):
            case = result.get("case") if type(result) == "dict" else None
            if type(case) != "string" or type(result.get("outcome")) != "string":
                continue
            held = last.get(case)
            if held == None or held["finished"] < when:
                evidence = result.get("evidence") or []
                last[case] = {"run": row["path"], "outcome": result["outcome"], "finished": when, "note": result.get("note"), "evidence": evidence[0] if evidence else None}
    return last

def tree(input):
    app = input["app"]
    folder = "/journeys/" + app
    last = _last_results(app)
    resolve = _resolver()
    journeys = []
    problems = []
    titles = {}
    for row in board.records(type = JOURNEY, under = folder):
        full = board.get(row["path"])
        body = full["body"] or {}
        parsed = parse(full["prose"] or "", body.get("changes", "reads"), resolve)
        for problem in parsed["problems"]:
            problems.append({"path": row["path"], "message": problem})
        for step in parsed["steps"]:
            if step["source"] != None and step["source"] not in titles:
                found = resolve(step["source"])
                titles[step["source"]] = found[1].get("title") if type(found) != "string" else None
        journeys.append((row["path"], body, parsed, last.get(stem(row["path"]))))
    nodes, count = build(app, journeys, titles)
    gaps = None
    if "entries" in input:
        covered = []
        for item in journeys:
            covered.append(item[1].get("entry"))
            covered.extend((item[1].get("covers") or {}).get("commands") or [])
        gaps = [e for e in groups_left_out(input["entries"]) if e not in covered]
    return {"app": app, "folder": folder, "journeys": len(journeys), "tree": nodes, "gaps": gaps, "problems": problems}

def _glob_prefix(pattern):
    return pattern[:-2] if pattern.endswith("/**") else None

def affected(input):
    changed = input["paths"]
    found = []
    covered = []
    resolve = _resolver()
    for row in board.records(type = JOURNEY):
        full = board.get(row["path"])
        body = full["body"] or {}
        covers = body.get("covers") or {}
        parsed = parse(full["prose"] or "", body.get("changes", "reads"), resolve)
        used = []
        for step in parsed["steps"]:
            if step["source"] != None and step["source"] not in used:
                used.append(step["source"])
        reasons = []
        for path in changed:
            why = None
            if path == row["path"]:
                why = "the journey itself changed"
            elif path in (covers.get("files") or []):
                why = "covers.files names " + path
            elif path in used:
                why = "it uses the steps record " + path
            else:
                for pattern in covers.get("paths") or []:
                    prefix = _glob_prefix(pattern)
                    if prefix != None and path.startswith(prefix):
                        why = "covers.paths %s holds %s" % (pattern, path)
                        break
            if why != None:
                reasons.append(why)
                if path not in covered:
                    covered.append(path)
        if reasons:
            found.append({"path": row["path"], "reasons": reasons, "edited": _edited(row["path"], used, changed)})
    reapprove = None
    approval = None
    if input.get("approver"):
        pins, asked, answers = approvals()
        reapprove = sorted([j["path"] for j in found if j["edited"] and review(pins.get(j["path"], []), asked, answers, input["approver"])[4] != None])
        approval = reapproval(reapprove, pins, _current, input["approver"])
    return {"journeys": [{"path": j["path"], "reasons": j["reasons"]} for j in found], "uncovered": [p for p in changed if p not in covered], "reapprove": reapprove, "approval": approval}

def _edited(path, used, changed):
    """Whether a change edits the journey's own text or a steps record it uses."""
    return path in changed or len([u for u in used if u in changed]) > 0

# Pins and their approval.

def _pins_folder(path):
    """Where a journey's pins live: `<folder>/pins/<journey name>`."""
    return "%s/pins/%s" % (path.rpartition("/")[0], stem(path))

def _actor(session):
    session = session or board.context()["session"]
    if session and session.startswith("local_") and len(session) > 6:
        return {"session": session}
    return {"program": "board"}

def _current(path):
    """The journey's blob and the steps records it uses now, with theirs."""
    row = board.get(path)
    blobs = {}
    journey = _parsed(row, blobs)
    return {"record": path, "blob": row["blob"]}, _uses(journey, blobs)

def _run_id(now):
    stamp = time.utc(now)
    return "%sT%sZ-%s" % (stamp[0:10].replace("-", ""), stamp[11:16].replace(":", ""), _hex(now, 4))

def pin(input):
    folder = input["out"].rstrip("/")
    state = load_run(folder, needed = True)
    path = state["journey"]
    row = _get(path, JOURNEY)
    blobs = {}
    journey = _parsed(row, blobs)
    uses = _uses(journey, blobs)
    if state.get("journey_blob") != row["blob"] or (state.get("uses") or []) != uses:
        refuse("journeys::pin::stale_run", "%s holds a run of %s or of a steps record it uses as they were before they changed" % (folder, path), "run the journey again with `board call journeys.run --path %s --out <new folder>`, then pin that run" % (board.quote(path) or "<journey>"), fields = {"out": folder, "journey": path})
    prose = row["prose"] or ""
    results = {s["id"]: s for s in state["steps"]}
    own = [s["id"] for s in journey["steps"] if s["source"] == None]
    text = rewrite(prose, own, results, (state.get("vars") or {}).get("run", ""))
    if text != prose:
        whole = row["text"] or ""
        head = whole[:len(whole) - len(prose)] if whole.endswith(prose) else whole
        return {"journey": path, "pin": None, "rewrite": {"path": path, "text": head + text}, "lines": [], "shots": []}
    if state["verdict"] != "pass":
        refuse("journeys::pin::not_passing", "%s holds a run of %s whose verdict is %s, and only a passing run is pinned" % (folder, path, state["verdict"]), "fix what failed, run the journey again and pin that run", fields = {"out": folder, "verdict": state["verdict"]})
    id = input.get("id") or _run_id(_seconds())
    base = "%s/%s" % (_pins_folder(path), id)
    masks = {}
    for pair in input.get("mask", []):
        name, _, locator = pair.partition("=")
        masks.setdefault(name, []).append(locator)
    lines = []
    shots = []
    steps = []
    for step in state["steps"]:
        entry = {"step": step["id"]}
        if [c for c in step["checks"] if c["line"].startswith("see: ")]:
            file = "%s/%s.yml" % (folder, step["id"])
            snapshot = read_file(file)
            if snapshot != None:
                kept = "%s/%s.aria.md" % (base, step["id"])
                lines.append({"path": kept, "expect": "none", "text": snapshot})
                entry["aria"] = {"record": kept, "blob": hashed(file)}
        for check in step["checks"]:
            if check["line"].startswith("shot: ") and check.get("file") and "shot" not in entry:
                name = check["file"][:-len(".png")]
                kept = base + "/" + check["file"]
                shots.append({"file": folder + "/" + check["file"], "path": kept})
                entry["shot"] = {"name": name, "file": {"record": kept, "blob": hashed(folder + "/" + check["file"])}, "threshold": input.get("threshold", 0.002), "mask": masks.get(name, [])}
        if len(entry) > 1:
            steps.append(entry)
    record = {
        "$type": PIN,
        "journey": {"record": path, "blob": row["blob"]},
        "uses": uses,
        "from_out": {"started": state["started"], "run": (state.get("vars") or {}).get("run", "")},
        "taken": _now(),
        "by": _actor(input.get("session")),
        "steps": steps,
    }
    if input.get("run"):
        _get(input["run"], RUN)
        record["from_run"] = input["run"]
    if input.get("platform"):
        record["platform"] = input["platform"]
    if input.get("approver"):
        pins, asked, answers = approvals(_pins_folder(path))
        approved = review(pins.get(path, []), asked, answers, input["approver"])[4]
        if approved != None:
            record["supersedes"] = approved["path"]
    lines.append({"path": base + ".md", "expect": "none", "record": record})
    return {"journey": path, "pin": base + ".md", "rewrite": None, "lines": lines, "shots": shots}

def request_approval(input):
    path = input["pin"]
    row = _get(path, PIN)
    journey = row["body"]["journey"]["record"]
    named = {}
    asked = questions({path: True}, named)
    if path in asked and named.get(path) == row["blob"]:
        refuse("journeys::approval::asked", "%s already has the question %s" % (path, asked[path]), "wait for its answer; pin a new run to ask again", fields = {"pin": path, "question": asked[path]})
    ask = {
        "question": "Do the steps of %s and the run pinned as %s at blob %s show the journey working as you expect?" % (journey, path, row["blob"]),
        "refs": [journey, path],
        "option": ["approve=Approve: these are the journey's expected results.", "changes=Ask for changes, in your words."],
        "context_path": path,
        "agent": "journeys",
    }
    session = input.get("session") or board.context()["session"]
    if session and session.startswith("local_") and len(session) > 6:
        ask["session"] = session
    out, err = board.call("plans.ask", ask)
    if err != None:
        refuse("journeys::approval::refused", "plans.ask refused the question: " + err["message"], err["hint"], fields = {"code": err["code"]})
    return {"pin": path, "journey": journey, "question": out["path"]}

def status(input):
    folder = "/journeys/" + input["app"]
    pins, asked, answers = approvals(folder)
    journeys = []
    for row in board.records(type = JOURNEY, under = folder):
        path = row["path"]
        state, pin, question, answer, approved = review(pins.get(path, []), asked, answers, input["approver"])
        changed = []
        if state == "approved":
            journey, uses = _current(path)
            changed = pin_changed(pin) + stale(pin["body"], journey, uses)
            if changed:
                state = "approval_stale"
        answer = answer or {}
        journeys.append({
            "path": path,
            "state": state,
            "pin": pin["path"] if pin != None else None,
            "question": question,
            "answered": answer.get("answered"),
            "by": (answer.get("by") or {}).get("person"),
            "words": answer.get("words"),
            "approved": approved["path"] if approved != None else None,
            "changed": changed,
        })
    return {"app": input["app"], "journeys": sorted(journeys, key = lambda j: j["path"])}

def tidy(input):
    return tidy_lines(input, _seconds())
