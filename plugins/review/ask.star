# The prompt the review plugin gives a clean-context agent, the call to
# that agent, and the reading of its answer.

load("records.star", "tail")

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

def prompt_for(path, brief, earlier, what, shown, body):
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

def ask_agent(prompt):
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
                tail(stdout.strip(), 200),
                tail(out["stderr"].strip(), 200),
            ),
            fields = {"exit": exit, "stdout": tail(stdout), "stderr": tail(out["stderr"])},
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

def answered(answer):
    """The verdict and findings the answer ends with, as the report's schema
    needs them, and the ids it closes, or `review::agent::bad_output`."""
    found = _last_object(answer)
    checked = _checked(found) if found != None else None
    if checked == None:
        refuse(
            "review::agent::bad_output",
            "the agent's answer does not end with a JSON object holding a verdict of approve, changes or comment and findings each with a severity of high, medium or low and a text; change the agent's command or prompt",
            fields = {"stdout": tail(answer)},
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
