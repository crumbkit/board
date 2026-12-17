import { expect, mock, test } from 'claude-code/testing'
import type { On } from 'claude-code'

import { repository } from '../hooks/boards'
import { pullRequest } from '../hooks/register'
import { opensPullRequest } from '../hooks/shell'

// These prove which `board put` and `gh` commands the hooks run, what records
// they hand `board`, and what the agent and the person are told. `board`, `gh`
// and `git` are stood in by a process.run hook, so the records are not checked
// against the shipped schemas here; tests/test_schema.py does that for the
// `written_by` field.

const NOW = Date.UTC(2026, 9, 25, 9, 30, 0)
const URL = 'https://github.com/acme/widgets/pull/42'

type Put = { argv: readonly string[]; record: Record<string, unknown> | undefined }

/** The boards and clones a test's machine holds. */
type World = {
  /** Where the session runs. */
  cwd: string
  /** Each board's root, with the clone of each of its own mounts, or null when that clone is missing. */
  boards: Record<string, Record<string, string | null>>
  /** Each clone's origin. */
  origins: Record<string, string>
  /** What Board's config.json holds, as text. */
  known: string
  /** A board whose mounts `board query` cannot read. */
  broken?: string
  /** When `gh` says the pull request was created. */
  created: string
  /** A `git`, `board query` or `gh` call that never answers until its time limit kills it. */
  hangs?: (argv: readonly string[]) => boolean
}

const WORLD: World = {
  cwd: '/work',
  boards: { '/work': { 'repos/widgets.json': '/src/widgets' } },
  origins: { '/src/widgets': 'git@github.com:Acme/Widgets.git' },
  known: '{}',
  created: '2026-10-25T09:30:02Z',
}

/** Stands in for `board`, `gh` and `git`: each `board put` answers `answer(path)`, and `gh pr view` prints a title. */
function host(
  on: On,
  answer: (path: string) => { exitCode: number; stdout: string } = () => ({ exitCode: 0, stdout: '{}' }),
  env: Record<string, string> = { CLAUDE_CODE_HOST_SESSION_ID: 'local_cd34' },
  changes: Partial<World> = {},
) {
  const world = { ...WORLD, ...changes }
  const puts: Put[] = []
  const logs: { text: string; to: string }[] = []
  const statuses: (string | undefined)[] = []
  const whole = { stderr: '', isStdoutTruncated: false, isStderrTruncated: false }
  const printed = (stdout: string | undefined) => ({ value: { exitCode: stdout === undefined ? 1 : 0, stdout: stdout ?? '', ...whole } })
  /** The board or clone holding `dir`, as git finds it. */
  const top = (dir: string) =>
    [...Object.keys(world.boards), ...Object.keys(world.origins)].filter(root => `${dir}/`.startsWith(`${root}/`)).sort((a, b) => b.length - a.length)[0]
  const limits: (number | undefined)[] = []
  on('process.run', (_, e) => {
    const { argv } = e
    if (argv[0] !== 'board' || argv.includes('query')) limits.push(e.init?.timeoutMs)
    if (world.hangs?.(argv)) {
      // The engine kills a call at its limit and rejects; with none it waits.
      const limit = e.init?.timeoutMs
      if (limit === undefined) return new Promise<never>(() => {})
      throw new Error(`${argv.join(' ')} timed out after ${limit} ms`)
    }
    if (argv[0] === 'gh') return printed(JSON.stringify({ title: 'Widgets ship in blue', createdAt: world.created }))
    if (argv[0] === 'git') return printed(argv[3] === 'remote' ? world.origins[argv[2]!] : top(argv[2]!))
    if (argv.includes('query')) {
      const board = argv[2]!
      const mounts = Object.entries(world.boards[board]!).filter(([, clone]) => clone !== null)
      return printed(board === world.broken ? undefined : JSON.stringify({ data: mounts.map(([path]) => [path]) }))
    }
    const stdin = e.init?.stdin
    puts.push({ argv, record: stdin === undefined ? undefined : JSON.parse(stdin) })
    const path = argv[argv.indexOf('put') + 1] ?? ''
    return { value: { ...answer(path), ...whole } }
  })
  on('fs.exists', (_, e) => ({ value: e.path === '/home/ana/.config/board/config.json' || Object.keys(world.boards).some(root => e.path === `${root}/.board/board.json`) }))
  on('fs.read', (_, e) => {
    if (e.path.endsWith('/config.json')) return { value: world.known }
    const [root, mounts] = Object.entries(world.boards).filter(([dir]) => e.path.startsWith(`${dir}/`)).sort(([a], [b]) => b.length - a.length)[0]!
    return { value: JSON.stringify({ $type: 'board/mount/v1', repo: mounts[e.path.slice(root.length + 1)] }) }
  })
  on('session.cwd', () => ({ value: world.cwd }))
  on('ui.log', (_, e) => {
    logs.push({ text: e.text, to: e.to })
    return { value: undefined }
  })
  on('ui.status', (_, e) => {
    statuses.push(e.text)
    return { value: undefined }
  })
  on('session.id', () => ({ value: 'session-1' }))
  mock.env(on, { HOME: '/home/ana', ...env })
  const session = mock.session(on)
  const appended = () => session.appended().map(row => row.message.content)
  /** Starts over on a machine that differs in `next`, with nothing written or logged. */
  const move = (next: Partial<World>) => {
    Object.assign(world, next)
    puts.length = logs.length = limits.length = 0
  }
  return { puts, logs, statuses, appended, move, limits }
}

/** What a Bash call that printed `stdout` answers. */
const bash = (on: On, stdout: string) => on('tool.call', () => ({ result: { stdout, stderr: '', interrupted: false } }))

/** The board each put went to. */
const written = (puts: Put[]) => puts.map(({ argv }) => argv[argv.indexOf('-C') + 1])

test('a subagent that stops is recorded as a run by Claude Code in its session, with its duration', async ($, on) => {
  const clock = mock.clock(on, { now: NOW })
  const { puts, logs, statuses } = host(on)
  on('classic.SubagentStart', () => ({}))
  on('classic.SubagentStop', () => ({}))

  await $.classic.SubagentStart({ agent_id: 'a1b2', agent_type: 'Explore' })
  await clock.advance(90_000)
  await $.classic.SubagentStop({
    agent_id: 'a1b2',
    agent_type: 'Explore',
    agent_transcript_path: '/t',
    stop_hook_active: false,
    last_assistant_message: 'Searched the crates.\n\nThe parser lives in src/parse.rs.\n',
  })

  expect(puts.map(p => p.argv)).toEqual([
    ['board', '--json', 'put', '/suites/claude-code', '--expect', 'none'],
    ['board', '--json', 'put', '/suites/claude-code/runs/20261025T093000Z-a1b2'],
  ])
  expect(puts[0]?.record?.$type).toBe('runs/suite/v1')
  expect(puts[1]?.record).toEqual({
    $type: 'runs/run/v1',
    suite: '/suites/claude-code',
    by: { program: 'claude-code', session: 'local_cd34', agent: 'Explore' },
    started: '2026-10-25T09:30:00Z',
    finished: '2026-10-25T09:31:30Z',
    scope: 'full',
    results: [],
    measures: { duration_s: 90 },
    written_by: 'runs/subagent-stop',
  })
  expect(logs).toEqual([{ text: 'board: recorded the Explore subagent as /suites/claude-code/runs/20261025T093000Z-a1b2', to: 'transcript' }])
  expect(statuses).toEqual(['board: 1 record this session'])
})

test('a subagent that a stop hook keeps running is not recorded until it stops', async ($, on) => {
  mock.clock(on, { now: NOW })
  const { puts } = host(on)
  on('classic.SubagentStop', () => ({ block: 'Run the tests first.' }))
  await $.classic.SubagentStop({ agent_id: 'a1', agent_type: 'Explore', agent_transcript_path: '/t', stop_hook_active: false })
  expect(puts).toEqual([])
})

test('a completed task is recorded under the configured board and suite, with no session outside the desktop app', { options: { board: '/boards/work', suite: '/suites/agents' } }, async ($, on) => {
  const clock = mock.clock(on, { now: NOW })
  const { puts } = host(on, undefined, {})
  on('classic.TaskCreated', () => ({}))
  on('classic.TaskCompleted', () => ({}))
  await $.classic.TaskCreated({ task_id: '7', task_subject: 'Write the parser' })
  await clock.advance(5_000)
  await $.classic.TaskCompleted({ task_id: '7', task_subject: 'Write the parser', teammate_name: 'builder' })
  expect(puts[1]?.argv).toEqual(['board', '-C', '/boards/work', '--json', 'put', '/suites/agents/runs/20261025T093000Z-7'])
  expect(puts[1]?.record).toMatchObject({
    by: { program: 'claude-code', agent: 'builder' },
    measures: { duration_s: 5 },
    written_by: 'runs/task-completed',
  })
})

// What a subagent or a task says can name a repository that the session's board
// does not mount, so a run holds none of it.
const PLUMS = 'https://github.com/acme/plums/pull/7'
const runOf = (puts: Put[]) => puts.find(({ record }) => record?.$type === 'runs/run/v1')?.record

test('the run of a subagent holds nothing of its last line', async ($, on) => {
  mock.clock(on, { now: NOW })
  const { puts } = host(on)
  on('classic.SubagentStop', () => ({}))
  await $.classic.SubagentStop({
    agent_id: 'a1',
    agent_type: 'Explore',
    agent_transcript_path: '/t',
    stop_hook_active: false,
    last_assistant_message: `Done.\nOpened ${PLUMS} for acme/quinces`,
  })
  expect(runOf(puts)?.written_by).toBe('runs/subagent-stop')
  expect(runOf(puts)).not.toHaveProperty('summary')
  expect(JSON.stringify(puts)).not.toContain(PLUMS)
  expect(JSON.stringify(puts)).not.toContain('quinces')
})

test('the run of a task holds nothing of its subject', async ($, on) => {
  mock.clock(on, { now: NOW })
  const { puts } = host(on)
  on('classic.TaskCompleted', () => ({}))
  await $.classic.TaskCompleted({ task_id: '7', task_subject: `Review ${PLUMS} for acme/quinces` })
  expect(runOf(puts)?.written_by).toBe('runs/task-completed')
  expect(runOf(puts)).not.toHaveProperty('summary')
  expect(JSON.stringify(puts)).not.toContain(PLUMS)
  expect(JSON.stringify(puts)).not.toContain('quinces')
})

test('outside the desktop app a decision stub keeps the session id as its agent', async ($, on) => {
  mock.clock(on, { now: NOW })
  const { puts } = host(on, undefined, {})
  on('tool.call', () => ({ result: { stdout: `Creating pull request\n${URL}\n`, stderr: '', interrupted: false } }))
  await $.tool.call({ tool: 'Bash', command: 'gh pr create --fill' })
  expect(puts[0]?.record?.by).toEqual({ program: 'claude-code', agent: 'session-1' })
})

test('gh pr create writes a decision stub and asks the agent for its why and alternatives', async ($, on) => {
  mock.clock(on, { now: NOW })
  const { puts, statuses, appended } = host(on)
  on('tool.call', () => ({ result: { stdout: `Creating pull request\n${URL}\n`, stderr: '', interrupted: false } }))

  await $.tool.call({ tool: 'Bash', command: 'gh pr create --fill' })

  expect(puts.map(p => p.argv)).toEqual([['board', '-C', '/work', '--json', 'put', '/projects/widgets/decisions/20261025T093000Z-widgets-42']])
  expect(puts[0]?.record).toEqual({
    $type: 'plans/decision/v1',
    decision: 'Widgets ship in blue',
    why: '',
    by: { program: 'claude-code', session: 'local_cd34' },
    decided: '2026-10-25T09:30:00Z',
    urls: [URL],
    review: 'wanted',
    written_by: 'runs/pr-create',
  })
  expect(appended()).toEqual([[
    {
      type: 'text',
      text:
        `The runs mod recorded ${URL} as a decision stub at /projects/widgets/decisions/20261025T093000Z-widgets-42. ` +
        'Its why is empty. Fill in why and alternatives: read it with ' +
        '`board -C /work get /projects/widgets/decisions/20261025T093000Z-widgets-42`, then write it back with ' +
        '`board -C /work put /projects/widgets/decisions/20261025T093000Z-widgets-42`.',
    },
  ]])
  expect(statuses).toEqual(['board: 1 record this session'])
})

test('the decisions template places the stub, with {repo} standing for the repository each time it appears', { options: { decisions_template: '/repos/{repo}/{repo}-decisions' } }, async ($, on) => {
  mock.clock(on, { now: NOW })
  const { puts } = host(on)
  on('tool.call', () => ({ result: { stdout: `${URL}\n`, stderr: '', interrupted: false } }))
  await $.tool.call({ tool: 'Bash', command: 'gh pr create --fill' })
  expect(puts.map(p => p.argv.at(-1))).toEqual(['/repos/widgets/widgets-decisions/20261025T093000Z-widgets-42'])
})

test('a board without the plans type gets no stub, and only the debug log says so', async ($, on) => {
  mock.clock(on, { now: NOW })
  const unknown = JSON.stringify({ code: 'board::record::unknown_type', message: 'no schema for plans/decision/v1' })
  const { logs, statuses, appended } = host(on, () => ({ exitCode: 1, stdout: unknown }))
  on('tool.call', () => ({ result: { stdout: `${URL}\n`, stderr: '', interrupted: false } }))
  await $.tool.call({ tool: 'Bash', command: 'gh pr create -t x -b y' })
  expect(appended()).toEqual([])
  expect(statuses).toEqual([])
  expect(logs).toEqual([{ text: 'board: no decision stub for /projects/widgets/decisions/20261025T093000Z-widgets-42: board::record::unknown_type no schema for plans/decision/v1', to: 'debug' }])
})

test('output with no pull request URL is logged and nothing is written; a refused put is logged where the person sees it', async ($, on) => {
  mock.clock(on, { now: NOW })
  const invalid = JSON.stringify({ code: 'board::record::invalid', message: 'written_by is not allowed' })
  const { puts, logs } = host(on, path => (path.includes('/decisions/') ? { exitCode: 1, stdout: invalid } : { exitCode: 0, stdout: '{}' }))
  let stdout = 'pull request create failed\n'
  on('tool.call', () => ({ result: { stdout, stderr: '', interrupted: false } }))

  await $.tool.call({ tool: 'Bash', command: 'gh pr create --fill' })
  expect(puts).toEqual([])
  stdout = `${URL}\n`
  await $.tool.call({ tool: 'Bash', command: 'gh pr list' })
  expect(puts).toEqual([])
  await $.tool.call({ tool: 'Bash', command: 'git push && gh pr create --fill' })
  expect(logs).toEqual([
    { text: 'board: gh pr create printed no single pull request URL on a line of its own, so no decision stub was written', to: 'debug' },
    { text: 'board: no decision stub for /projects/widgets/decisions/20261025T093000Z-widgets-42: board::record::invalid written_by is not allowed', to: 'transcript' },
  ])
})

test('a pull request URL names its repository and number', () => {
  expect(pullRequest(`Warning: 1 uncommitted change\n${URL}\n`)).toEqual({ url: URL, repo: 'widgets', number: '42' })
  expect(pullRequest(`${URL}\n${URL}\n`)?.url).toBe(URL)
  expect(pullRequest(`${URL}\nhttps://github.com/acme/widgets/pull/43\n`)).toBeUndefined()
  expect(pullRequest(`docs/a.md: see ${URL}`)).toBeUndefined()
  expect(pullRequest('https://github.com/acme/widgets/issues/42')).toBeUndefined()
})

// Two boards, the outer one holding the inner one's clone, and three
// repositories: apples is mounted on the outer board, pears on the inner one,
// and plums on neither.
const ORCHARD: Partial<World> = {
  cwd: '/home/ana/outer/notes',
  boards: {
    '/home/ana/outer': { 'repos/apples.json': '~/src/apples', 'repos/inner.json': '/home/ana/outer/inner', 'repos/gone.json': null },
    '/home/ana/outer/inner': { 'repos/pears.json': '../../src/pears' },
  },
  origins: {
    '/home/ana/src/apples': 'https://github.com/acme/apples',
    '/home/ana/outer/inner/../../src/pears': 'ssh://git@github.com/acme/pears.git',
    '/home/ana/src/plums': 'https://github.com/acme/plums',
  },
}
const PULL = { apples: 'https://github.com/acme/apples/pull/7', pears: 'https://github.com/acme/pears/pull/7', plums: 'https://github.com/acme/plums/pull/7' }
const NO_BOARD = "board: no board found from this session mounts the pull request's repository, so no decision stub was written"

for (const [repo, board] of [['apples', '/home/ana/outer'], ['pears', '/home/ana/outer/inner']] as const) {
  test(`a pull request in ${repo} is recorded on ${board}, which mounts it, and the agent is told that board`, async ($, on) => {
    mock.clock(on, { now: NOW })
    const { puts, appended } = host(on, undefined, undefined, ORCHARD)
    bash(on, `${PULL[repo]}\n`)
    await $.tool.call({ tool: 'Bash', command: 'gh pr create --fill' })
    expect(written(puts)).toEqual([board])
    const path = `/projects/${repo}/decisions/20261025T093000Z-${repo}-7`
    expect(JSON.stringify(appended())).toContain(`\`board -C ${board} get ${path}\``)
    expect(JSON.stringify(appended())).toContain(`\`board -C ${board} put ${path}\``)
  })
}

test('a pull request in a repository no board mounts is recorded nowhere, and the transcript says so without its name', async ($, on) => {
  mock.clock(on, { now: NOW })
  const { puts, logs, appended } = host(on, undefined, undefined, ORCHARD)
  bash(on, `${PULL.plums}\n`)
  await $.tool.call({ tool: 'Bash', command: 'gh pr create --fill' })
  expect(puts).toEqual([])
  expect(appended()).toEqual([])
  expect(logs).toEqual([{ text: NO_BOARD, to: 'transcript' }])
})

test('a session on the inner board reaches a listed outer board, and a session outside every board reaches the listed ones', async ($, on) => {
  mock.clock(on, { now: NOW })
  const listed = '/home/ana/.config/board/../../outer'
  const { puts, move } = host(on, undefined, undefined, {
    ...ORCHARD,
    cwd: '/home/ana/outer/inner',
    boards: { ...ORCHARD.boards, [listed]: { 'repos/apples.json': '~/src/apples' } },
    known: JSON.stringify({ boards: ['../../outer'] }),
  })
  bash(on, `${PULL.apples}\n`)
  await $.tool.call({ tool: 'Bash', command: 'gh pr create --fill' })
  expect(written(puts)).toEqual([listed])
  move({ cwd: '/tmp' })
  await $.tool.call({ tool: 'Bash', command: 'gh pr create --fill' })
  expect(written(puts)).toEqual([listed])
})

test('when two boards mount the repository the session\'s own takes the stub, and from a third board nothing is written', async ($, on) => {
  mock.clock(on, { now: NOW })
  const boards = { '/a': { 'x.json': '/src/widgets' }, '/b': { 'y.json': '/src/widgets' }, '/c': {} }
  const known = JSON.stringify({ boards: ['/a', '/b'], personal: '/c' })
  bash(on, `${URL}\n`)
  const { puts, logs, move } = host(on, undefined, undefined, { cwd: '/b', boards, known })
  await $.tool.call({ tool: 'Bash', command: 'gh pr create --fill' })
  expect(written(puts)).toEqual(['/b'])
  move({ cwd: '/c' })
  await $.tool.call({ tool: 'Bash', command: 'gh pr create --fill' })
  expect(puts).toEqual([])
  expect(logs).toEqual([{ text: "board: /a and /b each mount the pull request's repository, so no decision stub was written", to: 'transcript' }])
})

test('a clone of a fork does not stand for the original repository', async ($, on) => {
  mock.clock(on, { now: NOW })
  const { puts, logs } = host(on, undefined, undefined, { origins: { '/src/widgets': 'https://github.com/zoe/widgets' } })
  bash(on, `${URL}\n`)
  await $.tool.call({ tool: 'Bash', command: 'gh pr create --fill' })
  expect(puts).toEqual([])
  expect(logs).toEqual([{ text: NO_BOARD, to: 'transcript' }])
})

test('a lookup that fails writes nothing and says why; with no board at all only the debug log has a line', async ($, on) => {
  mock.clock(on, { now: NOW })
  bash(on, `${URL}\n`)
  const { puts, logs, move } = host(on, undefined, undefined, { broken: '/work' })
  expect(await $.tool.call({ tool: 'Bash', command: 'gh pr create --fill' })).toMatchObject({ result: { stdout: `${URL}\n` } })
  expect(puts).toEqual([])
  expect(logs).toEqual([{ text: 'board: no decision stub: Error: board could not list the mounts of /work', to: 'transcript' }])
  move({ boards: {} })
  await $.tool.call({ tool: 'Bash', command: 'gh pr create --fill' })
  expect(puts).toEqual([])
  expect(logs).toEqual([{ text: NO_BOARD, to: 'debug' }])
})

test('a git, board query or gh that never answers ends the lookup within 5 seconds, and nothing is written', async ($, on) => {
  mock.clock(on, { now: NOW })
  bash(on, `${URL}\n`)
  // /work mounts widgets, but the lookup must still end when another board cannot be read.
  const boards = { '/work': { 'repos/widgets.json': '/src/widgets' }, '/hung': {} }
  const { puts, logs, appended, limits, move } = host(on, undefined, undefined, { cwd: '/tmp', boards, known: JSON.stringify({ boards: ['/work', '/hung'] }) })
  const hangs = {
    git: (argv: readonly string[]) => argv[0] === 'git' && argv.includes('remote'),
    'board query': (argv: readonly string[]) => argv[0] === 'board' && argv[2] === '/hung' && argv.includes('query'),
    gh: (argv: readonly string[]) => argv[0] === 'gh',
  }
  for (const [program, hang] of Object.entries(hangs)) {
    move({ hangs: hang })
    await $.tool.call({ tool: 'Bash', command: 'gh pr create --fill' })
    expect(puts).toEqual([])
    expect(appended()).toEqual([])
    expect(logs).toEqual([{ text: `board: no decision stub: Error: ${program.split(" ")[0]} did not answer within 5 s`, to: 'transcript' }])
    expect(limits.length).toBeGreaterThan(0)
    expect(limits.filter(limit => limit === undefined || limit > 5000)).toEqual([])
  }
})

test('a command that only mentions gh pr create writes nothing, and nor does a URL older than the command', async ($, on) => {
  mock.clock(on, { now: NOW })
  const { puts, logs, move } = host(on)
  bash(on, `${URL}\n`)
  await $.tool.call({ tool: 'Bash', command: "rg -o 'x; gh pr create' docs" })
  expect(puts).toEqual([])
  expect(logs).toEqual([])
  move({ created: '2026-10-25T09:29:59Z' })
  await $.tool.call({ tool: 'Bash', command: 'gh pr create --fill || gh pr view --json url --jq .url' })
  expect(puts).toEqual([])
  expect(logs).toEqual([{ text: 'board: the pull request printed was opened before this command, so no decision stub was written', to: 'debug' }])
})

test('gh pr create counts where a shell would run it', () => {
  const runs = [
    'gh pr create --fill',
    'git push && gh pr create --fill',
    'cd app; GH_TOKEN=x gh pr create -t a -b b | tail -1',
    '(cd app && gh pr create --fill)',
    'if gh pr create --fill; then echo ok; fi',
    'url=$(gh pr create --fill)\necho "$url"',
    'echo "opened `gh pr create --fill`"',
    'echo "opened $(gh pr create --fill)"',
    "cat > body.md <<'EOF'\nIt's \"done\nEOF\ngh pr create -F body.md",
    'gh pr create --title "x" --body "$(cat <<\'EOF\'\nIt\'s (nearly) done\nEOF\n)"',
    'gh pr \\\n  create --fill 2>&1',
    "printf $'it\\'s' # a note\ngh pr create --fill",
    'cat <<< "x"; gh pr create --fill',
  ]
  const mentions = [
    "rg 'a; gh pr create' docs",
    'rg "run; gh pr create" docs',
    'echo gh pr create',
    'rg gh\\ pr\\ create',
    '# gh pr create\ngh pr list',
    'cat <<EOF\ngh pr create --fill\nEOF',
    'cat <<-"EOF" > a.sh\n\tgh pr create --fill\n\tEOF',
    "bash -c 'gh pr create --fill'",
    'gh pr create --help',
    'gh pr create --dry-run --fill',
    'gh pr created',
    "echo 'unfinished; gh pr create",
    'cat <<EOF\ngh pr create',
  ]
  expect(runs.filter(text => !opensPullRequest(text))).toEqual([])
  expect(mentions.filter(opensPullRequest)).toEqual([])
})

test('each spelling of one address names one repository, and a directory names none', () => {
  for (const remote of [
    'https://github.com/acme/widgets',
    'https://token@GitHub.com/Acme/Widgets.git/',
    'https://ana:p@ss@github.com/acme/widgets.git',
    'ssh://git@github.com:22/acme/widgets.git',
    'ssh://git@ssh.github.com:443/acme/widgets.git',
    'git@github.com:acme/widgets.git',
    'git@github.com-work:/acme/widgets',
    'https://www.github.com/acme/widgets',
  ]) expect(repository(remote)).toBe('github.com/acme/widgets')
  expect(repository('https://git.example.com/acme/widgets')).toBe('git.example.com/acme/widgets')
  expect(repository('git@github.com-x.example.com:acme/widgets')).toBe('github.com-x.example.com/acme/widgets')
  for (const directory of ['/src/widgets', '../widgets', 'file:///src/widgets', 'acme/widgets']) expect(repository(directory)).toBeUndefined()
})
