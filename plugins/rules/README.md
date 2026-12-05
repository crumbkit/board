# rules

A plugin built into Board for requirements on a board's files. Each requirement is a
`rules/rule/v2` record stored in the board, so it is versioned with the
files it governs. `rules/rule/v2` is `rules/rule/v1` with the tree,
exists and contains checkers, a pattern checker's `except`, a budget's
`lines` unit and its `per` of `directory`; Board reads both, and a rule
that needs none of these may stay v1, which a Board older than v2 also reads. `rules.evaluate` applies a rule's checker to given text,
such as a pull request body, instead of files.

## The rule record

```json
{
  "$type": "rules/rule/v2",
  "requirement": "Keep the agent context under 1000 words.",
  "summary": "Keep the agent context under 1000 words.",
  "purpose": "Every agent loads it, so every word costs every session.",
  "applies_to": ["/AGENTS.md", "/CLAUDE.md"],
  "paths": ["docs/*.md"],
  "checker": {"check": "budget", "unit": "words", "max": 1000},
  "kind": "standing",
  "show": "failing",
  "sources": ["/rules/sources/context-cost"]
}
```

- `requirement` and `purpose` are required.
- `summary` is optional: the requirement in one line of at most 25 words,
  separated by single spaces. A change's brief shows it in place of the
  requirement. Without it, `for-paths` gives the requirement's first
  sentence, cut to 25 words.
- `applies_to` holds references to entries. Board checks them, so renaming or
  deleting a referenced file makes the rule `board::ref::dangling` in
  `board check`. When Board cannot read a referenced file through a mount,
  because the mounted repository or its pinned commit cannot be read, the
  rule is `board::ref::unreadable` instead. Board does not know whether the
  file exists, so the rule is still owed and must not be deleted; run the
  check again, and repair the mount with `board mount update` if it still
  fails.
- `paths` holds SQLite `GLOB` patterns, matched against each entry's path
  from the board's root, such as `docs/*.md`. In a `GLOB` pattern `*` also
  matches `/`. Patterns reach files in mounted boards, by their path through
  the mount: `*.md` covers a mount's Markdown files, and `docs/*.md` does not
  reach a board mounted at `vendor/lib`. Both capabilities match a file by
  the one display path Board's index gives it: through the shortest mount
  when a commit is mounted more than once, whichever path `for-path` was
  asked. A file with a malformed path has no such name. In the
  board's own tree it is matched by its path, so `check` under `/` lists it
  as unreadable; in a mounted board it matches nothing, and
  that board's own `board check` reports it.
- `checker` is optional. Without it, the rule is a written requirement,
  and `check` reports it as described. A checker's `check` names its kind,
  which decides its other fields. There are eight kinds of checker:
  - A budget, `check` `budget`, limits the `unit` of the files the rule
    applies to: `words` (separated by any whitespace), `bytes` or, in
    `rules/rule/v2` only, `lines` (each newline, and one more for text
    after the last), at most `max`. Its optional `per` says how: `total`,
    the default, limits the sum over every file, `file` limits each file
    on its own, such as
    `{"check": "budget", "unit": "words", "max": 500, "per": "file"}` on
    `changes/*/plan.md`, and `directory`, in v2 only, limits each
    directory that holds a file the rule reaches, counting the files
    directly inside it, such as
    `{"check": "budget", "unit": "words", "max": 5500, "per": "directory"}`
    on `docs/*.md`.
  - A pattern, such as
    `{"check": "pattern", "file": "/private/names.txt", "quote": "match-only"}`,
    names a file of regular expressions, one per line, that text must not match. The
    expressions use the syntax of Rust's `regex` crate, in which `^` and `$`
    match at each line. That syntax has no look-around and no
    back-references, so a line such as `(?=acme)` or `(a)\1` is invalid.
    Blank lines are skipped, and a match of no characters, such as `\b`
    finds, is never a finding. With `quote` `match-only`, a finding quotes
    what matched and never the expression, so the file can stay private;
    with `pattern`, it names the expression too. In `rules/rule/v2` its
    optional `except` lists GLOB patterns, from the board's root like
    `paths`, for files the pattern does not apply to, such as
    `"except": ["crates/board-tree/*"]` for the one crate allowed to read
    git objects. `for-path` still lists the rule for those files.
  - A judged checker, such as `{"check": "judged", "rubric": "/rubrics/plain.md"}`,
    names a rubric that a clean-context model reads text against.
  - A version checker, such as
    `{"check": "version", "at_least": "1.99.1", "capture": "channel = \"([0-9.]+)\""}`, says
    that every version the first group of `capture` finds is at least
    `at_least`. `capture` uses the same regular expressions, with `^` and
    `$` matching at each line. Versions compare number by number, over only
    the numbers the found version names, so a pin of `26` passes
    `26.13.0` and `24.16.0` does not. A capture that is not numbers
    separated by dots, such as `stable`, is skipped. The checker holds the
    version as data: raise `at_least` when a newer release ships.
  - A zero checker, such as
    `{"check": "zero", "suite": "/suites/old-path-users", "measures": ["remaining", "unknown"], "within_days": 2}`,
    says that each of 1 to 8 named run-level `measures` is the number 0 in
    the latest full run of a clean revision of `suite`, as `runs.latest`
    gives it. `suite` is a logical path, not a reference, so a suite that
    is gone fails this rule alone. `within_days`, 1 to 365, is optional;
    with it, a run older than that many days fails. Set it on any rule
    that gates a deletion, so a check that stopped running fails the rule.
    A board whose stored schema predates this kind refuses a zero rule at
    `put` with `board::put::invalid`; `board plugin enable rules` writes
    the new schema.
  - A tree checker, `rules/rule/v2` only, such as
    `{"check": "tree", "unit": "words", "levels": [400, 800, 1600, 3200], "exclude": ["docs/decisions/*"], "links": true}`,
    holds each Markdown file the rule reaches, `.md` in any case, to the
    budget of its level in its repository's docs tree. Any other file it reaches, such as an image
    or an SVG, is no doc: it is not measured or listed as unreached, though
    a link may lead to it. A file's repository is the deepest mount it
    lies beneath, or the board's own tree. From the repository's root,
    DOCS.md is level 1, docs/<a>.md level 2, docs/<a>/<b>.md level 3, and
    so on: a file's level is its number of path segments. A folder's
    README.md counts at the folder's level, so docs/<a>/README.md is level
    2. `levels` gives 1 to 8 budgets, the first for level 1, counted in
    `unit`, `words` or `bytes`; a doc deeper than `levels` lists is too
    deep. `exclude` lists GLOB patterns, from the repository's root, whose
    files are left out of the tree. With `links` true, the rule also lists
    each doc that no chain of relative Markdown links from the
    repository's DOCS.md reaches, and each relative link whose target is
    missing. pulldown-cmark reads the links, so a link inside a fenced
    code block is never followed. A link is relative when it names no
    scheme and starts with neither `/` nor `#`; its `#anchor` or `?query`
    is dropped and only `%20` is decoded. A link to a folder reaches the
    folder's README.md, and one that climbs above the repository's root is
    broken. A doc Board marks degraded only for a reference, such as a
    link that reaches nothing, is still read, since its own row reports
    the link. A doc that is not UTF-8 is counted and its links are not
    read.
  - An exists checker, `rules/rule/v2` only, `{"check": "exists"}`, says
    that for each repository the rule's `paths` name, at least one of them
    matches a file there. A pattern names the deepest mount its literal
    prefix lies beneath, or the board's own tree.
  - A contains checker, `rules/rule/v2` only, such as
    `{"check": "contains", "file": "/patterns/gates.txt", "each": true}`,
    names a file of regular expressions, one per line, in the pattern
    checker's syntax, that the files the rule reaches must match. Each
    repository is judged on its own, as an exists rule judges it. With
    `each` true, every file must match every expression; with `each`
    false, the default, some file in each repository must match each one.
    A rule is missing in each repository it names where its `paths` reach
    no file, as an exists rule is, and applies under any path that holds
    a repository it names. A binary file, one with a NUL byte in its first
    8 KB, is left out and counted. A finding names the expression by its
    line in the file and never quotes it or the files' text.

  A checker holds `check` and the fields of its kind alone, and is never null.
  A pattern or contains checker's `file` and a judged checker's `rubric` are references, so
  `board check` marks the rule
  `board::ref::dangling` when one is missing, and `rules.check` then
  fails with `rules::rule::degraded`. `check` measures budgets over
  files, version rules over the versions files pin, pattern rules with
  `paths` over their files, tree rules over the docs they reach, exists
  rules over the repositories they name, contains rules with `paths` over
  their files, and zero rules against their suite's latest run; it lists
  a judged rule as stated, and only `evaluate` applies it. `evaluate`
  states a tree or exists rule, which reads files and never a part. It
  reads each part as one file for a contains rule, whatever its `each`,
  and fails the part with a finding for each expression it lacks; a
  pattern rule's `except` names files, so `evaluate` applies the pattern
  to every part.
  It also lists as stated, unmeasured, a rule whose `check`, budget
  `unit`, `per` or pattern `quote` holds a value this Board does not know,
  such as one an edited copy of the schema admits, and `evaluate` gives
  such a rule the verdict `stated`.
- `kind` is `standing`, the default, for a rule that stays until it is
  changed, or `obligation` for work a landed change left owed. Once the work
  that discharges an obligation is committed, `board rm <path> -m
  '<message naming the work>'` deletes the obligation in a commit whose
  message names the work; merging the work does not clear it.
- `owed_by`, for an obligation, references what owes the work: a
  `github/pull/v2`, a `review/report/v1` or a `plans/decision/v1`. A
  `github/pull/v1`, which a rule written before `board github migrate
  --apply` names, is still valid, but the report does not read it. The
  record's other text may still say so in words. `check`, `for-path` and
  `for-paths` return it. On a standing rule, `check` warns
  `rules::rule::owed_by_standing` in its `warnings`.
- `judged_by` references the `runs/suite/v1` whose audit judges the rule,
  such as `/suites/review`, for a rule a reader judges. `report` gives it in
  the rule's row.
- `show` says when to show the rule: `start` at session start, `edit`
  before the first edit of a file it covers, or `failing` only when `check`
  reports it failing. Left out, an obligation shows at `start`, a rule
  with a budget, version or zero checker when `failing`, and any other rule at
  `edit`. `check` reports failing only a rule with a budget, version or zero checker, so a rule without one that says
  `failing` is never shown. An object `{"stage": ..., "agent": ...}`
  registers the rule against a workflow stage instead, as the next section
  says.
- `provides`, which a rule registered against a stage must set, says what
  it gives the agent: `{"provide": "skill", "file": "/skills/<name>/SKILL.md"}`,
  a skill named by the directory that holds its `SKILL.md`, or
  `{"provide": "context", "file": "/<file>.md"}`, a file whose text the
  agent receives. Keep a context file under 120 words, or it may not fit
  in the 150 words `for-stage` gives a stage; nothing refuses a longer one,
  and a budget rule with `per: file` can hold such files to a limit.
- `sources` holds references to what justifies the rule, such as a
  source note or an eval. Board checks them as it checks `applies_to`, so a
  dangling source makes `check` fail with `rules::rule::degraded`.

A source note, `rules/source/v1`, records an outside source that rules
cite, so one note serves every rule that cites it:

```json
{
  "$type": "rules/source/v1",
  "url": "https://example.com/context-cost",
  "title": "What each word of agent context costs",
  "read_on": "2026-11-01",
  "why": "It measures the cost per session of each word every agent loads."
}
```

Every field is required. `url` is an absolute `http` or `https` URL with a
host, and `read_on` is a date.

The plugin ships both schemas. `board plugin enable rules` writes them to
`.board/types/rules/rule/v1.schema.json` and
`.board/types/rules/source/v1.schema.json`. It also writes the former
`controls/control` and `controls/source` schemas under
`.board/types/controls/`, which Board still reads until a later pull request
of the rename deletes them.

## Owed markers

An obligation records work a landed change left owed. The code it is owed
in carries a marker on or above the shortcut: a comment that holds
`owed`, a colon, the rule's path, ` - ` and the next step, written in
docs as `owed: <rule path> - <next step>`. A marker counts after a comment
opener (`//`, `#`, `/*`, `*`, `--` or `;`). In Markdown and HTML it counts
only inside `<!-- -->`, and never inside inline code or a fenced code
block, so prose that quotes a marker does not count. A file with no
comment syntax, such as `.json` or `.lock`, is never scanned and never
needs a marker.

A marker names a rule by its path in the board that holds it. `check`
reads the path from the root of each mount that holds the file, the
deepest first, then from the checking board's root, and the marker belongs
to the first obligation there that lists the file. So a marker in a
repository mounted inside a mounted board can name that board's rule.

`check` scans the files of each mounted repository that holds the path or
lies under it, and gives an `owed` section, left out when the path holds
no obligation and no marker. Only files under the path give findings, and
`passed` is false on any of these:

- `rules::owed::orphan`: a marker names a path that holds no rule, a
  standing rule, or an obligation that does not list the marker's file
  in `applies_to` or `paths`, or it gives no next step.
- `rules::owed::unmarked`: a file an obligation's `applies_to` references,
  or a glob-free `paths` entry names, holds no marker naming the
  obligation; or a `paths` glob matches files and none of them holds one.
- `rules::owed::deleted`: every file the obligation lists under the path
  is deleted, and no glob it lists matches a file, while the obligation
  remains; or the files it lists that are left have no comment syntax,
  such as JSON, and a glob-free entry it lists with comment syntax is
  deleted. Run its close line once the work is committed.
- `rules::owed::undeclared`: a repository holds a marker that answers an
  obligation, but none of its files holds the adoption line, a comment
  `owed: adopted` written like a marker. It is reported at the first such
  marker. Add the line once, in any file with comment syntax, such as a
  config file.

Several boards can mount one repository, and its markers name the rules
of the board it belongs to. Two boards judge whether a marker that no
obligation answers is an orphan: the repository itself, and the board that
mounts it, which is the nearest mount above the repository or else the
checking board. Either judges it when it holds the marker's rule path or
another rule in the same folder, such as `/rules/app/` for
`/rules/app/gap`. Otherwise the marker is no orphan for this check, so
another board that mounts the repository without holding its rules does
not fail. A rule deleted while its folder holds no other rule therefore
leaves its markers unreported. Likewise a marker in a repository mounted
inside a mounted board that resolves to an obligation of the checking
board's own: the nearer board judges it, so when that obligation is
deleted or stops listing the file, the marker is not reported.

A repository has adopted markers when any of its files holds a marker or
the adoption line. A repository that has never adopted them, holding
neither, reports each unmarked or deleted entry as
`rules::owed::not_adopted` instead, with a `why` saying it only warns, and
passes. It is not added to `warnings`, so the session-start mod does not
print it. Once the repository holds either, each such entry there fails.
Since `undeclared` makes every repository with markers carry the
adoption line, and a discharge leaves the line, a repository that has
adopted markers stays adopted after its last marker goes. A file Board cannot read is listed in the row's `unreadable`,
and `passed` is false. An obligation whose listed files under the path all
lack comment syntax gets a row with a `note` saying so.

The markers of each blob are cached by blob id in Board's cache directory,
so a later check reads only the files that changed, and the markers of
each mounted commit are cached in one entry, so a warm check reads one
cache file per mount. A commit with a file Board could not read gets no
entry, so the next check reads that file again. `board rules owed --path
<path>` lists the same section and exits 0 whatever it finds: each
obligation with its summary, `owed_by`, close line, the file, line and next
step of each marker, and each unmarked file, those with an unmarked file
first, then each orphan marker.

When the work lands, one commit removes the shortcut and its markers, and
the close line deletes the rule. Until both are done, `check` fails as
unmarked, deleted or orphaned.

## Rules registered against a stage

A rule whose `show` is `{"stage": ..., "agent": ...}` gives what it
`provides` to one kind of agent at one workflow stage. The stages are
`orient`, `plan`, `mockup`, `build`, `review`, `land` and `handoff`, and the
kinds of agent are `lead`, `ux`, `builder` and `reviewer`. Both lists are
fixed in Board.

```json
{
  "$type": "rules/rule/v1",
  "requirement": "A reviewer follows the review skill.",
  "purpose": "Every review checks the same things.",
  "summary": "Follow the review skill.",
  "show": {"stage": "review", "agent": "reviewer"},
  "provides": {"provide": "skill", "file": "/skills/review/SKILL.md"}
}
```

Write each registration under `/rules/imposed/` in the board, because
`for-stage` reads only that directory. A registration anywhere else reaches
no agent, and nothing yet says so. `check`, `for-path`, `for-paths`,
`evaluate`, `report` and the mod never list a registration, so no agent is
told it twice. A Board released before `for-stage` refuses a rule that uses either
field.

## Capabilities

- `board rules for-path --path /AGENTS.md` returns
  each rule that applies to that path, by reference or by pattern, with
  its requirement, purpose and checker as the record holds it, `check`
  included, which is null when it has none, its
  `kind`, and its effective `show`, with the default applied. An
  obligation also carries `close`, which says how to close it: "Once the
  work this obligation names is committed, delete it with `board rm
  <path> -m '<message naming the work>'`; merging the work does not clear
  it.", with the rule's path in place of `<path>`. A standing
  rule has no `close`. A
  rule with a dangling reference still applies to the paths it does
  reach; an invalid rule applies to nothing. An agent can ask before it edits a file. Patterns match the file
  the path resolves to, through any link or mount. A path with nothing there
  yet is matched where a file there would be, as
  `board refs --missing` reports it, so a rule on a link's target applies
  to a new file under the link. Ask about a new record by its file name, such
  as `/tasks/new.json`. A path beneath a file, where nothing can be, matches
  no pattern.
- `for-path`, `for-paths` and `check` also read the rules a mounted
  repository holds itself, as `report` reads them. Such a rule belongs to
  the deepest mount that holds it, its `rule` is its path through the
  mount, such as `/repos/board/rules/one-resolver`, and its `paths` and
  `applies_to` run from the mount's root. They are read at the commit the
  mount reads, which is the checkout's HEAD under `board --checkout`.
  `for-path` reads the mounts that hold the asked path; `for-paths` reads
  the mounts that hold each file, and for a pattern each mount that holds
  its literal prefix or lies beneath it; `check --path P` reads the mounts
  that hold P and those nested beneath P, and none when no mount holds P,
  so `check --path /` reads none. Both the board's and the repository's
  rules apply. When the board holds `/rules/<mount name>/<rest>` and the
  mount holds `<mount>/rules/<rest>`, only the board's copy is listed, with
  `shadows` naming the repository's copy, because the board is where the
  owner imposes a rule on a repository; `report` lists the difference as
  drift. The board's copy hides the repository's by name alone, so when its
  `paths` do not reach the asked file, neither rule and no `shadows` row is
  listed for that file: the owner's copy says where the rule applies, and
  listing a rule that does not apply would tell an agent to follow it
  there. `report` still names the repository's copy. When Board cannot
  read a mount it would read, `for-path`, `for-paths` and `check` list the
  board's rules and add a warning coded as Board codes the mount, such as
  `board::mount::commit_missing`, and `check` does not pass; a path through
  that mount is refused, as Board refuses it. A repository's rule Board marks degraded, such as one in a
  repository with no `.board/types`, fails `check` at its mount with
  `rules::rule::degraded`, and `for-path` and `for-paths` leave it out.
- `rules.for-paths` reads `{"paths": [...]}` on stdin: files and SQLite
  `GLOB` patterns by logical path, such as
  `/repos/inbox/crates/inbox-store/**`. It returns each rule that applies
  to any of them once, by the rule's path, with its `summary`, or else
  the requirement's first sentence cut to 25 words, `matched`, the paths
  that reached it in the order asked, and, for an obligation, `close`, as
  `for-path` gives it. A version rule also carries `versions_found`, the
  number of versions its capture finds, older or not, in the files that
  both an asked path and the rule reach, read as `check` reads them at
  the commit each mount pins. A file path counts the file there, and a
  pattern counts each file it matches that the rule's `paths` match or
  its `applies_to` names. The count is unknown and `versions_found` is left
  out when one of those files cannot be read, such as a file not written
  yet or a directory, or when a pattern matches no file yet, because a file
  written there could pin a version. A path with no `*`, `?` or `[` is
  matched as `for-path` matches it. A pattern reaches a
  rule whose `applies_to` names a path it matches, and a rule one of
  whose `paths` matches a file it matches, by the file's display path. It
  also reaches a rule one of whose `paths` could match some path the
  pattern matches, whether a file is there yet or not, so `/crates/new/**`
  reaches a rule on `crates/*.rs`, and `/crates/store/**` reaches one on
  `*/Dockerfile*` before the first Dockerfile exists. A set such as `[ab]`
  counts as any one character there, so a pattern can reach a rule that
  no path would put in both, never miss one that a path would.
  `changes.brief` calls it with a plan's paths.
- `board rules check --path /repos/crumbkit` checks the rules
  under that path, following any link or mount on the way. Without `--path`
  it checks `/`. A path with nothing there fails with
  `rules::board::refused`. Under `/` it lists every rule, so one whose
  pattern matches nothing shows with `files: []` if measured and `files: 0` if
  stated; under another path, only those reaching a file there. `measured`
  holds the budget rules, with `used`, `max` and `files`: every file the
  budget counts under the path. A rule reaching files under the path
  runs on those files alone, so a breach in another repository never
  decides this one's check; under `/` it runs on all of them. A `total`
  rule's `used` is the sum over its files. A `file` rule also carries `per: "file"`,
  `largest`, the file with the most usage (`null` when it has no files),
  `used`, that file's usage, and `over`, each file over `max` with its
  usage. A `directory` rule carries the same fields with `per:
  "directory"`, a directory's display path in `largest` and in each
  `over` entry's `file`, and what the files directly inside it use. `versions` holds the
  version rules, with `at_least`, `files`, and `behind`: each `file`,
  `line` and version `found` that is older than `at_least`. Each measured
  and version rule carries `unreadable`: each `file` it reaches that is
  not a readable file, such as a directory, a degraded file or a blob a
  partial clone lacks, with Board's `code`; it counts nothing toward
  `used`. `zeros` holds the zero rules, with `suite`, the `run` read and
  its `age_s` (both `null` without one), each of `measures` as `name`
  and `value` (`null` when the run lacks it), and `state`: `zero`,
  `not_zero`, `no_run`, `stale`, `missing_measure` (absent or not a
  number) or `unreadable`, which carries the refused call's `code`, such
  as `runs::suite::not_found` or the code for a board without the runs
  plugin, or `rules::zero::run_unreadable` when the suite holds a run
  `runs.latest` could not read, which may be newer than the run it gives.
  Each zero rule calls `runs.latest` once. `patterns` holds each pattern
  rule that names `paths`, with `files`, the number of its files under the
  path that were read, `findings`, the first 20 matches in file and then
  line order, each with its `file`, `line` and the `text` that matched,
  and `omitted`, the number of matches left out past those 20, `null` when
  none is. A finding names the expression as `pattern` only when the
  rule's `quote` is `pattern`. A file with a NUL byte in its first 8 KB
  counts as read and is not matched. In a file whose name ends in `.md`,
  the lines inside a fenced code block, from a line of three or more
  backticks or tildes to the line that closes it, are skipped, and the
  lines after keep their numbers; a fence left open runs to the end of
  the file. `rules evaluate` reads every line of a part, fences included.
  A pattern rule without `paths` is stated. `trees` holds each tree rule
  and each exists rule that names `paths`, with `check`, `tree` or
  `exists`, `files`, the docs counted or the files found, `repositories`,
  how many repositories they lie in or the rule names, and its findings:
  `missing`, each repository under the path, by display path, where an
  exists rule found no file; `over_level`, each doc over its level's
  budget with its `file`, `level`, `used` and `max`; `too_deep`, each doc
  deeper than `levels` with its `file` and `level`; `broken_links`, each
  relative link whose target is missing with its `file`, `line` and
  `target` as written; and `unreached`, each doc no chain of links from
  DOCS.md reaches. A row lists at most 20 findings, in that order, and
  `omitted` counts the rest of each list, `null` when none is left out.
  `unreached` is listed only for a repository whose root lies under the
  path checked. An exists rule applies under any path that holds a
  repository it names, so its row is present even when no file matches.
  `contains` holds each contains rule that names `paths`, with `each`,
  `files`, the number of its text files that were read, `binary`, the
  number left out because a NUL byte lies in their first 8 KB, `missing`,
  each repository under the path that the rule names and reaches no file
  in, and `lacking`, each expression the files lack, at most 20 with
  `omitted` counting the rest: its `line` in the pattern file and, for an
  `each` rule, the first 20 `files` that lack it, or otherwise the first
  20 `repositories` in which no file matches it, with `omitted` counting
  the rest. A check of a path inside a repository, below its root, judges
  a contains rule that reaches a file there by every file the rule
  reaches in that repository, so a matching file in another folder of
  the repository counts.
  `stated` holds the rest,
  with their `paths` patterns and `files`, the number of their files under
  the path, so the output stays short; `board get <rule>` shows its
  `applies_to`, `paths` and `sources`. Every item carries `kind` and the
  effective `show`, and every obligation, in `measured`, `versions`,
  `zeros`, `patterns`, `trees`, `contains` or `stated`, carries `close`, as `for-path`
  gives it. `passed` is false when a budget is over its max, a pin is
  behind, a pattern matches a file, a tree or exists rule finds anything, a
  contains rule lacks an expression or is missing, a file is unreadable or
  a zero rule's `state` is not `zero`.
  These are answers, so the call still exits 0, and a reader sees the
  whole report. It fails with
  `rules::capture::invalid` when a version checker's `capture` does not
  compile or has no group, with `rules::checker::unreadable` when a
  pattern or contains rule's file cannot be read, with `rules::pattern::invalid` when
  a line of it is not a valid expression, as `evaluate` gives them, and with
  `rules::rule::degraded` when Board marks any rule degraded, under
  any path. A rule degraded only by `board::ref::unreadable` is the
  exception: it is checked as a live rule, `warnings` names it under any
  path with code `board::ref::unreadable` and each reference it could not
  read, and `passed` is false. Each error names
  every rule it applies to. A file counts once, however many references,
  patterns, links or mounts reach it, and a link's own file counts nothing.
  The call reads each file once, and resolves every rule's `applies_to`
  in one pass.
  `read` lists each source the measured and stated files came from:
  `{"mount": "/", "commit": null}` for the board's own tree, and each mount
  by its display path with the commit read. A mount is read at its pin. On
  a branch, commit and run `board --checkout rules check --path .`
  from the checkout, and the mount is read at the checkout's HEAD.
  `checkout` appears when Board ran from a checkout of a mount without
  `--checkout`, the check read that mount or the path lies under it, and
  the checkout's HEAD is not the commit read or a tracked file there differs
  from HEAD. It holds the mount, the commit `read`, the checkout's `head`,
  the command in `run` that measures the checkout's HEAD, and a `note`
  that says so in prose. `uncommitted` is true when HEAD is the commit read
  and a tracked file differs from it; when HEAD differs, the working tree
  is not scanned and `uncommitted` is left out. The entry changes neither
  `passed` nor the exit status. Uncommitted edits are read by no check, so
  commit them before the run.

- `rules.evaluate` checks named parts of text, such as a pull request's
  title and body, against the checkers of rules. It reads its input on stdin:

  ```sh
  echo '{"rules": ["/rules/short-title"], "parts": {"pr.title": "..."}}' \
    | board rules evaluate
  ```

  `rules` lists the rules by their paths in the board's own tree, and
  `parts` maps each part's name to its text. Every rule applies to every
  part, and a rule named twice is checked once. The output is `passed`,
  false when any result failed, and `results`, one per rule and part,
  ordered by rule as given and then by part name. Each result holds
  `rule`, `part`, `checker` (the checker's `check`: `budget`, `pattern`,
  `judged`, `version` or `zero`, or null),
  `status` and `findings`:
  - `status` is `passed` or `failed`; `stated` for a rule without a checker,
    a zero checker, which reads runs and not text, or one whose `check`, budget `unit`, `per` or pattern `quote` holds a value
    this Board does not know;
    `skipped` for a judged checker when the part failed a budget or pattern
    checker. Budget and pattern checkers always run first, whatever the order of
    `rules`.
  - A finding holds `text`, the words at fault, `line`, `pattern` and
    `rewrite`. A pattern finding quotes the match and gives its line, and
    names the expression in `pattern` only with `quote` `pattern`. A judged
    finding gives `rewrite`, the model's instruction for fixing the
    sentence, and its line when the model named one. A failed budget has one
    finding with a null `line`. Every key is present, and null means none.
  - A result holds `used` and `max`, which are null except in a budget
    result. A result shows at most 20 findings and counts the rest in
    `omitted`, which is null when none is left out.

  A failed part is an answer, so the call still exits 0. It fails with
  `rules::rule::not_found` when a named rule is not a valid
  rule in the board's own tree, `rules::checker::unreadable` when a
  pattern file or rubric cannot be read, and `rules::pattern::invalid`
  when a line of a pattern file is not a valid expression. That error names
  the line by its number. With `quote` `match-only` it adds only the column
  of a syntax error, because the parser's own message can quote part of the
  expression; with `pattern` it quotes the line and the parser's message.
  The call reads every pattern file and rubric once, and compiles each
  pattern file once per rule.

  A judged checker starts the agent `BOARD_RULES_AGENT` names, a JSON array
  of strings, as `review.run` starts `BOARD_REVIEW_AGENT` (the review
  plugin's README explains the variable and how to run the agent without
  tools). The agent runs in a new empty directory, leads its own process
  group, and gets the rubric and the part's numbered lines on stdin. Its
  answer, or the `result` of `claude -p --output-format json`'s envelope,
  must end with a JSON object holding `findings`; otherwise the call fails
  with `rules::agent::bad_output`. The part's text is untrusted, and a
  verdict is no stronger than the agent's resistance to instructions in it.
  The variable is read only when a judged checker has a part to read, so free
  checkers need no agent; without it the call fails with
  `rules::agent::not_set`, and with a malformed one
  `rules::agent::invalid`. An agent that cannot start, exits non-zero or
  runs out of time fails the call with `rules::agent::not_started`,
  `failed` or `timeout`; the refusal names only the program, never its
  arguments. Put a credential in the variables the capability's `env`
  declares, never in the argv.

  When the argv names the model with `--model` and a full model id, each
  verdict is kept in `$XDG_CACHE_HOME/board-rules/judged/` (else
  `~/.cache/board-rules/judged/`), in a file named by the SHA-256 of the
  whole prompt, which holds the rubric and the text, and the argv. A retry
  then judges only text that changed. Pin the model like this:

  ```sh
  export BOARD_RULES_AGENT='["claude", "-p", "--model", "claude-sonnet-4-5-20250929", "--output-format", "json", "--tools", ""]'
  ```

  A model alias such as `sonnet`, or a model set in
  `~/.claude/settings.json`, is not part of the key, so a pinned argv names
  a full id. Without `--model`, the model can change without the argv
  showing it, so no verdict is kept and every part is judged on every call.
  The cache is trusted state with the same standing as the rules: any
  process running as the same person can write a verdict there. Deleting
  the directory costs only new judgements. The judged checkers share 29
  minutes from the start of the call, which the plugin enforces itself,
  since Board puts no deadline on a built-in call.

- `board rules from-standards --standards /repos/<standards> --map
  /repos/<adopter>/rust-standards.toml --into /rules/<adopter>/standards`
  reads the adopter's map, a TOML file whose `profiles` lists the profiles
  it adopts, and each `<standards>/profiles/<profile>.md`. Every row of a
  table whose header has `ID`, `Rule` and `Where it applies` columns
  becomes a rule at `<into>/<id in lower case>`. `requirement` is the
  rule, `summary` its first sentence cut to 25 words, `sources` the
  profile file, and `paths` the cell's inline-code patterns anchored at the
  map's directory. The profile is read as `CommonMark` with GitHub's
  tables, so a code span in double backticks holds a backtick, and `\|`
  inside a cell is `|`. A pattern is a glob relative to the adopter's root, in
  which `**/` may match no directory; each `**/` becomes both nothing and
  `*/`, so `**/*.rs` becomes `repos/inbox/*.rs` and `repos/inbox/*/*.rs`.
  GLOB's `*` also matches `/`, so a rule can match more files than the
  pattern meant, never fewer. The call writes nothing. Its `lines` are
  `board put --batch` lines: one write per rule, expecting the blob held
  there or `none`, and one removal per rule under `into` that no rule
  gives any more. `profiles` gives each profile's `name`, its `file` and
  how many `rules` it gave. Apply the lines with
  `board --json rules from-standards ... | jq -c '.data.output.lines[]' | board put --batch`.
  It fails with `rules::standards::map_invalid` when the map has no
  `profiles` list of names, `rules::standards::unreadable` when the map
  or a profile cannot be read, `rules::standards::no_pattern` when a
  rule's Where it applies cell holds no inline code,
  `rules::standards::empty_rule` when its Rule cell is empty,
  `rules::standards::bad_id` when its ID holds anything but ASCII
  letters, digits, `-` and `_`, and `rules::standards::duplicate_rule`
  when two rules give the same ID, ignoring case, in one profile or in
  two, or when the map lists a profile twice. Inline HTML
  in a cell, such as `<br>`, reads as a space, and an ID written as inline
  code is read without its backticks.

- `board rules for-stage --path /repos/app --stage orient --agent builder`
  prints what the registrations under `/rules/imposed/` give a builder at
  the orient stage: `skills`, each as its `rule`, `name`, `file` and
  `summary` (the rule's, or else its requirement's first sentence);
  `context`, each context file's text whole with its `rule`; `left_out`,
  the rules that did not fit; and `refused`. Registrations are fitted by
  rule path into 150 words, skipping any that do not fit, and `left_out`
  and `refused` count outside the 150. A registration whose file is missing
  is one `refused` row with `rules::stage::file_missing`, and one that Board
  marks degraded for another reason, such as a dangling source, is one with
  `rules::stage::degraded`; the others are still given, and the call exits
  0. `rules check` still fails on the second kind, and on any degraded
  stage rule outside `/rules/imposed/`; it skips only an imposed stage rule
  whose file is missing. `--path` must resolve, but it does not yet narrow
  the registrations. An unknown stage or kind of agent exits 1 with
  `rules::stage::unknown`, and a `--path` Board cannot resolve exits 1 with
  `rules::board::refused`. It writes nothing.

- `board rules report --path /repos/app` prints one `rules/report/v3`
  document of the repository mounted at `/repos/app`, for its CI to upload,
  and writes nothing. `--path /` reports on the board's own tree. The
  document holds:

  - `repository`: its `name`, from the clone's origin or `--repository`,
    the `commit` read, when it was `committed`, and whether a tracked file
    is `uncommitted`.
  - `board`: Board's `version`, and the rules board's origin and HEAD in
    `rules_from` and `rules_commit`.
  - `source_run`: the GitHub Actions run, from `GITHUB_REPOSITORY`,
    `GITHUB_RUN_ID`, `GITHUB_RUN_NUMBER` and `GITHUB_SHA`, or null when
    `GITHUB_RUN_ID` is unset. With it set and another missing or
    malformed, it is null and `refused` holds
    `rules::report::ci_env_invalid`.
  - `rules`: each rule of the imposed set, the rules under `--imposed`,
    `/rules` when left out, that reaches a file in the repository, measured
    as `check` measures it, then each rule the mounted repository holds
    itself, measured the same way over the repository's files, with its
    `paths` read from the repository's root; every one of them is listed,
    so a budget or version rule that reaches no file is `within`. A
    budget is `within` or `over`, a
    version rule `within` or `behind`, a pattern rule `within` or
    `matched`, a tree rule `over` when a doc is over its level's budget or
    too deep, `unlinked` when its only findings are unreached docs or
    broken links, and `within` otherwise, an exists rule `missing` when the
    repository holds none of its files and `within` otherwise, a contains
    rule `missing` when the repository holds none of its files, `lacking`
    when the repository's files lack an expression and `within` otherwise,
    a zero rule
    takes its state, a rule this command does not measure is `written`, and
    a degraded rule, an invalid capture or pattern, an unreadable pattern
    file or an unreadable file is `unreadable` with its `code`. An exists
    or contains rule that names the repository reaches it even when no
    file matches.
    File paths are from the repository's root, and `files`, `over`,
    `behind`, `pins`, `findings`, `over_level`, `too_deep`, `unreached`,
    `broken_links` and `lacking` list at most 20, with the rest counted in
    `omitted`. `lacking` gives each expression's `line` in the pattern
    file and, for an `each` rule, at most 20 `files` that lack it with
    the rest counted in its own `omitted`.
    `findings` gives each match's `file`, `line` and `text`, and never the
    expression; `missing` holds the repository's name when an exists rule
    or contains rule finds none of its files there, and `over` holds each
    directory over a per-directory budget. Board 0.1.9 printed `rules/report/v2`,
    which gives a pattern rule `written` and has none of these lists;
    Board still ships its schema. A rule also reaches the repository when a
    `boundary/boundary/v1` in the rules board checks it and reaches the
    repository: the boundary's `from` holds the repository's mount or a
    path above it, or it has no `from` and its `to` matches
    `github:<repository.name>`, without case. A rule only a boundary
    reaches is `written`. Each row also gives:
    - `pins`: every version a version rule found, with its `file`, `line`
      and `found`, behind or not; empty for any other rule.
    - `targets`: `file` when the rule reaches a file through `paths` or
      `applies_to`, and `body` when a boundary that reaches the
      repository checks it, so it applies to text such as a pull request
      body. An unreadable rule and the repository's own rule have `file`
      when they name any `paths` or `applies_to`. A reader treats a value
      it does not know as unknown.
    - `judged_by`: the suite the rule's `judged_by` names, or null.
    - `owed_by`: for an obligation, the record its `owed_by` names, with
      its `ref`, its `type` (null when Board finds no record there), and
      for a `github/pull/v2` its `number` and the `url` its repository and
      number give; null otherwise.
    The repository's own rule names `judged_by`, `owed_by` and a zero
    rule's `suite` as paths in the repository, and the report looks them
    up below its mount; the row's `zero.suite` and `zero.run` are from the
    repository's root.
  - `groups`: each `rules/group/v1` record and the state its members roll
    up to. A member pattern matches rule ids and suite paths, such as
    `/suites/*-review`. `counts` counts the member rules by result, and
    `suites` counts the member suites by their newest qualifying run:
    `pass`, `fail`, and `no_run` when none qualifies or `runs.latest`
    refused. The state is `failing` when a member rule fails or a member
    suite's run failed; else `stale` when a member suite has no run; else
    `unreadable` when a member rule is unreadable, `passing` when every
    measured member passes, `written` when none is measured, and
    `not_reached` when no member rule reaches the repository and no member
    suite names it. The report no longer writes the result `unmeasured`,
    which Board 0.1.6 and earlier gave the repository's own rules; the
    schema keeps it.
  - `suites`: each suite of kind `compliance` whose `subjects` name the
    repository, its newest full run of a clean revision, when it finished
    (null when the run records no time), the commit its `versions.commit`
    names, its failed cases with their notes, and `commits_since`, the
    commits from the run's commit to `repository.commit`. When git cannot
    count them, `commits_since_code` says why:
    `rules::report::run_commit_unnamed` when the run's
    `versions.commit` is missing or is not 7 to 40 lowercase hex digits,
    or when Board cannot read the run,
    `rules::report::run_commit_missing` when the clone lacks the run's
    commit, as a shallow CI checkout does (set `fetch-depth: 0`),
    `rules::report::run_commit_not_ancestor`, or `rules::report::no_git`.
    `groups` lists the paths of the groups whose member patterns match
    the suite, sorted.
  - `drift`: the repository's own rules with no imposed rule of the same
    path below the imposed root in `extra`, those whose fields differ in
    `differs`, and the imposed rules that reach no file in `not_reached`.
  - `refused`: each refusal and warning met, with the rules, groups,
    suites or boundaries it concerns in `rules`, and `severity`, `warning`
    or `refusal`. A warning leaves every row as it is but for the field it
    names:
    - `rules::report::member_unmatched`: a group member pattern matches no
      rule and no suite.
    - `rules::report::ci_env_invalid`: `GITHUB_RUN_ID` is set but is not
      a whole number, or another CI variable is missing or malformed, so
      `source_run` is null.
    - `rules::report::judged_by_unreadable`: a rule's `judged_by` names no
      suite Board reads as valid. The row keeps the path and its measured
      result.
    - `rules::report::owed_by_unreadable`: an obligation's `owed_by` names
      no valid `github/pull/v2`, `review/report/v1` or
      `plans/decision/v1`, or names a `github/pull/v1` or a pull request
      whose repository is not on GitHub. The row keeps its measured
      result, `ref` and `type`, with `number` and `url` null; `board github
      ref` writes the pull request's record, and `board github migrate
      --apply` rewrites a v1 one.
      Board marks a rule whose `judged_by` or `owed_by` reaches nothing
      degraded, but the report measures it, and this warning is its one
      entry.

    A refusal marks a row `unreadable` or leaves a group or suite without
    a row:
    - The code of a rule's `unreadable` row: Board's code for a degraded
      rule, `rules::capture::invalid`, `rules::pattern::invalid`,
      `rules::checker::unreadable`, a file's code,
      `rules::report::file_unreadable`, or, for a zero rule,
      `rules::zero::run_unreadable` or the code `runs.latest` refused
      with. The refusal names the rule, and its row carries the same code.
    - `rules::report::group_unreadable`: Board marks a group invalid, and
      the group has no `groups` row.
    - `rules::report::boundary_unreadable`: Board marks a boundary invalid,
      and the rules it checks gain no `body` target from it, so a rule only
      it reaches has no row. It names the boundary. The report cannot tell
      whether an invalid boundary reaches the repository, so the refusal
      shows in the report of every repository.
    - `rules::report::suite_unreadable`: a suite's body does not parse, and
      the suite has no `suites` row. The report reads every suite in the
      board, in every mount, so such a suite shows in the report of every
      repository, including one the suite does not name. Board indexes
      only a file that parses as a record, so a suite file that is not
      JSON is no record and shows in neither `suites` nor `refused`.

  A zero rule's row gives in `zero.measures` each measure as the run
  recorded it, a number, a label or a flag, or null when the run recorded
  none.

  The command exits 0 whatever the rules found. It fails with
  `rules::report::no_repository` when the clone has no origin and no
  `--repository` names it, and with `rules::board::refused` when Board
  refuses a read.

  A `rules/group/v1` record at `/rules/groups/<name>` names a group: a
  `title`, a `purpose` and `members`, GLOB patterns over rule paths such
  as `/rules/rust/*` or `/rules/*-server`. A rule may be in several
  groups. The index skips groups, so `check` and `for-path` never list
  one.

Board refuses every call with `board::plugin::schema_differs` when the board's
copy of either schema differs from the one the plugin ships;
`board plugin enable rules` replaces the board's copy. When Board refuses a request the plugin makes, such as
a malformed path, the plugin fails with `rules::board::refused`, carrying
Board's code and hint.

The capabilities run in Board's own process and read the board as
`board query`, `board refs` and `board get` do. They consider only the rules in the board's own working tree,
never those in mounted boards, though those rules' patterns reach mounted
files.

## Enabling

Board has the plugin built in, so nothing is installed:

    board plugin enable rules

An older install at `${XDG_DATA_HOME:-$HOME/.local/share}/board/plugins/rules`
makes `call` and `plugin enable` fail with `board::plugin::duplicate`.
Remove it; it is usually a symlink to a checkout, so remove the link, not the
checkout.

The directory also holds `SKILL.md`, the instructions an agent follows when it
works in a board that holds rules. Link the directory into the agent's
skills to install it:

    ln -s "$PWD" ~/.claude/skills/rules

### The Claude Code mod

`claude-code/` holds a Claude Code mod. When a session starts, it adds one
line per rule on the repository to the session's context, naming the rule
and its path patterns or usage. A rule with neither, and a rule on the
board's own record folders, which agents write with `board put`, keep their
requirement there in full. Before an edit of a file runs, it gives the
requirement of each rule on that file, with an obligation's `close` line
beneath it. Load it with
`claude --plugin-dir "$PWD/claude-code"`, or name that directory in
`CLAUDE_CODE_PLUGIN_DIRS`. It runs `board` from `PATH`, `~/.local/bin`,
`/opt/homebrew/bin` or `/usr/local/bin`. It needs Claude Code 2.1.325 or
later, which names the plugin each band row is asked of.
[docs/plugins/rules-claude-code.md](../../docs/plugins/rules-claude-code.md)
explains the design.

## Developing

The plugin is the crate `crates/board-plugin-rules`. It generates the
manifest's input and output schemas from Rust structs with schemars, and
generates the record schemas from `RuleRecord` and `SourceRecord` in
`src/records.rs`. Its `types/` directory holds them as committed goldens,
which a test compares with what the structs generate; `SNAPSHOTS=overwrite`
rewrites them. The same test keeps this repository's own copies under
`.board/types/rules/` equal to them. A rule's properties carry titles,
as the former Python plugin generated them.
`checker` is one object listing every kind's fields, with an `allOf` of the kinds, each required when `check` names it,
because Board checks no reference under `anyOf` or `oneOf`.

This directory keeps `SKILL.md` and the mod. The tests of the plugin through
the binary are in `crates/board-cli/src/tests/built_in/rules.rs` and the
files beside it in `rules/`, which run the same commands in process.
The judged tests start a stub agent script, never a model.
`claude plugin test claude-code` runs the mod's tests.

`rules.migrate --owed_by true [--apply true]` sets `owed_by` on each
obligation that lacks it. Three rules are tried in order, and the first that
gives exactly one record decides. The first rule reads the pull request the
requirement names as `owner/repo#n`, or as `#n` after a word such as `PR` or
`pull`, with any numbers joined to it by `and` or commas, and a mount in
`applies_to` whose clone's origin gives the owner and repository. A number the board holds as an issue record is no match. The second takes the one
`review/report/v1` among `sources`, and the third takes the one
`plans/decision/v1` among them. A pull request the board holds no record of is
listed under `commands` with the `github.ref` command that writes it, and
nothing is set. Two records under one rule are listed under `ambiguous` with
`rules::migrate::ambiguous`. An obligation no rule matches is listed under
`unmatched`. A record that cannot be read is listed under `unread` with
`rules::migrate::unread`. Without `--apply` it writes nothing, and without
`--owed_by` it neither reads nor writes. With both, every rewrite lands in one
commit whose trailer is `Board-Bulk: migrate controls`. Each nested board runs
it itself.

`rules.migrate --rename true` renames what a board calls a control to a rule,
history included. It moves each `controls/control/v1` and
`controls/source/v1` from `/controls/` to `/rules/` as a `rules/rule/v1` or
`rules/source/v1`, and a rule's `rule` becomes its `checker`. A boundary's
`checks[].control`, a crossing verdict's `control` and `rule`, a plan's
`owed[].control` and a flow check's `controls` take their new names, and a
flow's `controlled-paths` and `planned-controlled` checks become `rule-paths`
and `planned-rule-paths`. In every record's strings and every Markdown file,
each `/controls/` path, in this board or under a mount, becomes `/rules/`;
`controls.<capability>` becomes `rules.<capability>`; and the old type names
become the new ones. crumbkit/board's own `controls/rules/<name>` becomes
`rules/<name>`. A flow version stored at the hash of its JSON is stored
again at the hash of its new JSON and the old version is kept, so a change
in a mounted board that still names it keeps reading. Every record in this
board that named the old version names the new one, so each change is pinned
to it. Every other flow that is not stored at the hash of its JSON, such as one a change holds at `/changes/<name>/flow` or a copy in a handoff, is rewritten where it is, since nothing pins it by a hash; one under `/controls/` moves to `/rules/` as any file there does.

Attention orders, effects and each order's context are never rewritten,
since they carry a signature; the records they name are rewritten as any
other. The orders and effects that hold an old name are listed under
`signed`. Each of these is listed under `kept`, with why, and left for a
person to change: a mount pointer under `/controls/`; a file under
`/controls/` that is not UTF-8 text, or whose JSON does not parse as a
record; a flow under `/flows/` that would change but is not stored at the hash of its JSON;
and the records under `/changes/control-becomes-rule/` and
`/changes/rule-rename-rest/`, which describe the rename in the old names. Two flow versions that rename to the same JSON are
stored once, and both are re-pointed to it. A reference into a mounted board
that has not migrated yet resolves through the moved prefix until it does.

The rename, dry run and apply alike, refuses with
`rules::migrate::config_first` and writes nothing while `.board/board.json`
does not name `rules` in `plugins` or still names `controls`, since a plugin
may not write the config.
Edit the config to name `rules` in place of `controls`, commit it, and run the
rename again.

The dry run lists each write under `writes`, with `to` for a move, and gives
a `digest`. `--apply true --digest <digest>` writes them in one commit whose
trailer is `Board-Bulk: rename controls to rules`, or refuses with
`rules::migrate::stale` and writes nothing when its writes differ from the dry
run's, as when a record changed since. A file Board cannot read refuses the
whole rename with `rules::migrate::unread`, before any write. A second run
lists no writes. It reads and writes only the board's own tree, so each board
runs it itself.
