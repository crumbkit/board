# The journeys plugin: user journeys as journeys/journey/v1 Markdown records,
# shared step sequences as journeys/steps/v1, and capabilities that check,
# run, judge, record and draw them (plugins/journeys/README.md).

load("parse.star", "fill", "keep_line", "lint", "parse")
load("checks.star", "check_json", "check_see", "output_matches", "pointer_values")
load("tree.star", "build", "groups_left_out")

JOURNEY = "journeys/journey/v1"
STEPS = "journeys/steps/v1"
RUN = "runs/run/v1"
MARK = "\x1ejourneys "
CAP = 65536
BAD = ("fail", "blocked")
NOT_JSON = {"journeys": "not json"}

# Reading records.

def _get(path, kind):
    """The record at `path`, refusing unless it is a valid `kind`."""
    row = board.get(path, folder = True)
    if row == None or (row["type"] == None and row.get("blob") == None):
        refuse("journeys::journey::not_found", "nothing is at %s" % path, "run `board ls %s` to see what is there" % (board.quote(path.rpartition("/")[0] or "/") or "<folder>"), fields = {"path": path})
    if row["type"] != kind:
        refuse("journeys::journey::wrong_type", "%s is not a %s but a %s" % (path, kind, row["type"] or "file with no type"), "name a %s record" % kind, fields = {"path": path, "type": row["type"]})
    return row

def _resolver():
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
        return seen[path]

    return resolve

def _parsed(row):
    body = row["body"] or {}
    return parse(row["prose"] or "", body.get("changes", "reads"), _resolver())

# The caller's out folder, through the programs plugin.json declares.

def _read(file):
    """The file's text, or None when there is none."""
    out, err = board.run(programs.read, file = file)
    if err != None:
        refuse("journeys::out::unreadable", "%s could not be read: %s" % (file, err["message"]), err["hint"], fields = {"file": file})
    if out["exit"] == 3:
        return None
    if out["exit"] != 0:
        refuse("journeys::out::unreadable", "%s could not be read: %s" % (file, out["stderr"].strip()), "check the folder's permissions", fields = {"file": file})
    return out["stdout"]

def _exists(file):
    out, err = board.run(programs.exists, file = file)
    return err == None and out["exit"] == 0

def _write(file, text):
    out, err = board.run(programs.write, file = file, stdin = text)
    if err != None or out["exit"] != 0:
        why = err["message"] if err != None else out["stderr"].strip()
        refuse("journeys::out::unwritable", "%s could not be written: %s" % (file, why), "check that the folder can be written", fields = {"file": file})

def _load(folder, needed = False):
    text = _read(folder + "/steps.json")
    if text == None:
        if needed:
            refuse("journeys::out::not_run", "no journey has run into %s: it holds no steps.json" % folder, "run `board call journeys.run --path <journey> --out %s` first" % (board.quote(folder) or "<folder>"), fields = {"out": folder})
        return None
    state = json.decode(text, default = NOT_JSON)
    if state == NOT_JSON or type(state) != "dict" or "steps" not in state or "journey" not in state:
        refuse("journeys::out::not_run", "%s/steps.json is not a journey run's" % folder, "give the folder a journeys run wrote", fields = {"out": folder})
    return state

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

def _step_verdict(result):
    checks = result["checks"]
    if [c for c in checks if c["ok"] == False]:
        return "fail"
    if [c for c in checks if c.get("missing")]:
        return "blocked"
    if [c for c in checks if c["ok"] == None]:
        return "unjudged"
    return "pass"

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
            "failed": [c["line"] for c in step["checks"] if c["ok"] == False],
            "judge": [c["line"] for c in step["checks"] if c.get("judge") and c["ok"] == None],
        })
    return {"journey": state["journey"], "verdict": state["verdict"], "file": folder + "/steps.json", "steps": steps}

def _save(folder, state):
    state["verdict"] = _journey_verdict(state["steps"])
    _write(folder + "/steps.json", json.encode(state) + "\n")

# Running one step.

def _script(commands):
    """One bash script that runs each command with its output kept apart,
    then prints a framed status, stdout and stderr for it (`_framed`)."""
    cap = str(CAP)
    lines = [
        "set -o pipefail",
        "journeys_dir=$(mktemp -d) || exit 97",
        "trap 'rm -rf \"$journeys_dir\"' EXIT",
        "journeys_emit() {",
        "  printf '\\036journeys status %s %s\\n' \"$1\" \"$2\"",
        "  printf '\\036journeys stdout %s\\n' \"$1\"; head -c " + cap + " \"$journeys_dir/out\"",
        "  printf '\\n\\036journeys stderr %s\\n' \"$1\"; head -c " + cap + " \"$journeys_dir/err\"",
        "  printf '\\n\\036journeys size %s %s %s\\n' \"$1\" \"$(($(wc -c < \"$journeys_dir/out\")))\" \"$(($(wc -c < \"$journeys_dir/err\")))\"",
        "}",
    ]
    for n, text in enumerate(commands):
        lines.append("{ " + text + "\n} >\"$journeys_dir/out\" 2>\"$journeys_dir/err\" </dev/null; journeys_emit " + str(n + 1) + " $?")
    return "\n".join(lines) + "\n"

def _framed(stdout):
    """Each command's status, stdout and stderr from the step's framed output."""
    found = {}
    for chunk in stdout.split(MARK)[1:]:
        header, _, body = chunk.partition("\n")
        words = header.split(" ")
        if len(words) < 2 or not words[1].isdigit():
            continue
        entry = found.setdefault(int(words[1]), {"status": None, "stdout": "", "stderr": "", "truncated": False})
        if words[0] == "status" and len(words) == 3 and words[2].isdigit():
            entry["status"] = int(words[2])
        elif words[0] in ("stdout", "stderr"):
            entry[words[0]] = body[:-1] if body.endswith("\n") else body
        elif words[0] == "size" and len(words) == 4:
            sizes = [int(w.strip()) for w in words[2:] if w.strip().isdigit()]
            entry["truncated"] = len([s for s in sizes if s > CAP]) > 0
    return found

def _run_step(step, folder, values):
    result = {"id": step["id"], "checks": []}
    if step["source"] != None:
        result["from"] = step["source"]
    texts = [c["text"] for c in step["commands"]] + [l["text"] for l in step["lines"] if l["kind"] != "expect"]
    unbound = []
    for text in texts:
        for name in fill(text, values)[1]:
            if name not in unbound:
                unbound.append(name)
    if unbound:
        result["verdict"] = "blocked"
        result["reason"] = "unbound " + ", ".join(["{%s}" % n for n in sorted(unbound)])
        return result
    stdout = ""
    if step["commands"]:
        filled = [fill(c["text"], values)[0] for c in step["commands"]]
        ran, err = board.run(programs.bash, stdin = _script(filled))
        if err != None and err["code"] != "board::plugin::program_timeout":
            result["verdict"] = "blocked"
            result["reason"] = "bash could not start: " + err["message"]
            return result
        if err != None:
            result["checks"].append({"line": "the step's commands finish: " + err["message"], "ok": False})
        framed = _framed(ran["stdout"] if ran != None else "")
        result["commands"] = []
        for n, command in enumerate(step["commands"]):
            got = framed.get(n + 1, {"status": None, "stdout": "", "stderr": "", "truncated": False})
            status = got["status"]
            stdout = got["stdout"]
            result["commands"].append({"command": filled[n], "status": status, "stdout": stdout, "stderr": got["stderr"], "truncated": got["truncated"]})
            want = command["status"]
            ok = status != None and (status != 0 if want == "failed" else str(status) == want)
            result["checks"].append({"line": "%d: ? %s" % (n + 1, want), "ok": ok, "got": status})
            if command["output"]:
                expected = [fill(line, values)[0] for line in command["output"]]
                lines = (stdout + got["stderr"]).split("\n")
                if lines and lines[-1] == "":
                    lines = lines[:-1]
                result["checks"].append({"line": "%d: output" % (n + 1), "ok": output_matches(expected, lines)})
    doc = None
    for line in step["lines"]:
        text = fill(line["text"], values)[0]
        check = {"line": "%s: %s" % (line["kind"], text)}
        if line["kind"] in ("json", "keep"):
            if doc == None:
                doc = json.decode(stdout, default = NOT_JSON)
            if line["kind"] == "json":
                if doc == NOT_JSON:
                    check["ok"] = False
                    check["got"] = "stdout is not JSON"
                else:
                    ok, got = check_json(text, doc)
                    check["ok"] = ok
                    check["got"] = got
            else:
                name, where = keep_line(text)
                got = [stdout.strip()] if where == "stdout" else (pointer_values(doc, where) if doc != NOT_JSON else [])
                check["ok"] = len(got) == 1
                check["got"] = got
                if len(got) == 1:
                    values[name] = got[0] if type(got[0]) == "string" else json.encode(got[0])
        elif line["kind"] == "see":
            snapshot = _read("%s/%s.yml" % (folder, step["id"]))
            if snapshot == None:
                check["ok"] = None
                check["missing"] = "%s/%s.yml" % (folder, step["id"])
            else:
                check["ok"] = check_see(text, snapshot)
        elif line["kind"] == "shot":
            shot = "%s/%s.png" % (folder, text)
            if _exists(shot):
                check["ok"] = True
                check["file"] = text + ".png"
            else:
                check["ok"] = None
                check["missing"] = shot
        else:
            check["ok"] = None
            check["judge"] = True
        result["checks"].append(check)
    result["verdict"] = _step_verdict(result)
    if result["verdict"] == "blocked":
        result["reason"] = "missing " + ", ".join([c["missing"] for c in result["checks"] if c.get("missing")])
    return result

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
    journey = _parsed(row)
    problems = lint(journey)
    if problems:
        _problems_refusal(path, problems)
    for step in journey["steps"]:
        source = step["source"]
        mount = _mounted(source) if source != None else None
        if mount != None:
            refuse("journeys::run::mounted", "%s uses %s, which is reached through the mount %s, and a mount brings data, never commands to run" % (path, source, mount), "copy the steps into a steps record in this board, or run the journey from the board that holds them", fields = {"path": source, "mount": mount})
    if input.get("stop") and input.get("continue"):
        refuse("journeys::run::both", "--stop and --continue were both given", "give one of them, or neither for the journey's own rule", fields = {})
    state = _load(folder) or {"journey": path, "changes": journey["changes"], "started": _now(), "steps": []}
    if state["journey"] != path:
        refuse("journeys::out::other_journey", "%s holds the run of %s, not of %s" % (folder, state["journey"], path), "give each journey a folder of its own, such as <dir>/<journey name>", fields = {"out": folder, "journey": state["journey"]})
    state["journey_blob"] = row["blob"]
    values = {"run": _hex(_seconds(), 6), "board": board.context()["root"] or ""}
    values.update(state.get("vars", {}))
    for pair in input.get("var", []):
        key, sep, value = pair.partition("=")
        if not sep or not key:
            refuse("journeys::run::bad_var", "%s is not name=value" % pair, "give each --var as name=value, such as --var workspace=w1", fields = {"var": pair})
        values[key] = value
    stop = input.get("stop", False) or (not input.get("continue", False) and journey["changes"] != "reads")
    parts = input.get("parts") or ["before", "steps", "after"]
    done = {s["id"]: s for s in state["steps"]}
    before_failed = done.get("before", {}).get("verdict") in BAD
    failed = False
    if "before" in parts and (journey["before"]["commands"] or journey["before"]["lines"]):
        done["before"] = _run_step(journey["before"], folder, values)
        before_failed = done["before"]["verdict"] in BAD
    if "steps" in parts:
        for step in journey["steps"]:
            if before_failed or (failed and stop):
                done[step["id"]] = {"id": step["id"], "verdict": "skipped", "checks": [], "reason": "an earlier step failed"}
                if step["source"] != None:
                    done[step["id"]]["from"] = step["source"]
                continue
            done[step["id"]] = _run_step(step, folder, values)
            failed = failed or done[step["id"]]["verdict"] in BAD
    if "after" in parts and (journey["after"]["commands"] or journey["after"]["lines"]):
        done["after"] = _run_step(journey["after"], folder, values)
    ids = ["before"] + [s["id"] for s in journey["steps"]] + ["after"]
    state["steps"] = [done[i] for i in ids if i in done]
    state["vars"] = {k: v for k, v in values.items() if not k.startswith("url:") and not k.startswith("port:") and k != "board"}
    state["finished"] = _now()
    _save(folder, state)
    return _summary(state, folder)

def judge(input):
    folder = input["out"].rstrip("/")
    state = _load(folder, needed = True)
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
        step["verdict"] = _step_verdict(step)
    if input.get("cause"):
        step["cause"] = input["cause"]
    _save(folder, state)
    return _summary(state, folder)

def _stem(path):
    name = path.rpartition("/")[2]
    return name[:-3] if name.endswith(".md") else name

def _note(state):
    bad = [s for s in state["steps"] if s["verdict"] in BAD]
    if state["verdict"] == "pass" or not bad:
        return None
    first = bad[0]
    lines = [c["line"] for c in first["checks"] if c["ok"] == False] or [first.get("reason", "")]
    prefix = "blocked: " if state["verdict"] == "blocked" else "%s defect " % first.get("cause", "unclassified")
    return prefix + "at step %s: " % first["id"] + "; ".join(lines)

def _evidence(state, base):
    """The batch lines of one journey's evidence: each command's stdout and
    stderr as its own file, `<step>/<n>.stdout` and `.stderr`, then the
    steps.json that names them in place of their text."""
    lines = []
    steps = []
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
        steps.append(copy)
    written = dict(state)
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
        state = _load(folder, needed = True)
        if state["verdict"] == "unjudged":
            waiting = [s["id"] for s in state["steps"] if s["verdict"] == "unjudged"]
            refuse("journeys::record::unjudged", "%s has expect lines no one judged, in %s" % (folder, ", ".join(waiting)), "run `board call journeys.judge --out %s --step <step> --verdict pass|fail --why '<evidence>'` for each" % (board.quote(folder) or "<folder>"), fields = {"out": folder, "steps": waiting})
        case = _stem(state["journey"])
        base = "%s/evidence/%s/%s" % (suite, run_id, case)
        lines.extend(_evidence(state, base))
        failed = [s["id"] for s in state["steps"] if s["verdict"] == "fail"]
        for step in state["steps"]:
            if step["id"] in failed:
                for check in step["checks"]:
                    if check.get("file"):
                        shots.append({"file": folder + "/" + check["file"], "path": base + "/" + check["file"]})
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
        key, sep, value = pair.partition("=")
        if not sep or not key:
            refuse("journeys::record::bad_version", "%s is not name=value" % pair, "give each --version as name=value, such as --version mytool=1.2.0", fields = {"version": pair})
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
            held = last.get(result["case"])
            if held == None or held["finished"] < when:
                evidence = result.get("evidence") or []
                last[result["case"]] = {"run": row["path"], "outcome": result["outcome"], "finished": when, "note": result.get("note"), "evidence": evidence[0] if evidence else None}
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
        journeys.append((row["path"], body, parsed, last.get(_stem(row["path"]))))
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
            found.append({"path": row["path"], "reasons": reasons})
    return {"journeys": found, "uncovered": [p for p in changed if p not in covered]}
