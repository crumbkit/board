# The journeys plugin's steps: one bash per step that runs its commands
# with their output kept apart, and the checks of what they printed.

load("parse.star", "fill", "keep_line", "plain_word", "quoting")
load("checks.star", "check_json", "check_see", "output_matches", "pointer_values")
load("outs.star", "NOT_JSON", "file_exists", "read_file")
load("pin.star", "looks", "pin_checks")

MARK = "\x1ejourneys "
CAP = 65536

def step_verdict(result):
    checks = result["checks"]
    if [c for c in checks if c["ok"] == False]:
        return "fail"
    if [c for c in checks if c.get("missing")]:
        return "blocked"
    if [c for c in checks if c["ok"] == None]:
        return "unjudged"
    return "pass"

def _script(commands, values):
    """One bash script that sets the values the commands use, runs each with
    its output kept apart, then prints its framed status, stdout and stderr."""
    cap = str(CAP)
    lines = [
        "set -o pipefail",
        "journeys_dir=$(mktemp -d) || exit 97",
        "printf '\\036journeys ready\\n'",
        "trap 'rm -rf \"$journeys_dir\"' EXIT",
        "journeys_ms() { perl -MTime::HiRes=time -e 'printf \"%d\", time()*1000' 2>/dev/null; }",
        "journeys_lap() { journeys_now=$(journeys_ms); if [ -n \"$1\" ] && [ -n \"$journeys_now\" ]; then printf '%s' $((journeys_now - $1)); fi; }",
        "journeys_start=$(journeys_ms)",
        "journeys_emit() {",
        "  printf '\\036journeys status %s %s\\n' \"$1\" \"$2\"",
        "  printf '\\036journeys ms %s %s\\n' \"$1\" \"$(journeys_lap \"$journeys_t\")\"",
        "  printf '\\036journeys stdout %s\\n' \"$1\"; head -c " + cap + " \"$journeys_dir/out\"",
        "  printf '\\n\\036journeys stderr %s\\n' \"$1\"; head -c " + cap + " \"$journeys_dir/err\"",
        "  printf '\\n\\036journeys size %s %s %s\\n' \"$1\" \"$(($(wc -c < \"$journeys_dir/out\")))\" \"$(($(wc -c < \"$journeys_dir/err\")))\"",
        "}",
    ]
    used = [(n, values[k]) for n, k in enumerate(sorted(values)) if [c for c in commands if "{%s}" % k in c]]
    lines.extend(["journeys_value_%d='%s'" % (n, v.replace("'", "'\\''")) for n, v in used])
    for n, text in enumerate(commands):
        lines.append("journeys_t=$(journeys_ms); { " + fill(text, values, True)[0] + "\n} >\"$journeys_dir/out\" 2>\"$journeys_dir/err\" </dev/null; journeys_emit " + str(n + 1) + " $?")
    lines.append("printf '\\036journeys ms 0 %s\\n' \"$(journeys_lap \"$journeys_start\")\"")
    return "\n".join(lines) + "\n"

def _framed(stdout):
    """Each command's status, stdout and stderr from the step's framed output."""
    found = {}
    for chunk in stdout.split(MARK)[1:]:
        header, _, body = chunk.partition("\n")
        words = header.split(" ")
        if len(words) < 2 or not words[1].isdigit():
            continue
        entry = found.setdefault(int(words[1]), {"status": None, "stdout": "", "stderr": "", "truncated": False, "ms": None})
        if words[0] == "ms":
            entry["ms"] = int(words[2]) if len(words) == 3 and words[2].isdigit() else None
        elif words[0] == "status" and len(words) == 3 and words[2].isdigit():
            entry["status"] = int(words[2])
        elif words[0] in ("stdout", "stderr"):
            entry[words[0]] = body[:-1] if body.endswith("\n") else body
        elif words[0] == "size" and len(words) == 4:
            sizes = [int(w.strip()) for w in words[2:] if w.strip().isdigit()]
            entry["truncated"] = len([s for s in sizes if s > CAP]) > 0
    return found

def _lines(text):
    """`text`'s lines, without the empty one after a final newline."""
    lines = text.split("\n")
    return lines[:-1] if lines[-1] == "" else lines

def _segments(step):
    """The step's commands as `(start, end)` runs of one bash each. A new run
    starts at the first command after a `keep:` line that fills the line's
    name, so that command gets the kept value."""
    count = len(step["commands"])
    cuts = [0, count]
    for line in step["lines"]:
        kept = keep_line(line["text"]) if line["kind"] == "keep" else None
        cuts.extend([n for n in range(line["after"], count) if kept and "{%s}" % kept[0] in step["commands"][n]["text"]][:1])
    cuts = sorted(set(cuts))
    return [(cuts[i], cuts[i + 1]) for i in range(len(cuts) - 1)]

def run_step(step, folder, values, pinned = None):
    result = {"id": step["id"], "checks": []}
    if step["source"] != None:
        result["from"] = step["source"]
    texts = [c["text"] for c in step["commands"]] + [l["text"] for l in step["lines"] if l["kind"] != "expect"]
    kept = [keep_line(l["text"])[0] for l in step["lines"] if l["kind"] == "keep" and keep_line(l["text"])]
    unbound = []
    for text in texts:
        for name in fill(text, values)[1]:
            if name not in unbound and name not in kept:
                unbound.append(name)
    heredoc = [c["text"] for c in step["commands"] if quoting(c["text"])[1] and fill(c["text"], {})[1]]
    if unbound or heredoc:
        result["verdict"] = "blocked"
        result["reason"] = "unbound " + ", ".join(["{%s}" % n for n in sorted(unbound)]) if unbound else ("the command %s opens a heredoc (<<) and holds a {name}; give the value with printf, such as printf '%%s\\n' {name} | cat" % heredoc[0])
        return result
    for line in step["lines"]:
        shot = fill(line["text"], values)[0]
        if line["kind"] == "shot" and not plain_word(shot):
            result["verdict"] = "blocked"
            result["reason"] = "the shot name %s is not letters, digits, - and _, starting with a letter or digit" % shot
            return result
    outs = []
    checks = {}
    for start, end in _segments(step):
        fills = [fill(c["text"], values) for c in step["commands"][start:end]]
        filled = [f[0] for f in fills]
        left = sorted(set([n for f in fills for n in f[1]]))
        if left:
            result["checks"].append({"line": "%d: unbound %s" % (start + 1, ", ".join(["{%s}" % n for n in left])), "ok": False})
            outs.extend([None] * (len(step["commands"]) - start))
            break
        ran, err = board.run(programs.bash, stdin = _script([c["text"] for c in step["commands"][start:end]], values))
        if err != None and err["code"] != "board::plugin::program_timeout":
            result["verdict"] = "blocked"
            result["reason"] = err["message"]
            return result
        if err == None and (MARK + "ready\n") not in ran["stdout"]:
            said = [l for l in ran["stderr"].split("\n") if l.strip()]
            result["verdict"] = "blocked"
            result["reason"] = "the step's shell stopped before its first command (exit %s): %s" % (ran["exit"], said[-1] if said else "it wrote nothing to stderr")
            return result
        if err != None:
            result["checks"].append({"line": "the step's commands finish: " + err["message"], "ok": False})
        framed = _framed(ran["stdout"] if ran != None else "")
        ms = framed.get(0, {}).get("ms")
        result["ms"] = ms if start == 0 or result["ms"] == None else result["ms"] + (ms or 0)
        result.setdefault("commands", [])
        for i, command in enumerate(step["commands"][start:end]):
            got = framed.get(i + 1, {"status": None, "stdout": "", "stderr": "", "truncated": False, "ms": None})
            status = got["status"]
            outs.append(got["stdout"])
            result["commands"].append({"command": filled[i], "status": status, "stdout": got["stdout"], "stderr": got["stderr"], "truncated": got["truncated"], "ms": got["ms"]})
            want = command["status"]
            ok = status != None and (status != 0 if want == "failed" else str(status) == want)
            result["checks"].append({"line": "%d: ? %s" % (start + i + 1, want), "ok": ok, "got": status})
            if command["output"]:
                expected = [fill(line, values)[0] for line in command["output"]]
                lines = _lines(got["stdout"]) + _lines(got["stderr"])
                result["checks"].append({"line": "%d: output" % (start + i + 1), "ok": output_matches(expected, lines)})
        for n, line in enumerate(step["lines"]):
            if line["kind"] in ("json", "keep") and start < line["after"] and line["after"] <= end:
                checks[n] = _check(line, step, folder, values, outs)
    for n, line in enumerate(step["lines"]):
        result["checks"].append(checks[n] if n in checks else _check(line, step, folder, values, outs))
    if pinned != None:
        pin_checks(result, pinned, folder)
        result["looks"] = looks(result["checks"])
    result["verdict"] = step_verdict(result)
    if result["verdict"] == "blocked":
        result["reason"] = "missing " + ", ".join([c["missing"] for c in result["checks"] if c.get("missing")])
    return result

def _check(line, step, folder, values, outs):
    """The check of one of the step's lines. A `json:` or `keep:` line reads
    the stdout of the command it follows, or of the last one when it follows
    none."""
    text = fill(line["text"], values)[0]
    check = {"line": "%s: %s" % (line["kind"], text)}
    if line["kind"] in ("json", "keep"):
        stdout = outs[(line["after"] or len(outs)) - 1] if outs else ""
        if stdout == None:
            check["ok"] = False
            check["got"] = "the command did not run"
            return check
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
        snapshot = read_file("%s/%s.yml" % (folder, step["id"]))
        if snapshot == None:
            check["ok"] = None
            check["missing"] = "%s/%s.yml" % (folder, step["id"])
        else:
            check["ok"] = check_see(text, snapshot)
    elif line["kind"] == "shot":
        shot = "%s/%s.png" % (folder, text)
        if not plain_word(text):
            check["ok"] = False
        elif file_exists(shot):
            check["ok"] = True
            check["file"] = text + ".png"
        else:
            check["ok"] = None
            check["missing"] = shot
    else:
        check["ok"] = None
        check["judge"] = True
    return check
