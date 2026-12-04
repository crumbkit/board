import { expect, test } from 'claude-code/testing'
import type { On } from 'claude-code'
import type { Engine } from 'claude-code/testing'

import { BOARD_COMMAND, writes } from '../hooks/command'

// These prove which Bash calls the mod refuses and what the refusal says,
// with board stood in by a process.run hook. They do not run board: the
// Python tests prove what github.covers answers, by the rules the github
// actions, the pre-push hook and the boundary plugin share.

const TO = 'github:octo/widgets'

/** What github.covers answers: the destination it names as covered, null for none, or 'fails'. */
type Covers = (asked: { dir: string; flags: string[] }) => string | null | 'fails'

/** Stands in for board and the Bash tool beneath the mod, and keeps what ran. */
function engine(on: On, answer: { covers: Covers }) {
  const asked: string[] = []
  const ran: string[] = []
  on('process.run', (_, e) => {
    const [dir = '', ...flags] = e.argv.slice(4)
    asked.push(`covers in '${dir}' ${flags.join(' ')}`)
    const to = answer.covers({ dir, flags })
    const covered = to === null || to === 'fails' ? [] : [{ to, boundaries: ['/boundaries/octo'] }]
    const stdout = to === 'fails' ? '' : JSON.stringify({ data: { output: { covered } } })
    return { value: { exitCode: to === 'fails' ? 1 : 0, stdout, stderr: '', isStdoutTruncated: false, isStderrTruncated: false } }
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
  expect(asked).toEqual(["covers in '' --action pr-create --repo octo/widgets"])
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
  engine(on, { covers: always })
  const command = `gh pr create -R octo/widgets --base main --title "Add a gear" --body "$(cat <<'EOF'\nDon't break it.\ngit push\nEOF\n)"`
  expect(await bash($, command)).toContain(
    `Next: run \`board call github.pr-create --title "Add a gear" --body "$(cat <<'EOF'\nDon't break it.\ngit push\nEOF\n)" --base main\`.`,
  )
})

test('each gh write names its matching action, number, repository and text', () => {
  const next = (command: string) => writes(command)?.map(w => w.next)
  expect(next('gh pr edit 12 --title New')).toEqual(['board call github.pr-edit --number 12 --repo <owner>/<name> --title New'])
  expect(next('gh pr edit --remove-milestone 12 --title New')).toEqual([
    'board call github.pr-edit --number 12 --repo <owner>/<name> --title New',
  ])
  expect(next('gh pr edit 12 -R octo/gadgets --title New')).toEqual(['board call github.pr-edit --number 12 --repo octo/gadgets --title New'])
  expect(next('gh pr comment https://github.com/octo/widgets/pull/7 -b "Looks right"')).toEqual([
    'board call github.comment --number 7 --repo octo/widgets --body "Looks right"',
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

test('a pr edit or comment by bare number is refused as required where a boundary covers the checkout, and runs where none does', async ($, on) => {
  const answer: { covers: Covers } = { covers: always }
  const { asked, ran } = engine(on, answer)
  expect(await bash($, 'gh pr edit 12 --title New')).toBe(
    'github::repo::required: This gh command sends content that github.pr-edit sends to GitHub, but the mod cannot read which ' +
      'repository, so it cannot check whether a boundary covers it. It reads `-R <owner>/<name>` or `--repo <owner>/<name>`, a ' +
      '`https://github.com/<owner>/<name>/pull/<n>` or `/issues/<n>` URL, a fixed `GH_REPO=<owner>/<name>` before gh, or a ' +
      '`gh api repos/<owner>/<name>/...` path, or `repos/{owner}/{repo}/...` with a fixed `GH_REPO=` before gh, in one place ' +
      'and with no GH_HOST. Next: run it again naming its repository one ' +
      'of those ways, or run `board call github.pr-edit --number 12 --repo <owner>/<name> --title New`.',
  )
  expect(await bash($, 'gh issue comment 3 -b hi')).toMatch(/^github::repo::required: /)
  expect(asked).toEqual(["covers in '' --action pr-edit", "covers in '' --action comment"])
  answer.covers = () => null
  expect(await bash($, 'gh pr edit 12 --title New')).toBeNull()
  answer.covers = () => 'fails'
  expect(await bash($, 'gh issue comment 3 -b hi')).toBeNull()
  expect(ran).toEqual(['gh pr edit 12 --title New', 'gh issue comment 3 -b hi'])
})

test('a builder prompt with a bare-number pr edit in a covered checkout is advised that it is required, and in an uncovered one is not advised', async ($, on) => {
  const answer: { covers: Covers } = { covers: always }
  engine(on, answer)
  expect(await agent($, 'Then run `gh pr edit 12 --title New`.')).toEqual([expect.stringMatching(/^github::repo::required: /)])
  expect(await agent($, 'Then run `gh pr edit 12 -R octo/widgets --title New`.')).toEqual([
    expect.stringMatching(/^github::brief::covered: .*`board call github\.pr-edit --number 12 --repo octo\/widgets --title New`/),
  ])
  answer.covers = () => null
  expect(await agent($, 'Then run `gh pr edit 12 --title New`.')).toBeUndefined()
})

test('a pull request or issue named by URL of another repository is checked and sent there, and one of origin too', async ($, on) => {
  const { asked } = engine(on, { covers: ({ flags }) => (flags.includes('octo/gadgets') ? 'github:octo/gadgets' : TO) })
  expect(writes('gh pr edit https://github.com/octo/gadgets/pull/12 --title X')?.map(w => w.repo)).toEqual(['octo/gadgets'])
  expect(await bash($, 'gh pr edit https://github.com/octo/gadgets/pull/12 --title X')).toContain(
    'to github:octo/gadgets, which a boundary in the personal board covers. Content for it goes through Board, which has the ' +
      'boundary check it first. Next: run `board call github.pr-edit --number 12 --repo octo/gadgets --title X`.',
  )
  expect(await bash($, 'gh issue comment https://github.com/octo/gadgets/issues/3/ -b hi')).toContain(
    'Next: run `board call github.comment --number 3 --repo octo/gadgets --body hi`.',
  )
  expect(await bash($, 'gh pr comment https://github.com/octo/widgets/pull/7 -b hi')).toContain(
    'Next: run `board call github.comment --number 7 --repo octo/widgets --body hi`.',
  )
  expect(asked).toEqual([
    "covers in '' --action pr-edit --repo octo/gadgets",
    "covers in '' --action comment --repo octo/gadgets",
    "covers in '' --action comment --repo octo/widgets",
  ])
})

test('gh api names the repository its path names, whether origin or another', async ($, on) => {
  const { asked } = engine(on, { covers: ({ flags }) => (flags.includes('octo/gadgets') ? 'github:octo/gadgets' : TO) })
  expect(await bash($, 'gh api -X PATCH repos/octo/gadgets/pulls/3 -f title=x')).toContain(
    'Next: run `board call github.pr-edit --number 3 --repo octo/gadgets --title <title>`.',
  )
  expect(await bash($, 'gh api repos/octo/widgets/issues/4/comments -f body=hi')).toContain(
    'Next: run `board call github.comment --number 4 --repo octo/widgets --body <body>`.',
  )
  expect(asked).toEqual(["covers in '' --action pr-edit --repo octo/gadgets", "covers in '' --action comment --repo octo/widgets"])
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
  expect(asked).toEqual(["covers in '' --action api --repo octo/widgets", "covers in '' --action api --repo someone/else"])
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

/** Each form of the allow-list, as a pr edit, comment or gh api write of a/b#5. */
const ALLOWED = [
  'gh pr edit 5 -R a/b --body x',
  'gh pr edit 5 --repo a/b --body x',
  'gh pr comment https://github.com/a/b/pull/5 -b x',
  'gh issue comment https://github.com/a/b/issues/5 -b x',
  'GH_REPO=a/b gh pr edit 5 --body x',
  'gh api -X PATCH repos/a/b/pulls/5 -f title=x',
  "GH_REPO=a/b gh api -X PATCH 'repos/{owner}/{repo}/pulls/5' -f title=x",
]

test('each allow-list form is checked as a/b, refused where a boundary covers a/b as on main, and runs where none does', async ($, on) => {
  const answer: { covers: Covers } = { covers: ({ flags }) => (flags.includes('a/b') ? 'github:a/b' : null) }
  const { asked, ran } = engine(on, answer)
  for (const command of ALLOWED) {
    expect(writes(command)?.map(w => w.repo)).toEqual(['a/b'])
    expect(await bash($, command)).toContain('to github:a/b, which a boundary in the personal board covers.')
  }
  expect(asked.every(line => line.endsWith('--repo a/b'))).toBe(true)
  expect(ran).toEqual([])
  answer.covers = () => null
  for (const command of ALLOWED) expect(await bash($, command)).toBeNull()
  expect(ran).toEqual(ALLOWED)
})

/** Near misses of the allow-list: each names a repository in a form the mod does not read, including r7's GH_HOST and userinfo forms. */
const NEAR = [
  'gh pr edit 5 -R=a/b --body x',
  'gh pr edit 5 -R git@github.com:a/b.git --body x',
  'gh pr edit 5 -R github.com/a/b --body x',
  "gh pr edit 5 -R '' --body x",
  'gh pr edit 5 -R "$R" --body x',
  'gh pr edit 5 -R a/b --repo c/d --body x',
  'gh pr comment HTTPS://github.com/a/b/pull/5 -b x',
  'gh pr comment https://www.github.com/a/b/pull/5 -b x',
  'gh pr comment https://github.com:443/a/b/pull/5 -b x',
  'gh pr comment https://x@github.com/a/b/pull/5 -b x',
  'gh issue comment https://user@www.github.com/a/b/issues/5 -b x',
  'gh pr comment "$PR_URL" -b x',
  'gh pr comment https://github.com/a/b/pull/5 -R a/b -b x',
  'GH_REPO=git@github.com:a/b.git gh pr edit 5 --body x',
  'GH_REPO= gh pr edit 5 --body x',
  'GH_REPO="$R" gh pr edit 5 --body x',
  'GH_REPO=a/b gh pr edit 5 -R a/b --body x',
  'export GH_REPO=a/b && gh pr edit 5 -R a/b --body x',
  'GH_HOST=github.com gh pr edit 5 -R a/b --body x',
  'GH_HOST=ghe.example.com gh pr comment https://github.com/a/b/pull/5 -b x',
  'GH_HOST=ghe.example.com gh pr edit 5 -R github.com/a/b --body x',
  'GH_HOST=ghe.example.com gh api --hostname github.com -X PATCH repos/a/b/pulls/5 -f title=x',
  'GH_HOST=ghe.example.com gh pr merge https://github.com/a/b/pull/5 -b done',
  'gh api --hostname github.com -X PATCH repos/a/b/pulls/5 -f title=x',
  "gh api -X PATCH 'repos/{owner}/b/pulls/5' -f title=x",
  "gh api -X PATCH 'repos/a/b$(id)/pulls/5' -f title=x",
]

test('each near miss of the allow-list is refused as required, unasked, whether or not a boundary covers a/b', async ($, on) => {
  const answer: { covers: Covers } = { covers: () => 'github:a/b' }
  const { asked, ran } = engine(on, answer)
  for (const command of NEAR) expect([command, await bash($, command)]).toEqual([command, expect.stringMatching(/^github::repo::required: /)])
  answer.covers = () => null
  for (const command of NEAR) expect([command, await bash($, command)]).toEqual([command, expect.stringMatching(/^github::repo::required: /)])
  expect(asked).toEqual([])
  expect(ran).toEqual([])
})

test('the r7 GH_HOST forms without GH_HOST are refused only where a boundary covers a/b, or still as required for a form outside the list', async ($, on) => {
  const { ran } = engine(on, { covers: () => null })
  expect(await bash($, 'gh pr comment https://github.com/a/b/pull/5 -b x')).toBeNull()
  expect(await bash($, 'gh pr merge https://github.com/a/b/pull/5 -b done')).toBeNull()
  expect(await bash($, 'gh pr edit 5 -R github.com/a/b --body x')).toMatch(/^github::repo::required: /)
  expect(await bash($, 'gh api --hostname github.com -X PATCH repos/a/b/pulls/5 -f title=x')).toMatch(/^github::repo::required: /)
  expect(ran).toEqual(['gh pr comment https://github.com/a/b/pull/5 -b x', 'gh pr merge https://github.com/a/b/pull/5 -b done'])
})

test('a pull request URL with a path after its number gives the number and the repository', () => {
  expect(writes('gh pr edit https://github.com/a/b/pull/12/files --title X')?.map(w => [w.repo, w.next])).toEqual([
    ['a/b', 'board call github.pr-edit --number 12 --repo a/b --title X'],
  ])
})

/** gh writes that name no repository, which gh sends to one the checkout or GH_HOST decides. */
const UNNAMED = [
  'gh pr edit 5 --body x',
  'gh issue comment 3 -b hi',
  'gh pr create -t T -b B',
  'gh release create v1 --notes x',
  'gh pr merge 3 -b done',
  "gh api -X PATCH 'repos/{owner}/{repo}/pulls/5' -f title=x",
  'GH_HOST=ghe.example.com gh pr edit 5 --body x',
]

test('a gh write that names no repository is refused as required where a boundary covers the checkout, and runs where none does or board fails', async ($, on) => {
  const answer: { covers: Covers } = { covers: always }
  const { asked, ran } = engine(on, answer)
  for (const command of UNNAMED) expect([command, await bash($, command)]).toEqual([command, expect.stringMatching(/^github::repo::required: /)])
  expect(asked.every(line => !line.includes('--repo'))).toBe(true)
  expect(asked).toHaveLength(UNNAMED.length)
  answer.covers = () => null
  for (const command of UNNAMED) expect(await bash($, command)).toBeNull()
  answer.covers = () => 'fails'
  for (const command of UNNAMED) expect(await bash($, command)).toBeNull()
  expect(ran).toEqual([...UNNAMED, ...UNNAMED])
})

test('a gh write that names no repository after a cd the shell expands runs, and the same write in place is checked', async ($, on) => {
  const { ran } = engine(on, { covers: always })
  expect(await bash($, 'cd "$TARGET" && gh pr edit 5 --body x')).toBeNull()
  expect(ran).toEqual(['cd "$TARGET" && gh pr edit 5 --body x'])
  expect(await bash($, 'gh pr edit 5 --body x')).toMatch(/^github::repo::required: /)
})

/** The repository each write `command` makes is checked against, or 'unnamed' or 'unread'. */
const aim = (command: string) => writes(command)?.map(w => w.repo ?? (w.unnamed ? 'unnamed' : w.unread ? 'unread' : 'none'))

test('a word after -- is a positional argument, so a URL there is a second place, and the same command without it is read', () => {
  expect(aim('gh pr comment -R a/b -b x -- https://github.com/c/d/pull/5')).toEqual(['unread'])
  expect(aim('gh pr comment -R a/b -b x')).toEqual(['a/b'])
  expect(aim('gh issue edit -R a/b --remove-type https://github.com/c/d/issues/6 -b x')).toEqual(['unread'])
  expect(aim('gh issue edit -R a/b --remove-type 6 -b x')).toEqual(['a/b'])
  expect(aim('gh api -X POST -- repos/c/d/issues/5/comments')).toEqual(['c/d'])
  expect(aim('gh api -X POST -f body=x -- repos/c/d/issues/5/comments')).toEqual(['c/d'])
  expect(aim('gh api -X POST -f body=x repos/c/d/issues/5/comments')).toEqual(['c/d'])
})

test('a flag the mod does not know that takes a URL or an expanded word names no repository, and one that takes a plain word does not hide -R', () => {
  expect(aim('gh pr comment -R a/b --frobnicate https://github.com/c/d/pull/5 -b x')).toEqual(['unnamed'])
  expect(aim('gh pr comment 5 -R a/b --frobnicate "$X" -b x')).toEqual(['unnamed'])
  expect(aim('gh pr comment 5 -R a/b --frobnicate on -b x')).toEqual(['a/b'])
})

/** gh api writes whose path is not a literal repos/<owner>/<name>/..., and graphql calls that may write. */
const API_UNNAMED = [
  'gh api -X POST https://api.github.com/repos/c/d/issues/5/comments -f body=x',
  'gh api -X POST repositories/12345/issues/5/comments -f body=x',
  'gh api -X POST "$P" -f body=x',
  'gh api -X POST repos/$(echo c/d)/issues/5/comments -f body=x',
  'gh api -X POST user/repos -f name=x',
  'gh api graphql -f query=\'mutation { addComment(input: {subjectId: "x", body: "y"}) { clientMutationId } }\'',
  'gh api /graphql -f query=\'mutation { x }\'',
  'gh api graphql -F query=@mutation.graphql',
  'gh api graphql -f query="$Q"',
  'gh api graphql --input query.json',
]

test('a gh api write off a literal repos path, or a graphql call that may write, is refused as required under a boundary and runs elsewhere', async ($, on) => {
  const answer: { covers: Covers } = { covers: always }
  const { asked, ran } = engine(on, answer)
  for (const command of API_UNNAMED) expect([command, await bash($, command)]).toEqual([command, expect.stringMatching(/^github::repo::required: /)])
  expect(asked).toHaveLength(API_UNNAMED.length)
  expect(asked.every(line => line === "covers in '' --action api")).toBe(true)
  answer.covers = () => null
  for (const command of API_UNNAMED) expect(await bash($, command)).toBeNull()
  expect(ran).toEqual(API_UNNAMED)
})

test('a graphql query with no mutation, and a write to a literal repos path, are not refused as required even under a boundary', async ($, on) => {
  const { asked, ran } = engine(on, { covers: ({ flags }) => (flags.includes('c/d') ? null : TO) })
  expect(await bash($, "gh api graphql -f query='query { viewer { login } }'")).toBeNull()
  expect(await bash($, 'gh api -X POST repos/c/d/issues/5/comments -f body=x')).toBeNull()
  expect(asked).toEqual(["covers in '' --action comment --repo c/d"])
  expect(ran).toHaveLength(2)
})

test('gh repo edit naming no repository is told to use GH_REPO, which it reads, and with GH_REPO it is checked as that repository', async ($, on) => {
  const { asked } = engine(on, { covers: ({ flags }) => (flags.includes('a/b') ? null : TO) })
  const refused = await bash($, 'gh repo edit -d x')
  expect(refused).toMatch(/^github::repo::required: /)
  expect(refused).toContain('Next: run it again with `GH_REPO=<owner>/<name>` before gh, since gh repo edit takes no -R.')
  expect(await bash($, 'GH_REPO=a/b gh repo edit -d x')).toBeNull()
  expect(asked).toEqual(["covers in '' --action api", "covers in '' --action api --repo a/b"])
})
