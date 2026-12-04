import { expect, test } from 'claude-code/testing'
import type { On } from 'claude-code'
import type { Engine } from 'claude-code/testing'

import { BOARD_COMMAND, writes } from '../hooks/command'
import { named } from '../hooks/named'

// These prove which Bash calls the mod refuses and what the refusal says,
// with board stood in by a process.run hook. They do not run board: the
// Python tests prove what github.covers answers, by the rules the github
// actions, the pre-push hook and the boundary plugin share.

const TO = 'github:octo/widgets'

/** What github.covers answers: the destination it names as covered, null for none, 'fails', or 'unentered' when the covers script cannot cd into the directory. */
type Covers = (asked: { dir: string; flags: string[] }) => string | null | 'fails' | 'unentered'

/** Stands in for board and the Bash tool beneath the mod, and keeps what ran. */
function engine(on: On, answer: { covers: Covers }) {
  const asked: string[] = []
  const ran: string[] = []
  on('process.run', (_, e) => {
    const [dir = '', ...flags] = e.argv.slice(4)
    asked.push(`covers in '${dir}' ${flags.join(' ')}`)
    const to = answer.covers({ dir, flags })
    const covered = to === null || to === 'fails' || to === 'unentered' ? [] : [{ to, boundaries: ['/boundaries/octo'] }]
    const stdout = to === 'fails' || to === 'unentered' ? '' : JSON.stringify({ data: { output: { covered } } })
    return { value: { exitCode: to === 'fails' ? 1 : to === 'unentered' ? 3 : 0, stdout, stderr: '', isStdoutTruncated: false, isStderrTruncated: false } }
  })
  on('tool.call', (_, e) => {
    ran.push(e.tool === 'Bash' ? e.command : e.tool === 'Agent' ? e.prompt : e.tool)
    return { result: { stdout: '', stderr: '', interrupted: false } } as never
  })
  return { asked, ran }
}

/** The context an Agent call's result carries for the lead. */
const agent = async ($: Engine, prompt: string) => (await $.tool.call({ tool: 'Agent', description: 'Build it', prompt })).context

const PUSH_ADVICE =
  'github::brief::covered: This git push sends commits to github:octo/widgets, which a boundary in the personal ' +
  'board covers. Content for it goes through Board, which has the boundary check it first. Next: run `cd ../widgets && ' +
  'board call github.push`. It pushes the branch checked out to origin. It sends no tags, and `board call github.tag` sends a new one.'

test('a builder prompt whose code span pushes to a covered repository is advised, and one to another repository is not', async ($, on) => {
  const { asked, ran } = engine(on, { covers: ({ dir }) => (dir === '../widgets' ? TO : null) })
  const covered = 'board-brief: /changes/t\n\nWhen it is done, run `cd ../widgets && git push`.'
  expect(await agent($, covered)).toEqual([PUSH_ADVICE])
  expect(ran).toEqual([`${covered}\n\n${PUSH_ADVICE}`])
  const uncovered = 'board-brief: /changes/t\n\nWhen it is done, run `cd ../gadgets && git push`.'
  expect(await agent($, uncovered)).toBeUndefined()
  expect(ran[1]).toBe(uncovered)
  expect(asked).toEqual(["covers in '../widgets' --action push", "covers in '../gadgets' --action push"])
})

test('a fenced block in a builder prompt is read like a span, and prose outside code is not', async ($, on) => {
  const { asked, ran } = engine(on, { covers: always })
  const fenced = 'Then:\n\n```sh\ngh pr create -R octo/widgets --title T --body B\n```\n'
  expect((await agent($, fenced))?.[0]).toMatch(
    /^github::brief::covered: This gh command sends content that github\.pr-create sends to github:octo\/widgets/,
  )
  const prose = 'Then git push and gh pr create --title T --body B.'
  expect(await agent($, prose)).toBeUndefined()
  expect(ran[1]).toBe(prose)
  expect(asked).toEqual(["covers in '' --action pr-create --repo octo/widgets", "covers in '' --action pr-create"])
})

test('a write a builder prompt repeats is asked about once, and a push to another remote is asked about too', async ($, on) => {
  const { asked } = engine(on, { covers: always })
  const advice = await agent($, 'Run `git push`, then:\n\n```\ngit push\n```\n\nand later `git push upstream`.')
  expect(asked).toEqual(["covers in '' --action push", "covers in '' --action push --remote upstream"])
  expect(advice?.[0]?.split('\n')).toHaveLength(1)
})

test('a github.covers that fails leaves the builder prompt untouched, and one that answers advises it', async ($, on) => {
  const answer: { covers: Covers } = { covers: () => 'fails' }
  const { ran } = engine(on, answer)
  const prompt = 'Run `git push` when done.'
  expect(await agent($, prompt)).toBeUndefined()
  expect(ran).toEqual([prompt])
  answer.covers = always
  expect(await agent($, prompt)).toHaveLength(1)
})

const always: Covers = () => TO

const bash = async ($: Engine, command: string) => {
  const answer = await $.tool.call({ tool: 'Bash', command })
  return 'deny' in answer && typeof answer.deny === 'string' ? answer.deny : answer.isError ? String(answer.text) : null
}

test('a git push to a covered repository is refused with the board command, and one to another repository runs', async ($, on) => {
  const answer = { covers: always }
  const { asked, ran } = engine(on, answer)
  expect(await bash($, 'git push')).toBe(
    'This git push sends commits to github:octo/widgets, which a boundary in the personal board covers. Content ' +
      'for it goes through Board, which has the boundary check it first. Next: run `board call github.push`. It ' +
      'pushes the branch checked out to origin. It sends no tags, and `board call github.tag` sends a new one.',
  )
  expect(asked).toEqual(["covers in '' --action push"])
  expect(ran).toEqual([])
  answer.covers = () => null
  expect(await bash($, 'git push')).toBeNull()
  expect(ran).toEqual(['git push'])
})

test('gh pr create is refused with github.pr-create carrying the same title and body, here-document and all', async ($, on) => {
  // Only octo/widgets is covered, so the checkout is not, and main's check alone reads the here-document.
  engine(on, { covers: ({ flags }) => (flags.includes('--repo') ? TO : null) })
  const command = `gh pr create -R octo/widgets --base main --title "Add a gear" --body "$(cat <<'EOF'\nDon't break it.\ngit push\nEOF\n)"`
  expect(await bash($, command)).toContain(
    `Next: run \`board call github.pr-create --title "Add a gear" --body "$(cat <<'EOF'\nDon't break it.\ngit push\nEOF\n)" --base main\`.`,
  )
})

test('each gh write names its matching action, number and text', () => {
  const next = (command: string) => writes(command)?.map(w => w.next)
  expect(next('gh pr edit 12 --title New')).toEqual(['board call github.pr-edit --number 12 --repo <owner>/<name> --title New'])
  expect(next('gh pr edit --remove-milestone 12 --title New')).toEqual([
    'board call github.pr-edit --number 12 --repo <owner>/<name> --title New',
  ])
  expect(next('gh pr edit 12 -R octo/gadgets --title New')).toEqual(['board call github.pr-edit --number 12 --repo octo/gadgets --title New'])
  expect(next('gh pr comment https://github.com/octo/widgets/pull/7 -b "Looks right"')).toEqual([
    'board call github.comment --number 7 --repo <owner>/<name> --body "Looks right"',
  ])
  expect(next('gh issue comment 3 --body-file notes.md')).toEqual([
    'board call github.comment --number 3 --repo <owner>/<name> --body "$(cat notes.md)"',
  ])
  expect(next("gh issue create -t Wobble -b 'It wobbles.'")).toEqual(["board call github.issue-create --title Wobble --body 'It wobbles.'"])
  expect(next('gh pr create --fill --draft')).toEqual(['board call github.pr-create --title <title> --body <body> --draft true'])
  expect(next('gh api -X PATCH repos/octo/widgets/pulls/3 -f title=x')).toEqual([
    'board call github.pr-edit --number 3 --repo octo/widgets --title <title>',
  ])
  expect(next('gh api repos/{owner}/{repo}/issues/4/comments -f body=hi')).toEqual([
    'board call github.comment --number 4 --repo <owner>/<name> --body <body>',
  ])
})

test('gh api reads its own flags: -f takes a field, and -X and -f take a value joined to them', () => {
  const actions = (command: string) => writes(command)?.map(w => [w.action, w.repo])
  expect(actions('gh api -f title=x repos/octo/widgets/issues')).toEqual([['issue-create', 'octo/widgets']])
  expect(actions('gh api -XPOST repos/octo/widgets/issues -ftitle=x')).toEqual([['issue-create', 'octo/widgets']])
  expect(actions('gh api -XGET repos/octo/widgets/issues -f state=open')).toEqual([])
})

test('gh commands with no matching action that send text are refused, and the same commands without text run', async ($, on) => {
  const { ran } = engine(on, { covers: always })
  const sending = ['gh pr merge 3 --squash --body "Merged"', 'gh issue close 4 -c "Done"', 'gh release edit v1 --notes x', 'gh pr review 3 --approve -b ok']
  for (const command of sending) expect(await bash($, `${command} -R octo/widgets`)).toContain('Board has no action for this write.')
  expect(await bash($, 'gh pr merge 3 --squash')).toBeNull()
  expect(await bash($, 'gh issue close 4')).toBeNull()
  expect(ran).toEqual(['gh pr merge 3 --squash', 'gh issue close 4'])
})

test('a git push of a tag is refused with github.tag, whichever way it names the tag', async ($, on) => {
  const { asked } = engine(on, { covers: always })
  const tag =
    'This git push sends a tag to github:octo/widgets, which a boundary in the personal board covers. Content for it ' +
    'goes through Board, which has the boundary check it first. Next: run `board call github.tag --name v1 --target ' +
    '<40-hex sha> --message <message>`. It creates a new tag at a commit on the default branch, and never moves or deletes one.'
  expect(await bash($, 'git push origin tag v1')).toBe(tag)
  expect(await bash($, 'git push origin refs/tags/v1')).toBe(tag)
  expect(await bash($, 'git push origin v1:refs/tags/v1')).toBe(tag)
  expect(await bash($, 'git push origin v1 --tags')).toContain('Next: run `board call github.tag --name <name> --target')
  expect(await bash($, 'git push --follow-tags')).toContain('Next: run `board call github.tag --name <name> --target')
  expect(asked.slice(0, 2)).toEqual(["covers in '' --action tag --remote origin", "covers in '' --action tag --remote origin"])
  expect(await bash($, 'git push origin main')).toContain('Next: run `board call github.push`.')
})

test('a git push that deletes a tag or branch is refused as a push that says Board never deletes them', async ($, on) => {
  engine(on, { covers: always })
  for (const command of ['git push --delete origin v1', 'git push origin :refs/tags/v1', 'git push -d origin old']) {
    const refused = await bash($, command)
    expect(refused).toContain('This git push sends commits')
    expect(refused).toContain('Board never deletes tags or branches.')
  }
  expect(await bash($, 'git push origin main')).not.toContain('never deletes')
})

test('gh release create, with or without notes, and a POST of a release are refused with github.release-create', async ($, on) => {
  const { asked, ran } = engine(on, { covers: always })
  expect(await bash($, 'gh release create -R octo/widgets v1 a.dmg --notes "It turns." --title "Widgets 1"')).toBe(
    'This gh command sends content that github.release-create sends to github:octo/widgets, which a boundary in the ' +
      'personal board covers. Content for it goes through Board, which has the boundary check it first. Next: run ' +
      '`board call github.release-create --tag v1 --title "Widgets 1" --notes "It turns." --assets <directory>`. It ' +
      'uploads every file directly inside the --assets directory, so put the files to publish in a directory of their own.',
  )
  expect(await bash($, 'gh release create v1 a.dmg -R octo/widgets')).toContain(
    'Next: run `board call github.release-create --tag v1 --notes <notes> --assets <directory>`.',
  )
  expect(await bash($, 'gh release create v1 -F notes.md -R octo/widgets')).toContain(
    'Next: run `board call github.release-create --tag v1 --notes "$(cat notes.md)"`.',
  )
  expect(await bash($, 'gh api -X POST repos/octo/widgets/releases -f tag_name=v1')).toContain(
    'Next: run `board call github.release-create --tag <tag> --notes <notes>`.',
  )
  expect(asked.at(-1)).toBe("covers in '' --action release-create --repo octo/widgets")
  expect(await bash($, 'gh release view v1')).toBeNull()
  expect(ran).toEqual(['gh release view v1'])
})

test('assignments, wrappers and redirections around a push leave the push and its remote', () => {
  expect(writes('GIT_TRACE=1 env git push -q origin main 2>&1 | tail -3')?.map(w => [w.action, w.remote])).toEqual([['push', 'origin']])
  expect(writes('git -c push.default=current push --repo=upstream > log.txt')?.map(w => w.remote)).toEqual(['upstream'])
})

test('another git directory or work tree leaves the push unread, and the same push in place is read', () => {
  expect(writes('git --git-dir=../other/.git push')?.map(w => w.dir)).toEqual([null])
  expect(writes('GIT_DIR=../x git push')?.map(w => w.dir)).toEqual([null])
  expect(writes('git push')?.map(w => w.dir)).toEqual([''])
})

test('a cd inside a subshell moves only the commands inside it', () => {
  expect(writes('(cd ../other && git push) && git push')?.map(w => w.cd)).toEqual(['../other', ''])
})

test('a repository on another GitHub host is not read, and one on github.com is', () => {
  expect(writes('gh pr create -R github.example.com/octo/widgets -t T -b B')).toEqual([])
  expect(writes('gh pr create -R github.com/octo/widgets -t T -b B')?.map(w => w.repo)).toEqual(['octo/widgets'])
})

test('a pull request from another branch says the board command opens it from the branch checked out', async ($, on) => {
  engine(on, { covers: always })
  expect(await bash($, 'gh pr create -R octo/widgets --head other -t T -b B')).toContain(
    'Next: run `board call github.pr-create --title T --body B`. It opens the pull request from the branch checked out, not from other.',
  )
})

test('reads and other commands make no write and run nothing before the call', async ($, on) => {
  const { asked, ran } = engine(on, { covers: always })
  const reads = [
    'git status && git log -1',
    'gh pr view 12',
    'gh api repos/octo/widgets/pulls',
    'gh api -X GET repos/octo/widgets/issues -f state=open',
    "echo 'git push'",
    'cat <<EOF > notes.md\ngit push\nEOF',
    "gh api graphql -f query='query { viewer { login } }'",
  ]
  for (const command of reads) expect(await bash($, command)).toBeNull()
  expect(asked).toEqual([])
  expect(ran).toEqual(reads)
})

test('a gh api write names its repository to github.covers', async ($, on) => {
  const { asked } = engine(on, { covers: ({ flags }) => (flags.includes('octo/widgets') ? TO : null) })
  expect(await bash($, 'gh api -X DELETE repos/octo/widgets/git/refs/heads/x')).toContain('This gh api call writes')
  expect(await bash($, 'gh api -X DELETE repos/someone/else/git/refs/heads/x')).toBeNull()
  expect(asked).toEqual([
    "covers in '' --action api --repo octo/widgets",
    "covers in '' --action api --repo someone/else",
    "covers in '' --action api",
  ])
})

test('a github.covers that fails lets the write run', async ($, on) => {
  const { ran } = engine(on, { covers: () => 'fails' })
  expect(await bash($, 'git push origin main')).toBeNull()
  expect(ran).toEqual(['git push origin main'])
})

test('a command the mod cannot parse runs, and the same command parsed is refused', async ($, on) => {
  const { ran } = engine(on, { covers: always })
  expect(await bash($, 'git push "origin')).toBeNull()
  expect(ran).toEqual(['git push "origin'])
  expect(await bash($, 'git push "origin"')).toContain('Next: run `board call github.push`')
})

test('cd and git -C move the push, and the refusal names the same directory', async ($, on) => {
  const { asked } = engine(on, { covers: always })
  expect(await bash($, 'cd ../widgets && git -C sub push upstream main')).toContain('Next: run `cd ../widgets/sub && board call github.push`.')
  expect(asked).toEqual(["covers in '../widgets/sub' --action push --remote upstream"])
  expect(await bash($, 'cd "$TARGET" && git push')).toBeNull()
})

test('the board command is named in one place', () => {
  expect(BOARD_COMMAND).toBe('board call github.')
})

/**
 * What github.covers answers when a boundary covers the checkout or not, and
 * covers each repository in `repos` and no other.
 */
const where =
  (checkout: boolean, ...repos: string[]): Covers =>
  ({ flags }) => {
    const at = flags.indexOf('--repo')
    if (at < 0) return checkout ? TO : null
    const repo = flags[at + 1] ?? ''
    return repos.includes(repo) ? `github:${repo}` : null
  }

/** The repository the mod reads each gh write as naming in a covered checkout, or 'none'. */
const aim = (command: string) => named(command)?.map(w => w.repo ?? 'none')

/** Review r9's three writes, each naming c/d with a flag that takes a value. */
const R9 = [
  "gh api -X POST repos/c/d/issues/5/comments --header 'Accept: application/vnd.github+json' -f body=x",
  'gh release create v2 -R c/d --notes-start-tag v1 --notes x',
  'gh pr create -R c/d -t T -b B --recover state.json',
]

test('in an uncovered checkout, r9 writes naming a covered c/d are refused as on main, and run where no boundary covers c/d', async ($, on) => {
  const answer: { covers: Covers } = { covers: where(false, 'c/d') }
  const { ran } = engine(on, answer)
  for (const command of R9) expect([command, await bash($, command)]).toEqual([command, expect.stringContaining('to github:c/d, which a boundary')])
  answer.covers = where(false)
  for (const command of R9) expect(await bash($, command)).toBeNull()
  expect(ran).toEqual(R9)
})

test('in a covered checkout, r9 writes are read as naming c/d: refused where a boundary covers c/d, and run where none does', async ($, on) => {
  const answer: { covers: Covers } = { covers: where(true, 'c/d') }
  const { ran } = engine(on, answer)
  for (const command of R9) {
    expect(aim(command)).toEqual(['c/d'])
    expect([command, await bash($, command)]).toEqual([command, expect.stringContaining('to github:c/d, which a boundary')])
  }
  answer.covers = where(true)
  for (const command of R9) expect(await bash($, command)).toBeNull()
  expect(ran).toEqual(R9)
})

/** Writes main lets run in an uncovered checkout even where a boundary covers c/d, since it does not read their repository. */
const MAIN_RUNS = [
  'gh pr comment https://github.com/c/d/pull/5 -b x',
  'GH_REPO=c/d gh pr edit 5 --body x',
  'gh pr edit 5 -R=c/d --body x',
  'gh api -X POST https://api.github.com/repos/c/d/issues/5/comments -f body=x',
  "gh api graphql -f query='mutation { x }'",
  'gh repo edit c/d -d x',
]

test('in an uncovered checkout, a write main does not read as c/d runs as on main, and in a covered checkout it is refused', async ($, on) => {
  const answer: { covers: Covers } = { covers: where(false, 'c/d') }
  const { ran } = engine(on, answer)
  for (const command of MAIN_RUNS) expect([command, await bash($, command)]).toEqual([command, null])
  expect(ran).toEqual(MAIN_RUNS)
  answer.covers = where(true, 'c/d')
  for (const command of MAIN_RUNS) expect([command, await bash($, command)]).toEqual([command, expect.any(String)])
  expect(ran).toEqual(MAIN_RUNS)
})

/** Writes the mod cannot positively read as naming one repository. */
const UNREAD = [
  'gh pr edit 5 --body x',
  'gh issue comment 3 -b hi',
  'gh pr create -t T -b B',
  'gh release create v1 --notes x',
  'gh pr merge 3 -b done',
  'gh repo edit -d x',
  "gh api -X PATCH 'repos/{owner}/{repo}/pulls/5' -f title=x",
  'export GH_REPO=a/b; gh pr edit 5 --body x',
  'gh pr edit 5 -R=a/b --body x',
  'gh pr edit 5 -Ra/b --body x',
  'gh pr edit 5 -R git@github.com:a/b.git --body x',
  'gh pr edit 5 -R github.com/a/b --body x',
  "gh pr edit 5 -R '' --body x",
  'gh pr edit 5 -R "$R" --body x',
  'gh pr edit 5 -R a/b --repo c/d --body x',
  'gh pr comment HTTPS://github.com/a/b/pull/5 -b x',
  'gh pr comment https://www.github.com/a/b/pull/5 -b x',
  'gh pr comment https://github.com:443/a/b/pull/5 -b x',
  'gh pr comment https://x@github.com/a/b/pull/5 -b x',
  'gh pr comment "$PR_URL" -b x',
  'gh pr comment https://github.com/a/b/pull/5 -R a/b -b x',
  'GH_REPO=git@github.com:a/b.git gh pr edit 5 --body x',
  'GH_REPO= gh pr edit 5 --body x',
  'GH_REPO="$R" gh pr edit 5 --body x',
  'GH_REPO=a/b gh pr edit 5 -R a/b --body x',
  'GH_HOST=github.com gh pr edit 5 -R a/b --body x',
  'gh api --hostname github.com -X PATCH repos/a/b/pulls/5 -f title=x',
  "gh api -X PATCH 'repos/{owner}/b/pulls/5' -f title=x",
  "gh api -X PATCH 'repos/a/b$(id)/pulls/5' -f title=x",
  'gh pr comment -R a/b -b x -- https://github.com/c/d/pull/5',
  'gh api -X POST -- repos/a/b/issues/5/comments -f body=x',
  'gh pr comment 5 -R a/b --frobnicate on -b x',
  'gh pr comment 5 -R a/b -b $MSG',
  'gh api -X POST https://api.github.com/repos/a/b/issues/5/comments -f body=x',
  'gh api -X POST repositories/12345/issues/5/comments -f body=x',
  'gh api -X POST "$P" -f body=x',
  'gh api -X POST user/repos -f name=x',
  "gh api graphql -f query='mutation { addComment(input: {subjectId: \"x\", body: \"y\"}) { clientMutationId } }'",
  "gh api graphql -f query='Mutation{x}'",
  'gh api graphql -F query=@mutation.graphql',
  'gh api graphql -f query="$Q"',
  'gh api graphql --input query.json',
]

test('in a covered checkout, a write the mod cannot read as naming one repository is refused as required without asking about a repository', async ($, on) => {
  const { asked, ran } = engine(on, { covers: where(true) })
  for (const command of UNREAD) {
    expect([command, aim(command)]).toEqual([command, ['none']])
    expect([command, await bash($, command)]).toEqual([command, expect.stringMatching(/^github::repo::required: /)])
  }
  expect(asked.filter(line => line.includes('--repo'))).toEqual([])
  expect(ran).toEqual([])
})

test('in an uncovered checkout, or where board fails, the same writes run as on main', async ($, on) => {
  const answer: { covers: Covers } = { covers: where(false) }
  const { ran } = engine(on, answer)
  for (const command of UNREAD) expect([command, await bash($, command)]).toEqual([command, null])
  answer.covers = () => 'fails'
  for (const command of UNREAD) expect([command, await bash($, command)]).toEqual([command, null])
  expect(ran).toEqual([...UNREAD, ...UNREAD])
})

/** Writes the mod reads as naming a/b, each in one allow-listed form with flags it knows. */
const READ = [
  'gh pr edit 5 -R a/b --body x',
  'gh pr edit 5 --repo a/b --body x',
  'gh pr edit 5 --repo=a/b --body "New body"',
  'gh pr comment https://github.com/a/b/pull/5 -b x',
  'gh issue comment https://github.com/a/b/issues/5 -b "A comment"',
  'GH_REPO=a/b gh pr edit 5 --body x',
  'gh api -X PATCH repos/a/b/pulls/5 -f title=x',
  "GH_REPO=a/b gh api -X PATCH 'repos/{owner}/{repo}/pulls/5' -f title=x",
  'gh issue edit -R a/b --remove-type 6 -b x',
  'gh api -X POST repos/a/b/issues -f title=x --paginate -H "Accept: x"',
  'gh repo edit a/b -d x',
  'GH_REPO=a/b gh repo edit -d x',
  "gh pr create -R a/b -t 'Read GH_REPO in the mod' -b x",
  "gh pr create -R a/b -t 'GH_HOST note' -b x",
]

test('each allow-listed form is read as naming a/b, and its twin with a second place is not', () => {
  for (const command of READ) expect([command, aim(command)]).toEqual([command, ['a/b']])
  expect(aim('gh pr edit 5 -R a/b --repo c/d --body x')).toEqual(['none'])
  expect(aim('GH_REPO=c/d gh repo edit a/b -d x')).toEqual(['none'])
})

test('in a covered checkout, a write read as a/b is refused where a boundary covers a/b, and one main reads as a/b runs where none does', async ($, on) => {
  const answer: { covers: Covers } = { covers: where(true, 'a/b') }
  const { ran } = engine(on, answer)
  for (const command of READ) expect([command, await bash($, command)]).toEqual([command, expect.stringContaining('github:')])
  answer.covers = where(true)
  const mainReads = READ.filter(command => writes(command)?.[0]?.repo === 'a/b')
  for (const command of mainReads) expect([command, await bash($, command)]).toEqual([command, null])
  expect(ran).toEqual(mainReads)
})

test('GH_REPO or GH_HOST inside a quoted title means nothing, even where board fails, and as an assignment before gh it is read', async ($, on) => {
  const answer: { covers: Covers } = { covers: () => 'fails' }
  const { ran } = engine(on, answer)
  expect(await bash($, "gh pr create -t 'Read GH_REPO in the mod' -b x")).toBeNull()
  expect(await bash($, "gh pr create -R c/d -t 'GH_HOST note' -b x")).toBeNull()
  answer.covers = where(false, 'c/d')
  expect(await bash($, "gh pr create -R c/d -t 'GH_HOST note' -b x")).toContain('to github:c/d, which a boundary')
  answer.covers = where(true)
  expect(await bash($, "gh pr create -t 'Read GH_REPO in the mod' -b x")).toMatch(/^github::repo::required: /)
  expect(await bash($, 'export GH_REPO=c/d; gh pr create -t T -b x')).toMatch(/^github::repo::required: /)
  expect(await bash($, 'GH_HOST=ghe.example.com gh pr create -R c/d -t T -b x')).toMatch(/^github::repo::required: /)
  expect(ran).toHaveLength(2)
})

test('a builder prompt with an unread write in a covered checkout is advised that it is required, and in an uncovered one is not', async ($, on) => {
  const answer: { covers: Covers } = { covers: where(true) }
  engine(on, answer)
  expect(await agent($, 'Then run `gh pr edit 12 --title New`.')).toEqual([expect.stringMatching(/^github::repo::required: /)])
  answer.covers = where(false)
  expect(await agent($, 'Then run `gh pr edit 12 --title New`.')).toBeUndefined()
})

test('the required refusal suggests only -R, which both checks read, and for gh repo edit a checkout no boundary covers', async ($, on) => {
  engine(on, { covers: where(true) })
  const refused = await bash($, 'gh pr edit 12 --title New')
  expect(refused).toContain('It reads `-R <owner>/<name>` or `--repo <owner>/<name>`, in one place')
  expect(refused).toContain('Next: run it again with `-R <owner>/<name>`, or run `board call github.pr-edit --number 12 --repo <owner>/<name> --title New`.')
  expect(refused).not.toContain('GH_REPO')
  expect(await bash($, 'gh api -X POST user/repos -f name=x')).toContain('Next: run it again with a literal `repos/<owner>/<name>/...` path.')
  expect(await bash($, 'gh repo edit -d x')).toContain(
    'Next: gh repo edit takes no -R, so run it from a checkout of that repository that no boundary covers, or ask the owner.',
  )
})

/** Writes gh accepts in spellings r10 found unread: `new` aliases, -R before the verb, and a valued flag bundled after a switch. */
const R10 = [
  'gh pr new -R c/d -t T -b B',
  'gh issue new -R c/d -t T -b B',
  'gh release new v2 -R c/d --notes x',
  'gh pr -R c/d comment 5 -b x',
  'gh pr --repo=c/d edit 5 -b x',
  'gh issue -R c/d create -t T -b x',
  'gh pr review 5 -R c/d -cb x',
  'gh pr merge 5 -R c/d -sb x',
]

test('in a covered checkout, r10 spellings are read as naming c/d: refused where a boundary covers c/d, and run where none does', async ($, on) => {
  const answer: { covers: Covers } = { covers: where(true, 'c/d') }
  const { ran } = engine(on, answer)
  for (const command of R10) {
    expect([command, aim(command)]).toEqual([command, ['c/d']])
    expect([command, await bash($, command)]).toEqual([command, expect.stringContaining('to github:c/d, which a boundary')])
  }
  answer.covers = where(true)
  for (const command of R10) expect([command, await bash($, command)]).toEqual([command, null])
  expect(ran).toEqual(R10)
})

test('in an uncovered checkout, r10 spellings run as on main', async ($, on) => {
  const { ran } = engine(on, { covers: where(false, 'c/d') })
  for (const command of R10) expect([command, await bash($, command)]).toEqual([command, null])
  expect(ran).toEqual(R10)
})

/** gh commands named.ts does not know to be reads: unknown verbs and groups, flags where it expects none, unknown bundles and expanded words. */
const UNKNOWN = [
  'gh pr frobnicate 5 -b x',
  'gh pr -x comment 5 -b x',
  'gh pr -R c/d -x comment 5 -b x',
  'gh pr review 5 -R c/d -zb x',
  'gh pr review 5 -R c/d --frobnicate',
  'gh pr merge 5 -R c/d -s"$X"',
  'gh issue transfer 5 c/d -R a/b',
  "gh label create bug -d 'text' -R c/d",
  'gh gist create notes.md',
  'gh "$GROUP" create -t T -b x',
  'gh pr "$VERB" 5 -b x',
  'gh -R c/d pr comment 5 -b x',
]

test('in a covered checkout, a gh command not known to be a read is refused as required, and in an uncovered one it runs', async ($, on) => {
  const answer: { covers: Covers } = { covers: where(true, 'c/d') }
  const { ran } = engine(on, answer)
  for (const command of UNKNOWN) {
    expect([command, aim(command)]).toEqual([command, ['none']])
    expect([command, await bash($, command)]).toEqual([command, expect.stringMatching(/^github::repo::required: /)])
  }
  answer.covers = where(false, 'c/d')
  for (const command of UNKNOWN) expect([command, await bash($, command)]).toEqual([command, null])
  expect(ran).toEqual(UNKNOWN)
})

/** gh commands named.ts knows to be reads or to send no content, and known commands that send no text. */
const KNOWN_READS = [
  'gh pr view 5',
  'gh pr ls',
  'gh pr checks 506 -R a/b --watch',
  'gh pr diff 5',
  'gh run watch 1',
  'gh run view 1 --log-failed',
  'gh run rerun 1 --failed -R a/b',
  'gh pr ready 5 --undo',
  'gh auth status',
  'gh search prs needle',
  'gh repo view a/b',
  'gh --version',
  'gh pr merge 3 --squash',
  'gh pr -R a/b view 5',
  'gh pr merge 5 -R c/d --squash --delete-branch',
  'gh issue close 5 --reason "not planned"',
  'gh repo edit --enable-wiki=false',
  'gh issue edit 5 --add-label bug',
  'gh release edit v1 --draft=false',
]

test('in a covered checkout, known reads, commands that send no content and known commands that send no text run without asking', async ($, on) => {
  const { asked, ran } = engine(on, { covers: where(true) })
  for (const command of KNOWN_READS) {
    expect([command, aim(command)]).toEqual([command, []])
    expect([command, await bash($, command)]).toEqual([command, null])
  }
  expect(asked).toEqual([])
  expect(ran).toEqual(KNOWN_READS)
})

/** r11's writes, each sending text by a flag outside main's TEXT table, and naming c/d. */
const R11 = [
  'gh repo edit c/d --add-topic secretproject',
  'gh repo edit c/d --homepage https://secret.example',
  'gh repo edit c/d -h https://secret.example',
  'gh release edit v1 -R c/d --tag secret-name',
  'gh release edit v1 -R c/d --target main',
  'gh release edit v1 -R c/d --discussion-category General',
  'gh pr merge 5 -R c/d --squash -A someone@work.example',
  'gh issue close 5 -R c/d --duplicate-of 4',
  'gh issue edit 5 -R c/d --attach shot.png',
]

test('in a covered checkout, a flag that may carry text is a write read as c/d: refused where a boundary covers c/d, and run where none does', async ($, on) => {
  const answer: { covers: Covers } = { covers: where(true, 'c/d') }
  const { ran } = engine(on, answer)
  for (const command of R11) {
    expect([command, aim(command)]).toEqual([command, ['c/d']])
    expect([command, await bash($, command)]).toEqual([command, expect.stringContaining('to github:c/d, which a boundary')])
  }
  answer.covers = where(true)
  for (const command of R11) expect([command, await bash($, command)]).toEqual([command, null])
  expect(ran).toEqual(R11)
})

test('in an uncovered checkout, r11 writes run as on main', async ($, on) => {
  const { ran } = engine(on, { covers: where(false, 'c/d') })
  for (const command of R11) expect([command, await bash($, command)]).toEqual([command, null])
  expect(ran).toEqual(R11)
})

/** r11's writes with no repository named. */
const R11_UNNAMED = ['gh repo edit --add-topic secretproject', 'gh release edit v1 --tag secret-name', 'gh pr merge 5 --squash -A someone@work.example']

test('in a covered checkout, a flag that may carry text with no repository named is refused as required, and in an uncovered one it runs', async ($, on) => {
  const answer: { covers: Covers } = { covers: where(true) }
  const { ran } = engine(on, answer)
  for (const command of R11_UNNAMED) expect([command, await bash($, command)]).toEqual([command, expect.stringMatching(/^github::repo::required: /)])
  answer.covers = where(false)
  for (const command of R11_UNNAMED) expect([command, await bash($, command)]).toEqual([command, null])
  expect(ran).toEqual(R11_UNNAMED)
})

test('a gh command the mod does not know is told it cannot run in a covered checkout, not to add -R', async ($, on) => {
  engine(on, { covers: where(true) })
  const refused = await bash($, 'gh workflow run ci.yml -R c/d')
  expect(refused).toMatch(/^github::repo::required: /)
  expect(refused).toContain(
    'Next: the mod does not read this gh command in a checkout a boundary covers, so run it from a checkout no boundary covers, or ask the owner.',
  )
  expect(refused).not.toContain('run it again with')
  expect(await bash($, 'gh pr comment -b x')).toContain('Next: run it again with `-R <owner>/<name>`')
})


/** r12's unknown commands whose last word is a help flag that gh takes as the value of the flag before it. */
const R12 = [
  'gh repo create someone/leak --public --source=. --push --description --help',
  'gh repo create someone/leak --public --source=. --push -d -h',
  'gh gist create secret.txt --public --desc --help',
  'gh label create secret-label -R c/d --description --help',
  'gh workflow run deploy.yml -R c/d --ref --help',
  'gh issue transfer 5 c/d --help',
  'gh pr --title x create -b --help',
  'gh -R c/d issue create -t secret -b --help',
]

test('in a covered checkout, an unknown command with a help word that is not bare group and verb words then help is refused, and in an uncovered one it runs', async ($, on) => {
  const answer: { covers: Covers } = { covers: where(true, 'c/d') }
  const { ran } = engine(on, answer)
  for (const command of R12) {
    expect([command, aim(command)]).toEqual([command, ['none']])
    expect([command, await bash($, command)]).toEqual([command, expect.stringMatching(/^github::repo::required: /)])
  }
  answer.covers = where(false, 'c/d')
  for (const command of R12) expect([command, await bash($, command)]).toEqual([command, null])
  expect(ran).toEqual(R12)
})


/** r13's gh user aliases and extensions, which gh expands into commands the mod cannot see, with and without a help word. */
const R13 = ['gh cfg --help', 'gh cfg -h', 'gh leak', 'gh leak x --help', 'gh co', 'gh myext', 'gh copilot']

test('in a covered checkout, a first word outside gh built-in commands is refused as required with or without help, and in an uncovered one it runs', async ($, on) => {
  const answer: { covers: Covers } = { covers: where(true) }
  const { ran } = engine(on, answer)
  for (const command of R13) {
    expect([command, aim(command)]).toEqual([command, ['none']])
    expect([command, await bash($, command)]).toEqual([command, expect.stringMatching(/^github::repo::required: /)])
  }
  answer.covers = where(false)
  for (const command of R13) expect([command, await bash($, command)]).toEqual([command, null])
  expect(ran).toEqual(R13)
})

/** Help calls and groups with no verb, which gh answers with help, including built-in commands. */
const HELP = [
  'gh pr --help',
  'gh workflow run --help',
  'gh pr merge 5 --help',
  'gh repo edit --help',
  'gh issue close 5 --help',
  'gh release edit v1 -h',
  'gh repo create --help',
  'gh pr',
  'gh config',
  'gh alias -h',
  'gh',
  'gh --help',
  'gh help',
  'gh pr comment 5 -b x --help',
]

test('in a covered checkout, a help call is refused as required like any command the allow-list does not read, and in an uncovered one it runs', async ($, on) => {
  const answer: { covers: Covers } = { covers: where(true) }
  const { ran } = engine(on, answer)
  for (const command of HELP) {
    expect([command, aim(command)]).toEqual([command, ['none']])
    expect([command, await bash($, command)]).toEqual([command, expect.stringMatching(/^github::repo::required: /)])
  }
  answer.covers = where(false)
  for (const command of HELP) expect([command, await bash($, command)]).toEqual([command, null])
  expect(ran).toEqual(HELP)
})

test('in a covered checkout, a read stays a read with or without help', async ($, on) => {
  const { asked, ran } = engine(on, { covers: where(true) })
  const reads = ['gh licenses', 'gh --version', 'gh pr view --help', 'gh pr view 5']
  for (const command of reads) expect([command, await bash($, command)]).toEqual([command, null])
  expect(asked).toEqual([])
  expect(ran).toEqual(reads)
})

test('an issue edit relationship flag URL names a second repository, which is checked, and a number names none', () => {
  expect(aim('gh issue edit 5 -R c/d --add-sub-issue https://github.com/e/f/issues/3')).toEqual(['c/d', 'e/f'])
  expect(aim('gh issue edit 5 -R c/d --parent 3')).toEqual(['c/d'])
  expect(aim('gh issue edit 5 -R c/d --parent https://www.github.com/e/f/issues/3')).toEqual(['c/d', 'none'])
  expect(aim('gh issue edit 5 -R c/d --add-blocked-by "$U"')).toEqual(['none'])
})

test('in a covered checkout, a relationship flag URL of a covered repository is refused, and of an uncovered one runs', async ($, on) => {
  const answer: { covers: Covers } = { covers: where(true, 'e/f') }
  const { ran } = engine(on, answer)
  const linked = 'gh issue edit 5 -R c/d --add-sub-issue https://github.com/e/f/issues/3'
  expect(await bash($, linked)).toContain('to github:e/f, which a boundary')
  expect(await bash($, 'gh issue edit 5 -R c/d --parent https://www.github.com/e/f/issues/3')).toMatch(/^github::repo::required: /)
  expect(await bash($, 'gh issue edit 5 --parent 3')).toMatch(/^github::repo::required: /)
  answer.covers = where(true, 'c/d')
  expect(await bash($, linked)).toContain('to github:c/d, which a boundary')
  expect(await bash($, 'gh issue edit 5 -R c/d --add-label bug')).toBeNull()
  answer.covers = where(true)
  expect(await bash($, linked)).toBeNull()
  answer.covers = where(false, 'c/d', 'e/f')
  expect(await bash($, linked)).toBeNull()
  expect(await bash($, 'gh issue edit 5 -R c/d --parent https://www.github.com/e/f/issues/3')).toBeNull()
  expect(ran).toEqual([
    'gh issue edit 5 -R c/d --add-label bug',
    linked,
    linked,
    'gh issue edit 5 -R c/d --parent https://www.github.com/e/f/issues/3',
  ])
})

/** r14's writes: several issues where one is a URL of another repository, --version before a word gh passes on, and relationship values with commas or text after the number. */
const R14 = [
  'gh issue edit 5 https://github.com/e/f/issues/6 -R c/d --title x',
  'gh issue edit 5 https://github.com/e/f/issues/6 -R c/d --add-sub-issue 3',
  'gh issue edit https://github.com/c/d/issues/5 https://github.com/e/f/issues/6 --title x',
  'gh issue edit https://github.com/e/f/issues/5 https://github.com/e/f/issues/6 -R c/d --title x',
  'gh issue edit 5 https://github.com/c/d/issues/6 --title x',
  'gh --version leak',
  'gh --version myext a b',
  'gh --version copilot -p x',
  'gh --version cfg --help',
  'gh issue edit 5 -R c/d --add-sub-issue https://github.com/c/d/issues/3/,https://github.com/e/f/issues/4',
  'gh issue edit 5 -R c/d --add-blocking=https://github.com/c/d/issues/3#,https://github.com/e/f/issues/4',
  'gh issue edit 5 -R c/d --add-blocked-by "https://github.com/c/d/issues/3?,https://github.com/e/f/issues/4"',
  'gh issue edit 5 -R c/d --add-sub-issue 3,4',
  'gh issue edit 5 -R c/d --parent https://github.com/e/f/issues/3/',
]

test('in a covered checkout, r14 writes are refused as required, and in an uncovered one they run', async ($, on) => {
  const answer: { covers: Covers } = { covers: where(true, 'e/f') }
  const { ran } = engine(on, answer)
  for (const command of R14) {
    expect([command, aim(command)?.includes('none')]).toEqual([command, true])
    expect([command, await bash($, command)]).toEqual([command, expect.stringMatching(/^github::repo::required: /)])
  }
  answer.covers = where(false, 'e/f')
  for (const command of R14) expect([command, await bash($, command)]).toEqual([command, null])
  expect(ran).toEqual(R14)
})

test('several issues are read when all are numbers, or all are URLs of one repository with no -R, and --version alone stays a read', async ($, on) => {
  expect(aim('gh issue edit 5 6 -R c/d --title x')).toEqual(['c/d'])
  expect(aim('gh issue edit https://github.com/e/f/issues/5 https://github.com/e/f/issues/6 --title x')).toEqual(['e/f'])
  expect(aim('gh issue edit 5 -R c/d --add-sub-issue https://github.com/e/f/issues/4')).toEqual(['c/d', 'e/f'])
  expect(aim('gh --version')).toEqual([])
  const { asked, ran } = engine(on, { covers: where(true, 'e/f') })
  expect(await bash($, 'gh --version')).toBeNull()
  expect(await bash($, 'gh issue edit 5 6 -R c/d --title x')).toBeNull()
  // The check of the checkout, unchanged from main, refuses this one as going to the checkout's repository.
  expect(await bash($, 'gh issue edit https://github.com/e/f/issues/5 https://github.com/e/f/issues/6 --title x')).toEqual(expect.any(String))
  expect(asked.filter(line => line.includes('--repo'))).toEqual(["covers in '' --action api --repo c/d"])
  expect(ran).toEqual(['gh --version', 'gh issue edit 5 6 -R c/d --title x'])
})

/** r15's writes whose relationship flag names an issue of e/f by URL, outside issue edit. */
const R15_LINKED = [
  'gh issue create -R c/d -t x -b y --blocked-by https://github.com/e/f/issues/4',
  'gh issue create -R c/d -t x -b y --blocking=https://github.com/e/f/issues/4',
  'gh issue new -R c/d -t x -b y --blocking https://github.com/e/f/issues/4',
  'gh issue close 5 -R c/d --duplicate-of https://github.com/e/f/issues/4',
  'gh issue close 5 -R c/d -r duplicate --duplicate-of=https://github.com/e/f/issues/4',
]

test('in a covered checkout, issue create and issue close relationship URLs are checked as their repository, and in an uncovered one they run', async ($, on) => {
  const answer: { covers: Covers } = { covers: where(true, 'e/f') }
  const { ran } = engine(on, answer)
  for (const command of R15_LINKED) {
    expect([command, aim(command)]).toEqual([command, ['c/d', 'e/f']])
    expect([command, await bash($, command)]).toEqual([command, expect.stringContaining('to github:e/f, which a boundary')])
  }
  answer.covers = where(true)
  for (const command of R15_LINKED) expect([command, await bash($, command)]).toEqual([command, null])
  answer.covers = where(false, 'e/f')
  for (const command of R15_LINKED) expect([command, await bash($, command)]).toEqual([command, null])
  expect(ran).toEqual([...R15_LINKED, ...R15_LINKED])
  expect(aim('gh issue create -R c/d -t x -b y --blocked-by 4')).toEqual(['c/d'])
  expect(aim('gh issue close 5 -R c/d --duplicate-of 4')).toEqual(['c/d'])
})

/** r15's writes the mod cannot read: a comma list, api paths with dot segments or `%`, and `.` or `..` as a repository name. */
const R15_UNREAD = [
  'gh issue create -R c/d -t x -b y --blocked-by 3,https://github.com/e/f/issues/4',
  'gh api -X POST repos/c/d/../../e/f/issues/1/comments -f body=x',
  'gh api repos/c/d/../../e/f/issues -f title=x',
  'gh api -X POST repos/c/d/%2e%2e/%2e%2e/e/f/issues/1/comments -f body=x',
  'gh api -X PATCH repos/c/../e/f -f description=x',
  'gh api -X POST repos/c/d/./issues/1/comments -f body=x',
  'gh pr comment 5 -R c/.. -b x',
  'gh pr comment 5 -R c/. -b x',
  'GH_REPO=c/.. gh pr comment 5 -b x',
  'gh pr comment https://github.com/c/../pull/5 -b x',
]

test('in a covered checkout, r15 writes the mod cannot read are refused as required, and in an uncovered one they run', async ($, on) => {
  const answer: { covers: Covers } = { covers: where(true, 'e/f') }
  const { ran } = engine(on, answer)
  for (const command of R15_UNREAD) {
    expect([command, aim(command)?.includes('none')]).toEqual([command, true])
    expect([command, await bash($, command)]).toEqual([command, expect.stringMatching(/^github::repo::required: /)])
  }
  answer.covers = where(false, 'e/f')
  for (const command of R15_UNREAD) expect([command, await bash($, command)]).toEqual([command, null])
  expect(ran).toEqual(R15_UNREAD)
  expect(aim('gh api -X POST repos/e/f/issues/1/comments -f body=x')).toEqual(['e/f'])
  expect(aim('gh pr comment 5 -R c/d.e -b x')).toEqual(['c/d.e'])
})

/** r16's commands that the shell reads differently from a plain chain of simple commands, each touching e/f through gh. */
const R16_SHAPES = [
  'gh issue comment 5 -R c/d -b {x,-Re/f}',
  'gh issue create -R c/d -t {t,--repo=e/f} -b y',
  'gh issue comment {5,-Re/f} -R c/d -b x',
  'gh issue comment 5 -R c/d -b x &>/dev/null -R e/f',
  'gh issue comment 5 -R c/d -b x &>>/dev/null --repo e/f',
  'set -- x -R e/f; gh issue comment 5 -R c/d -b "$@"',
  'a=(x -R e/f); gh issue comment 5 -R c/d -b "${a[@]}"',
  'cat <<\\EOF\nhi\nEOF\ngh issue comment 5 -R e/f -b x',
  'cat <<E"OF"\nhi\nEOF\ngh issue comment 5 -R e/f -b x',
  '(( x = 1 << 2 ))\ngh issue comment 5 -R e/f -b x',
  "echo $'it\\'s'; gh issue comment 5 -R e/f -b x",
  "echo $(true # it's\n); gh issue comment 5 -R e/f -b x",
  'if true; then gh issue comment 5 -R e/f -b x; fi',
  '{ gh issue comment 5 -R e/f -b x; }',
  'gh issue comment 5 -R c/d -b x<(true) -R e/f',
  'gh issue comment 5 -R c/d -b =(true) -R e/f',
  'gh api -X POST repos/c/d/issues/1/comments -f {body=x,--hostname=h}',
  'gh issue comment 5 -R c/d -b "$X"',
  'gh issue comment 5 -R c/d -b x 2>/dev/null',
  'gh issue comment 5 -R c/d -b x* ',
  'gh pr view 5 |& gh issue comment 5 -R c/d -b x',
  'gh pr view 5 & gh issue comment 5 -R c/d -b x',
  'true || gh issue comment 5 -R c/d -b x',
  'xargs gh issue comment 5 -R c/d -b < list',
  'bash -c "gh issue comment 5 -R e/f -b x"',
  'G=gh; "$G" issue comment 5 -R e/f -b x',
]

test('in a covered checkout, a gh command that is not a plain chain of simple commands is refused as required, and in an uncovered one it runs', async ($, on) => {
  const answer: { covers: Covers } = { covers: where(true, 'e/f') }
  const { ran } = engine(on, answer)
  for (const command of R16_SHAPES) {
    expect([command, aim(command)?.includes('none')]).toEqual([command, true])
    expect([command, await bash($, command)]).toEqual([command, expect.stringMatching(/^github::repo::required: .* Next: write it as /)])
  }
  answer.covers = where(false, 'e/f')
  for (const command of R16_SHAPES) expect([command, await bash($, command)]).toEqual([command, null])
  expect(ran).toEqual(R16_SHAPES)
})

test('the shape refusal suggests a plain gh command with -R or board github', async ($, on) => {
  engine(on, { covers: where(true) })
  const reason = await bash($, 'gh issue comment 5 -R c/d -b "$X"')
  expect(reason).toContain("Next: write it as one plain gh command, or a `&&`, `;` or `|` chain of plain commands")
  expect(reason).not.toContain('pipe')
  expect(reason).toContain("such as `gh issue comment 5 -R <owner>/<name> -b 'text'`")
  expect(reason).toContain('or send it with `board call github.comment`')
})

test('in a covered checkout, plain commands and plain && and ; chains are still read, and gh-pages or a word holding gh is no gh', async ($, on) => {
  const answer: { covers: Covers } = { covers: where(true, 'e/f') }
  const { ran } = engine(on, answer)
  expect(aim("gh pr create -R c/d -t x -b 'y z'")).toEqual(['c/d'])
  expect(aim('gh pr create -R c/d -t "x y" -b z')).toEqual(['c/d'])
  expect(aim('cd x && gh pr view 5')).toEqual([])
  expect(aim('cd x; gh pr view 5; gh issue comment 5 -R c/d -b x')).toEqual(['c/d'])
  expect(aim('gh issue comment 5 -R c/d \\\n  -b x')).toEqual(['c/d'])
  expect(aim('git push origin gh-pages && echo ghost high')).toEqual([])
  expect(aim('cd "$HOME/x" && gh pr view 5')).toEqual([])
  expect(aim('echo hi > out.txt\ngh pr view 5')).toEqual([])
  const plain = [
    "gh pr create -R c/d -t x -b 'y z'",
    'cd x && gh pr view 5',
    'cd x; gh pr view 5; gh issue comment 5 -R c/d -b x',
    "gh pr list -R c/d --json number --jq '.[] | .number'",
    'gh pr view 5 |\nhead',
  ]
  for (const command of plain) expect([command, await bash($, command)]).toEqual([command, null])
  expect(ran).toEqual(plain)
})

test('in a covered checkout, gh named by a path or split by a line continuation is read as gh', async ($, on) => {
  engine(on, { covers: where(true, 'e/f') })
  for (const command of ['/opt/homebrew/bin/gh issue comment 5 -R e/f -b x', 'g\\\nh issue comment 5 -R e/f -b x']) {
    expect([command, aim(command)]).toEqual([command, ['e/f']])
    expect([command, await bash($, command)]).toEqual([command, expect.stringContaining('to github:e/f, which a boundary')])
  }
})

test('a command with gh that the shell reader cannot parse is one unread write, never no writes', () => {
  expect(named("echo $'it\\'s'; gh issue comment 5 -R e/f -b x")).toEqual([
    expect.objectContaining({ cd: '', dir: '', unknown: true, shape: true }),
  ])
  expect(named("echo $'it\\'s'")).toEqual([])
})

test('in a covered checkout, a pipe joins simple commands like && and ;, so a piped read runs and a piped write is checked as usual', async ($, on) => {
  const answer: { covers: Covers } = { covers: where(true, 'e/f') }
  const { ran } = engine(on, answer)
  expect(aim('gh pr view 5 -R c/d --json body | head -5')).toEqual([])
  expect(aim("echo x | gh issue comment 5 -R e/f -F -")).toEqual(['e/f'])
  expect(await bash($, 'gh pr view 5 -R c/d --json body | head -5')).toBeNull()
  expect(await bash($, 'echo x | gh issue comment 5 -R e/f -F -')).toContain('to github:e/f, which a boundary')
  expect(await bash($, 'echo x | gh issue comment 5 -R c/d -F -')).toBeNull()
  expect(await bash($, 'gh pr view 5 || gh pr view 6')).toMatch(/^github::repo::required: /)
  expect(ran).toEqual(['gh pr view 5 -R c/d --json body | head -5', 'echo x | gh issue comment 5 -R c/d -F -'])
})

test('a cd in a pipeline does not move the commands after it', () => {
  expect(named('cd x | gh issue comment 5 -R c/d -b y')?.map(w => w.cd)).toEqual([''])
  expect(named('cd x && gh issue comment 5 -R c/d -b y')?.map(w => w.cd)).toEqual(['x'])
})

test('a refused git commit whose message mentions gh is told to use git commit -F, and the same commit from a file runs', async ($, on) => {
  const answer: { covers: Covers } = { covers: where(true) }
  const { ran } = engine(on, answer)
  const heredoc = "git commit -m \"$(cat <<'EOF'\nThe mod reads gh commands.\nEOF\n)\""
  const reason = await bash($, heredoc)
  expect(reason).toMatch(/^github::repo::required: /)
  expect(reason).toContain('write the message to a file and run `git commit -F <file>`')
  expect(reason).toContain('`gh issue comment 5 -R <owner>/<name>')
  for (const quoted of ['git commit -m "The mod reads gh commands."', 'git commit -m "uses gh in $HOME"']) {
    expect([quoted, await bash($, quoted)]).toEqual([quoted, expect.stringContaining('`git commit -F <file>`')])
  }
  for (const twin of ['git commit -F msg.txt', 'git commit -m "The mod reads commands."']) expect([twin, await bash($, twin)]).toEqual([twin, null])
  expect(ran).toEqual(['git commit -F msg.txt', 'git commit -m "The mod reads commands."'])
})

test('a refused echo gh or a here-document body is told to use --body-file, and the same text from a file runs', async ($, on) => {
  const answer: { covers: Covers } = { covers: where(true) }
  const { ran } = engine(on, answer)
  const refused = ['echo gh', "echo 'use gh'", "gh pr create -R c/d -t x --body \"$(cat <<'EOF'\nBody\nEOF\n)\""]
  for (const command of refused) {
    const reason = await bash($, command)
    expect([command, reason]).toEqual([command, expect.stringContaining('pass it with `--body-file <file>`')])
    expect(reason).toContain('`gh issue comment 5 -R <owner>/<name>')
    expect(reason).not.toContain('git commit -F')
  }
  const twins = ["echo 'use it'", 'gh pr create -R c/d -t x --body-file body.md']
  for (const twin of twins) expect([twin, await bash($, twin)]).toEqual([twin, null])
  expect(ran).toEqual(twins)
})

/** r17's commands that run gh spelled with quotes, a backslash or a brace, or inside another command's argument. */
const R17_HIDDEN = [
  '\\gh issue comment 5 -R c/d -b {x,-Re/f}',
  "'g'h issue comment 5 -R c/d -b {x,-Re/f}",
  'g""h issue comment 5 -R c/d -b {x,-Re/f}',
  'g\\h issue comment 5 -R c/d -b {x,-Re/f}',
  '{gh,} issue comment 5 -R e/f -b x',
  "git -c alias.p='!gh issue comment 5 -R e/f -b x' p",
  "echo 'gh issue comment 5 -R e/f -b x' | sh",
  "printf '%s\\n' 'gh issue comment 5 -R e/f -b x' | bash",
  "trap 'gh issue comment 5 -R e/f -b x' EXIT",
  "find . -maxdepth 0 -exec sh -c 'gh issue comment 5 -R e/f -b x' \\;",
  "env -S 'gh issue comment 5 -R e/f -b x'",
  "caffeinate -i sh -c 'gh issue comment 5 -R e/f -b x'",
  "deadband run --label x -- sh -c 'gh issue comment 5 -R e/f -b x'",
  "stdbuf -o0 bash -c 'gh issue comment 5 -R e/f -b x'",
  "nice -n 5 sh -c 'gh issue comment 5 -R e/f -b x'",
  'python3 -c \'import os; os.system("gh issue comment 5 -R e/f -b x")\'',
  "awk 'BEGIN{system(\"gh issue comment 5 -R e/f -b x\")}'",
  "git -c core.pager='sh -c \"gh issue comment 5 -R e/f -b x\"' log -1",
  'echo "gh issue comment 5 -R e/f -b $X" | sh',
  "GH_PAGER='sh -c \"gh issue comment 5 -R e/f -b x\"' gh pr view 5",
  '/opt/homebrew/bin/g[h] issue comment 5 -R e/f -b x',
  'cd ~/x && gh issue comment 5 -R c/d -b {x,-Re/f}',
  'cd ~/x && gh issue comment 5 -R c/d -b x',
  'cd "$D" && gh issue comment 5 -R c/d -b x',
]

test('in a covered checkout, gh anywhere but at the head of a plain gh command, or after a cd the mod cannot read, is refused as required, and in an uncovered one it runs', async ($, on) => {
  const answer: { covers: Covers } = { covers: where(true, 'e/f') }
  const { ran } = engine(on, answer)
  for (const command of R17_HIDDEN) {
    expect([command, aim(command)?.includes('none')]).toEqual([command, true])
    expect([command, await bash($, command)]).toEqual([command, expect.stringMatching(/^github::repo::required: /)])
  }
  answer.covers = where(false)
  for (const command of R17_HIDDEN) expect([command, await bash($, command)]).toEqual([command, null])
  expect(ran).toEqual(R17_HIDDEN)
})

test('in a covered checkout, a cd the mod reads still moves the write, a read after an unread cd runs, and gh as a plain head is still read', async ($, on) => {
  const answer: { covers: Covers } = { covers: where(true, 'e/f') }
  const { ran } = engine(on, answer)
  expect(named('cd x && gh issue comment 5 -R c/d -b x')).toEqual([expect.objectContaining({ cd: 'x', dir: 'x', repo: 'c/d' })])
  expect(aim('cd ~/x && gh pr view 5')).toEqual([])
  expect(aim('gh issue comment 5 -R c/d -b x')).toEqual(['c/d'])
  expect(aim('ls *.md && gh pr view 5')).toEqual([])
  const plain = ['cd x && gh issue comment 5 -R c/d -b x', 'cd ~/x && gh pr view 5', 'ls *.md']
  for (const command of plain) expect([command, await bash($, command)]).toEqual([command, null])
  expect(ran).toEqual(plain)
})

test('a pipe or && may end a line before its next command, and one with no command on either side leaves gh unread', () => {
  expect(aim('gh pr view 5 &&\ngh issue comment 5 -R c/d -b x')).toEqual(['c/d'])
  expect(aim('gh pr view 5 |\n\nhead')).toEqual([])
  for (const command of ['gh pr view 5 && && gh pr view 6', 'gh pr view 5 |', '| gh pr view 5', 'gh pr view 5 &&\n; head', 'gh pr view 5 | && head']) {
    expect([command, aim(command)]).toEqual([command, ['none']])
  }
})

/** Covers that cannot enter /nope, and otherwise answers as `where` does. */
const nope =
  (checkout: boolean, ...repos: string[]): Covers =>
  asked =>
    asked.dir === '/nope' || asked.dir.startsWith('/nope/') ? 'unentered' : where(checkout, ...repos)(asked)

/** r18's writes after a cd whose target the mod cannot confirm. */
const R18_CD = [
  'cd /nope; gh issue comment 5 -R e/f -b x',
  'cd /nope\ngh issue comment 5 -R e/f -b x',
  'cd /nope; gh issue comment 5 -R c/d -b {x,-Re/f}',
  'cd /nope && cd x; gh issue comment 5 -R c/d -b x',
  'cd /tmp && cd - && gh issue comment 5 -R e/f -b x',
  'cd -P /tmp && gh issue comment 5 -R c/d -b x',
  'cd && gh issue comment 5 -R c/d -b x',
]

test('in a covered checkout, a gh write after a cd the mod cannot confirm is refused as required, and in an uncovered one it runs', async ($, on) => {
  const answer: { covers: Covers } = { covers: nope(true, 'e/f') }
  const { ran } = engine(on, answer)
  for (const command of R18_CD) {
    expect([command, await bash($, command)]).toEqual([command, expect.stringMatching(/^github::repo::required: /)])
  }
  expect(await bash($, 'cd /nope; gh issue comment 5 -R c/d -b x')).toContain('a cd the mod cannot confirm')
  answer.covers = nope(false, 'e/f')
  const uncovered = R18_CD.filter(command => !command.includes('-R e/f'))
  for (const command of uncovered) expect([command, await bash($, command)]).toEqual([command, null])
  expect(ran).toEqual(uncovered)
})

test('in a covered checkout, a cd the mod can enter still moves the write, and a read after a cd it cannot confirm runs', async ($, on) => {
  const answer: { covers: Covers } = { covers: nope(true, 'e/f') }
  const { ran, asked } = engine(on, answer)
  const twins = ['cd /tmp && gh issue comment 5 -R c/d -b x', 'cd /nope; gh pr view 5', 'cd - && gh pr view 5']
  for (const command of twins) expect([command, await bash($, command)]).toEqual([command, null])
  expect(asked).toContain("covers in '/tmp' --action comment --repo c/d")
  expect(await bash($, 'cd /tmp && gh issue comment 5 -R e/f -b x')).toContain('to github:e/f, which a boundary')
  expect(ran).toEqual(twins)
})

test('in a covered checkout, a gh read may end with 2>/dev/null or 2>&1, and any other redirection, or one on a write, is refused as required', async ($, on) => {
  const answer: { covers: Covers } = { covers: where(true, 'e/f') }
  const { ran } = engine(on, answer)
  const admitted = [
    'gh pr view 5 -R c/d 2>/dev/null',
    'gh pr view 5 -R c/d 2>&1',
    'gh pr view 5 -R c/d 2>&1 | head',
    'gh pr checks 5 -R c/d 2>/dev/null 2>&1',
    'gh run list 2>/dev/null && gh pr view 5',
    'gh pr view 5 -R c/d 2> /dev/null',
  ]
  for (const command of admitted) {
    expect([command, aim(command)]).toEqual([command, []])
    expect([command, await bash($, command)]).toEqual([command, null])
  }
  const refused = [
    'gh pr view 5 -R c/d >/tmp/x',
    'gh pr view 5 -R c/d 2>/tmp/x',
    'gh pr view 5 2>&1 -R c/d',
    'gh pr view 5 -R c/d 1>/dev/null',
    'gh pr view 5 -R c/d &>/dev/null',
    'gh issue comment 5 -R c/d -b x 2>/dev/null',
    'gh pr view 5 -R c/d 2>/dev/null <in',
  ]
  for (const command of refused) {
    expect([command, aim(command)]).toEqual([command, ['none']])
    expect([command, await bash($, command)]).toEqual([command, expect.stringMatching(/^github::repo::required: /)])
  }
  answer.covers = where(false, 'e/f')
  for (const command of refused) expect([command, await bash($, command)]).toEqual([command, null])
  expect(ran).toEqual([...admitted, ...refused])
})
