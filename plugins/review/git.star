# The git commands of the review plugin. Every one is a program plugin.json
# declares, run in the caller's --checkout.

load("records.star", "is_range", "tail")

def _git_failed(command, checkout, why, stderr = None):
    fields = {"checkout": checkout}
    if stderr != None:
        fields["stderr"] = stderr
    refuse(
        "review::git::failed",
        "`git %s` failed in %s: %s; check that --checkout is a git repository that holds the commits, and fetch them if it does not" % (command, checkout, why),
        fields = fields,
    )

def _git(command, program, checkout, stdin = None, **placeholders):
    """What git printed, or `review::git::failed`."""
    out, err = board.run(program, stdin = stdin, checkout = checkout, **placeholders)
    if err != None:
        _git_failed(command, checkout, err["message"])
    if out["exit"] != 0:
        stderr = tail(out["stderr"].strip())
        _git_failed(command, checkout, stderr, stderr)
    return out["stdout"]

def full_commit(checkout, revision):
    """The full id of the commit `revision` names, `review::git::failed` when
    git cannot run in `checkout` or finds no repository there, else
    `review::range::unknown`."""
    out, err = board.run(programs.git_commit, checkout = checkout, revision = revision + "^{commit}")
    if err != None:
        _git_failed("rev-parse", checkout, err["message"])

    # A git that prints its messages in another language words this
    # otherwise, and such a checkout gets `review::range::unknown`.
    if out["exit"] != 0 and "not a git repository" in out["stderr"]:
        stderr = tail(out["stderr"].strip())
        _git_failed("rev-parse", checkout, stderr, stderr)
    if out["exit"] != 0:
        refuse(
            "review::range::unknown",
            "'%s' names no commit in %s; fetch it, or name a commit `git log` shows" % (revision, checkout),
            fields = {"revision": revision},
        )
    return out["stdout"].strip()

def merge_base_of(checkout, base, head):
    """The best common ancestor of `base` and `head`, or `review::range::unrelated`."""
    out, err = board.run(programs.git_merge_base, checkout = checkout, base = base, head = head)
    if err != None or out["exit"] != 0:
        refuse(
            "review::range::unrelated",
            "%s and %s share no commit; name the pull request's base commit as --base, and in a shallow clone fetch the full history first, as with `git fetch --unshallow` or `fetch-depth: 0`" % (base, head),
            fields = {"base": base, "head": head},
        )
    return out["stdout"].strip()

def range_commits(checkout, base, head):
    """Every commit from `base` to `head`, merges among them, oldest first."""
    return _git("rev-list", programs.git_rev_list, checkout, range = "%s..%s" % (base, head)).split()

def within(checkout, commits):
    """Every commit in the range `commits`, or none when git cannot list it,
    as for a commit not fetched."""
    if not is_range(commits):
        return {}
    out, err = board.run(programs.git_rev_list, checkout = checkout, range = commits)
    if err != None or out["exit"] != 0:
        return {}
    return {commit: True for commit in out["stdout"].split()}

def patch_ids(checkout, commits):
    """The patch id of each of `commits` that has one, by commit: `git
    diff-tree -p --full-index <commit> | git patch-id --verbatim`. A merge
    or an empty commit has none. The declared script pipes git to patch-id,
    so a patch larger than Board keeps of a program's output still has an
    id; it exits 2 when diff-tree failed and 3 when patch-id did."""
    if not commits:
        return {}
    out, err = board.run(programs.git_patch_ids, checkout = checkout, stdin = "\n".join(commits) + "\n")
    if err != None:
        _git_failed("diff-tree | git patch-id", checkout, err["message"])
    if out["exit"] != 0:
        command = {2: "diff-tree", 3: "patch-id"}.get(out["exit"], "diff-tree | git patch-id")
        stderr = tail(out["stderr"].strip())
        _git_failed(command, checkout, stderr, stderr)
    ids = {}
    for line in out["stdout"].splitlines():
        parts = line.split(" ")
        if len(parts) == 2:
            ids[parts[1].strip()] = parts[0]
    return ids

def diff(checkout, base, head):
    """The diff from `base` to `head`, or `review::range::too_large` when git
    printed more than Board keeps of a program's output."""
    out, err = board.run(programs.git_diff, checkout = checkout, base = base, head = head)

    # Board gives every program that did not finish one code, and says in
    # its message that the program wrote too much; a code of its own for
    # that would replace this test of the text.
    if err != None and "wrote more than" in err["message"]:
        refuse(
            "review::range::too_large",
            "the diff of %s..%s is larger than Board keeps of a program's output; narrow the brief's range and review it in parts" % (base, head),
            fields = {"range": "%s..%s" % (base, head)},
        )
    if err != None:
        _git_failed("diff", checkout, err["message"])
    if out["exit"] != 0:
        stderr = tail(out["stderr"].strip())
        _git_failed("diff", checkout, stderr, stderr)
    return out["stdout"]
