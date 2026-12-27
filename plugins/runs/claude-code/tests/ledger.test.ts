import { expect, mock, test } from 'claude-code/testing'
import type { Engine } from 'claude-code/testing'
import type { On } from 'claude-code'

import { repository } from '../hooks/boards'
import { PLANS, prCreate, prCreates, pullRequest } from '../hooks/register'

// These prove which `board put` and `gh` commands the hooks run, what records
// they hand `board`, and what the agent and the person are told. `board`, `gh`
// and `git` are stood in by a process.run hook, so the records are not checked
// against the shipped schemas here; tests/test_schema.py does that for the
// `written_by` field.

const NOW = Date.UTC(2026, 9, 25, 9, 30, 0)
const URL = 'https://github.com/acme/widgets/pull/42'

type Put = { argv: readonly string[]; record: Record<string, unknown> | undefined }

/** A mount's pointer: the clone it names, null when that clone is missing, or a path in another board. */
type Pointer = string | null | { alias: string }

/** The boards and clones a test's machine holds. */
type World = {
  /** Where the session runs. */
  cwd: string
  /** Each board's root, with the pointer of each of its own mounts. */
  boards: Record<string, Record<string, Pointer>>
  /** Each clone's origin. */
  origins: Record<string, string>
  /** What Board's config.json holds, as text. */
  known: string
  /** The boards that enable the plans plugin. */
  plans: string[]
  /** A board whose mounts `board query` cannot read. */
  broken?: string
  /** When `gh` says the pull request was created. */
  created: string
  /** A `git`, `board query` or `gh` call that never answers until its time limit kills it. */
  hangs?: (argv: readonly string[]) => boolean
  /** What `hostname` prints, or undefined when it fails. */
  hostname?: string
  /** Whether a write under Claude Code's config folder fails, as on a full disk. */
  unwritable?: boolean
}

const WORLD: World = {
  cwd: '/work',
  boards: { '/work': { 'repos/widgets.json': '/src/widgets' } },
  origins: { '/src/widgets': 'git@github.com:Acme/Widgets.git' },
  known: '{}',
  plans: [],
  created: '2026-10-25T09:30:02Z',
  hostname: 'mac-one',
}

const HOME = '/home/ana'
/** Claude Code's config folder, where the stops are logged. */
const CONFIG = `${HOME}/.claude`
/** A pointer's path as Board reads it, from the board at `root`. */
const absolute = (path: string, root: string) => (path.startsWith('~/') ? `${HOME}${path.slice(1)}` : path.startsWith('/') ? path : `${root}/${path}`)

/**
 * Stands in for `board`, `gh` and `git` on the machine `changes` describes:
 * each `board put` answers `answer(path)`, `gh pr view` prints a title and
 * when the pull request was created, `board query` answers from the boards,
 * and `git` gives a directory's top or a clone's origin.
 */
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
  /** What `board query` answers in the board at `root`. */
  const query = (root: string | undefined, sql: string) => {
    const mounts = root === undefined ? undefined : world.boards[root]
    if (mounts === undefined) return undefined
    if (sql === PLANS) return JSON.stringify({ data: [[world.plans.includes(root!) ? 1 : 0]] })
    const listed = Object.entries(mounts).filter(([, pointer]) => pointer !== null)
    // The plans gate's query: each mount here with its clone and whether that clone is a board with plans.
    if (sql.startsWith('SELECT e.logical')) {
      const clones = listed.flatMap(([path, pointer]) => (typeof pointer === 'string' ? [[path, absolute(pointer, root!)] as const] : []))
      return JSON.stringify({ data: clones.map(([path, clone]) => [`/${path.replace(/\.json$/, '')}`, clone, world.plans.includes(clone) ? 1 : 0]) })
    }
    return root === world.broken ? undefined : JSON.stringify({ data: listed.map(([path]) => [path]) })
  }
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
    if (argv[0] === 'hostname') return printed(world.hostname)
    if (argv[0] === 'gh') return printed(JSON.stringify({ title: 'Widgets ship in blue\n', createdAt: world.created }))
    if (argv[0] === 'git') return printed(argv[3] === 'remote' ? world.origins[argv[2]!] : top(argv[2]!))
    if (argv.includes('query')) {
      const root = argv[1] === '-C' ? argv[2] : top(world.cwd)
      return printed(query(root, argv[argv.indexOf('query') + 1]!))
    }
    const stdin = e.init?.stdin
    puts.push({ argv, record: stdin === undefined ? undefined : JSON.parse(stdin) })
    const path = argv[argv.indexOf('put') + 1] ?? ''
    return { value: { ...answer(path), ...whole } }
  })
  // The files and folders under Claude Code's config folder, by path. A write
  // makes the file's folders; a folder stays until it is removed itself.
  const files = new Map<string, string>()
  const folders = new Set<string>()
  const local = (path: string) => path.startsWith(`${CONFIG}/`)
  const under = (path: string) => [...files.keys(), ...folders].filter(name => name.startsWith(`${path}/`))
  on('fs.write', (_, e) => {
    if (world.unwritable && local(e.path)) return { deny: 'ENOSPC: no space left on device' }
    files.set(e.path, e.text)
    for (let at = e.path.indexOf('/', 1); at > 0; at = e.path.indexOf('/', at + 1)) folders.add(e.path.slice(0, at))
    return { value: undefined }
  })
  on('fs.remove', (_, e) => {
    if (files.delete(e.path)) return { value: undefined }
    if (under(e.path).length > 0) return { deny: `ENOTEMPTY: ${e.path}` }
    if (!folders.delete(e.path)) return { deny: `ENOENT: ${e.path}` }
    return { value: undefined }
  })
  on('fs.list', (_, e) => {
    if (!folders.has(e.path)) return { deny: `ENOENT: ${e.path}` }
    const names = new Set(under(e.path).map(name => name.slice(e.path.length + 1).split('/')[0]!))
    return {
      value: [...names].sort().map(name => {
        const path = `${e.path}/${name}`
        const file = files.has(path)
        return { name, kind: file ? 'file' : 'dir', size: file ? files.get(path)!.length : 0, mtimeMs: 0, isLink: false } as const
      }),
    }
  })
  on('fs.exists', (_, e) => ({
    value:
      files.has(e.path) ||
      e.path === `${HOME}/.config/board/config.json` ||
      Object.keys(world.boards).some(root => e.path === `${root}/.board/board.json`),
  }))
  on('fs.read', (_, e) => {
    if (local(e.path)) {
      const text = files.get(e.path)
      if (text === undefined) return { deny: `ENOENT: ${e.path}` }
      return { value: text }
    }
    if (e.path.endsWith('/config.json')) return { value: world.known }
    const [root, mounts] = Object.entries(world.boards).filter(([dir]) => e.path.startsWith(`${dir}/`)).sort(([a], [b]) => b.length - a.length)[0]!
    const pointer = mounts[e.path.slice(root.length + 1)]
    const body = pointer !== null && typeof pointer === 'object' ? { path: pointer.alias } : { repo: pointer }
    return { value: JSON.stringify({ $type: 'board/mount/v1', ...body }) }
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
  mock.env(on, { HOME, ...env })
  const session = mock.session(on)
  const appended = () => session.appended().map(row => row.message.content)
  /** Starts over on a machine that differs in `next`, with nothing written or logged. */
  const move = (next: Partial<World>) => {
    Object.assign(world, next)
    puts.length = logs.length = limits.length = 0
  }
  return { puts, logs, statuses, appended, move, limits, files, folders }
}

/** What a Bash call that printed `stdout` answers. */
const prints = (on: On, stdout: string) => on('tool.call', () => ({ result: { stdout, stderr: '', interrupted: false } }))

/** The board each put went to: its root, or `here` for the session's board. */
const written = (puts: Put[]) => puts.map(({ argv }) => (argv[1] === '-C' ? argv[2] : 'here'))

const DAY = 86_400_000
/** Where the stops of the suite /suites/claude-code in the board at /work are logged. */
const STOPS = `${CONFIG}/board-runs/stops/work-suites-claude-code`
/** The first 8 hex digits of the SHA-256 of `mac-one`, the host name. */
const MAC = '93f75cba'
const PLUMS = 'https://github.com/acme/plums/pull/7'

/** Stops the subagent `id`, of the type Explore, with `said` as its last message. */
const stop = ($: Engine, id: string, said = 'Done.') =>
  $.classic.SubagentStop({ agent_id: id, agent_type: 'Explore', agent_transcript_path: '/t', stop_hook_active: false, last_assistant_message: said })

/** Answers the classic hooks that the runs mod waits on, as the engine would with no other plugin. */
function classic(on: On) {
  on('classic.SubagentStart', () => ({}))
  on('classic.SubagentStop', () => ({}))
  on('classic.TaskCreated', () => ({}))
  on('classic.TaskCompleted', () => ({}))
}

/** The daily run each put wrote: its board, path and record. */
const dailies = (puts: Put[]) =>
  puts.filter(({ record }) => record?.$type === 'runs/run/v1').map(p => ({ board: written([p])[0], path: p.argv[p.argv.indexOf('put') + 1], expect: p.argv.includes('none'), record: p.record }))

test('a subagent that stops is logged in a file of its own, and no board put runs', async ($, on) => {
  const clock = mock.clock(on, { now: NOW })
  const { puts, files } = host(on)
  classic(on)
  await $.classic.SubagentStart({ agent_id: 'a1b2', agent_type: 'Explore' })
  await clock.advance(90_000)
  await stop($, 'a1b2')
  expect(puts).toEqual([])
  expect([...files.keys()]).toEqual([`${STOPS}/2026-10-25/subagent-session-1-a1b2.json`])
  expect(JSON.parse(files.get(`${STOPS}/2026-10-25/subagent-session-1-a1b2.json`)!)).toEqual({
    kind: 'subagent',
    agent: 'Explore',
    started: '2026-10-25T09:30:00Z',
    finished: '2026-10-25T09:31:30Z',
    duration_s: 90,
  })
})

test('the first stop of a later day writes one run with the earlier day’s counts, and marks that day', async ($, on) => {
  const clock = mock.clock(on, { now: NOW - DAY })
  const { puts, files, statuses } = host(on)
  classic(on)
  await $.classic.SubagentStart({ agent_id: 'a1', agent_type: 'Explore' })
  await clock.advance(90_000)
  await stop($, 'a1')
  // The mod did not see this one start, so it has no duration.
  await stop($, 'a2')
  await $.classic.TaskCreated({ task_id: '7', task_subject: 'Write the parser' })
  await clock.advance(5_000)
  await $.classic.TaskCompleted({ task_id: '7', task_subject: 'Write the parser', teammate_name: 'builder' })
  expect(puts).toEqual([])

  await clock.advance(DAY)
  await stop($, 'a3')
  expect(puts.map(p => p.argv)).toEqual([
    ['board', '-C', '/work', '--json', 'put', '/suites/claude-code', '--expect', 'none'],
    ['board', '-C', '/work', '--json', 'put', `/suites/claude-code/runs/20261024T000000Z-daily-${MAC}`, '--expect', 'none'],
  ])
  expect(puts[0]?.record?.$type).toBe('runs/suite/v1')
  expect(puts[1]?.record).toEqual({
    $type: 'runs/run/v1',
    suite: '/suites/claude-code',
    by: { program: 'claude-code' },
    started: '2026-10-24T00:00:00Z',
    finished: '2026-10-25T00:00:00Z',
    scope: 'full',
    results: [],
    measures: { subagent_stops: 2, task_completions: 1, duration_s: 95 },
    written_by: 'runs/daily-count',
  })
  expect(files.has(`${STOPS}/2026-10-24/recorded`)).toBe(true)
  expect(files.has(`${STOPS}/2026-10-25/recorded`)).toBe(false)
  expect(statuses).toEqual(['board: 1 record this session'])

  await stop($, 'a4')
  expect(puts).toHaveLength(2)
})

test('a day whose run board refuses is written at the next stop, and a run that exists already marks the day', async ($, on) => {
  let answer = { exitCode: 1, stdout: JSON.stringify({ code: 'board::store::busy', message: 'the store is busy' }) }
  const clock = mock.clock(on, { now: NOW - 2 * DAY })
  const { puts, files, logs } = host(on, path => (path.includes('/runs/') ? answer : { exitCode: 0, stdout: '{}' }))
  classic(on)
  await stop($, 'a1')
  await clock.advance(DAY)
  await stop($, 'a2')
  expect(dailies(puts).map(d => d.path)).toEqual([`/suites/claude-code/runs/20261023T000000Z-daily-${MAC}`])
  expect(files.has(`${STOPS}/2026-10-23/recorded`)).toBe(false)
  expect(logs.at(-1)).toEqual({ text: 'board: no daily count for 2026-10-23: board::store::busy the store is busy', to: 'transcript' })

  answer = { exitCode: 0, stdout: '{}' }
  await clock.advance(DAY)
  await stop($, 'a3')
  expect(dailies(puts).map(d => d.path)).toEqual([
    `/suites/claude-code/runs/20261023T000000Z-daily-${MAC}`,
    `/suites/claude-code/runs/20261023T000000Z-daily-${MAC}`,
    `/suites/claude-code/runs/20261024T000000Z-daily-${MAC}`,
  ])
  expect(files.has(`${STOPS}/2026-10-23/recorded`)).toBe(true)
  expect(files.has(`${STOPS}/2026-10-24/recorded`)).toBe(true)

  // Another session wrote this day's run first.
  answer = { exitCode: 1, stdout: JSON.stringify({ code: 'board::put::stale', message: 'the record exists' }) }
  await clock.advance(DAY)
  await stop($, 'a4')
  expect(files.has(`${STOPS}/2026-10-25/recorded`)).toBe(true)
})

test('two boards keep separate counts, each written to its own board', async ($, on) => {
  const clock = mock.clock(on, { now: NOW - DAY })
  const { puts, move } = host(on, undefined, undefined, { boards: { '/work': {}, '/other': {} } })
  classic(on)
  await stop($, 'a1')
  move({ cwd: '/other' })
  await stop($, 'b1')
  await stop($, 'b2')
  await clock.advance(DAY)
  await stop($, 'b3')
  expect(dailies(puts).map(d => [d.board, d.record?.measures])).toEqual([['/other', { subagent_stops: 2, task_completions: 0, duration_s: 0 }]])
  move({ cwd: '/work' })
  await stop($, 'a2')
  expect(dailies(puts).map(d => [d.board, d.record?.measures])).toEqual([['/work', { subagent_stops: 1, task_completions: 0, duration_s: 0 }]])
})

test('the configured board and suite name the log and the run', { options: { board: '/boards/work', suite: '/suites/agents' } }, async ($, on) => {
  const clock = mock.clock(on, { now: NOW - DAY })
  const { puts, files } = host(on, undefined, {}, { boards: { '/boards/work': {} } })
  classic(on)
  await $.classic.TaskCompleted({ task_id: '7', task_subject: 'Write the parser', teammate_name: 'builder' })
  expect([...files.keys()]).toEqual([`${CONFIG}/board-runs/stops/boards-work-suites-agents/2026-10-24/task-session-1-7.json`])
  await clock.advance(DAY)
  await $.classic.TaskCompleted({ task_id: '8', task_subject: 'Test the parser', teammate_name: 'builder' })
  expect(dailies(puts).map(d => [d.board, d.path, d.record?.measures])).toEqual([
    ['/boards/work', `/suites/agents/runs/20261024T000000Z-daily-${MAC}`, { subagent_stops: 0, task_completions: 1, duration_s: 0 }],
  ])
})

test('another Mac that shares the board writes its count under its own name', async ($, on) => {
  const clock = mock.clock(on, { now: NOW - DAY })
  const { puts } = host(on, undefined, undefined, { hostname: 'mac-two' })
  classic(on)
  await stop($, 'a1')
  await clock.advance(DAY)
  await stop($, 'a2')
  expect(dailies(puts).map(d => d.path)).toEqual(['/suites/claude-code/runs/20261024T000000Z-daily-b9cc738c'])
})

test('a subagent that a stop hook keeps running is not logged until it stops', async ($, on) => {
  mock.clock(on, { now: NOW })
  const { puts, files } = host(on)
  on('classic.SubagentStop', () => ({ block: 'Run the tests first.' }))
  await stop($, 'a1')
  expect(puts).toEqual([])
  expect(files.size).toBe(0)
})

// What a subagent or a task says can name a repository that the session's board
// does not mount, so neither the log nor the run holds any of it.
test('neither the stop file nor the daily run holds what the subagent or the task said', async ($, on) => {
  const clock = mock.clock(on, { now: NOW - DAY })
  const { puts, files } = host(on)
  classic(on)
  await stop($, 'a1', `Done.\nOpened ${PLUMS} for acme/quinces`)
  await $.classic.TaskCompleted({ task_id: '7', task_subject: `Review ${PLUMS} for acme/quinces` })
  await clock.advance(DAY)
  await stop($, 'a2')
  expect(dailies(puts)).toHaveLength(1)
  expect(dailies(puts)[0]?.record).not.toHaveProperty('summary')
  const everything = JSON.stringify([puts, [...files]])
  expect(everything).not.toContain('plums')
  expect(everything).not.toContain('quinces')
})

test('a stop that cannot be logged is said in the transcript and nothing is thrown or written', async ($, on) => {
  mock.clock(on, { now: NOW })
  const { puts, logs } = host(on, undefined, undefined, { unwritable: true })
  classic(on)
  await stop($, 'a1')
  expect(puts).toEqual([])
  expect(logs).toHaveLength(1)
  expect(logs[0]?.to).toBe('transcript')
  expect(logs[0]?.text).toMatch(/^board: could not log the Explore subagent: .*ENOSPC: no space left on device/)
})

test('a stop outside any board is logged only in the debug log', async ($, on) => {
  mock.clock(on, { now: NOW })
  const { puts, files, logs } = host(on, undefined, undefined, { cwd: '/nowhere' })
  classic(on)
  await stop($, 'a1')
  expect(puts).toEqual([])
  expect(files.size).toBe(0)
  expect(logs).toEqual([{ text: 'board: no board found for the Explore subagent, so its stop was not logged', to: 'debug' }])
})

test('without a host name the day is not counted, and is counted at a later stop', async ($, on) => {
  const clock = mock.clock(on, { now: NOW - DAY })
  const { puts, files, move } = host(on, undefined, undefined, { hostname: undefined })
  classic(on)
  await stop($, 'a1')
  await clock.advance(DAY)
  await stop($, 'a2')
  expect(dailies(puts)).toEqual([])
  expect(files.has(`${STOPS}/2026-10-24/recorded`)).toBe(false)
  move({ hostname: 'mac-one' })
  await stop($, 'a3')
  expect(dailies(puts).map(d => d.path)).toEqual([`/suites/claude-code/runs/20261024T000000Z-daily-${MAC}`])
})

test('a counted day older than 14 days is deleted, and a day not yet counted stays whatever its age', async ($, on) => {
  let refuse = '2026-10-02'
  const clock = mock.clock(on, { now: Date.UTC(2026, 9, 1, 9, 30) })
  const { files, folders } = host(on, path =>
    path.includes(`/runs/${refuse.replaceAll('-', '')}T`) ? { exitCode: 1, stdout: JSON.stringify({ code: 'board::store::busy', message: 'busy' }) } : { exitCode: 0, stdout: '{}' },
  )
  classic(on)
  const day = (date: string) => [...files.keys(), ...folders].filter(path => path.startsWith(`${STOPS}/${date}`)).sort()
  await stop($, 'a1') // 1 October
  await clock.advance(DAY)
  await stop($, 'a2') // 2 October, which counts 1 October
  await clock.advance(9 * DAY)
  await stop($, 'a3') // 11 October; 2 October is refused
  await clock.advance(14 * DAY)
  await stop($, 'a4') // 25 October; 2 October is refused again, 11 October is counted

  // 1 October is 24 days old and counted: gone, its folder too.
  expect(day('2026-10-01')).toEqual([])
  // 2 October is 23 days old and not counted: it stays.
  expect(day('2026-10-02')).toEqual([`${STOPS}/2026-10-02`, `${STOPS}/2026-10-02/subagent-session-1-a2.json`])
  // 11 October is counted but only 14 days old: it stays.
  expect(day('2026-10-11')).toEqual([`${STOPS}/2026-10-11`, `${STOPS}/2026-10-11/recorded`, `${STOPS}/2026-10-11/subagent-session-1-a3.json`])

  refuse = 'none'
  await stop($, 'a5')
  // Once 2 October is counted it is old enough to go at once.
  expect(day('2026-10-02')).toEqual([])
  expect(day('2026-10-11')).toHaveLength(3)
  expect(day('2026-10-25')).toEqual([`${STOPS}/2026-10-25`, `${STOPS}/2026-10-25/subagent-session-1-a4.json`, `${STOPS}/2026-10-25/subagent-session-1-a5.json`])
})

test('outside the desktop app a decision stub keeps the session id as its agent', async ($, on) => {
  mock.clock(on, { now: NOW })
  const { puts } = host(on, undefined, {})
  prints(on, `Creating pull request\n${URL}\n`)
  await $.tool.call({ tool: 'Bash', command: 'gh pr create --fill' })
  expect(puts[0]?.record?.by).toEqual({ program: 'claude-code', agent: 'session-1' })
})

const STUB = '/projects/widgets/decisions/20261025T093000Z-widgets-42'

test('where no query says the board uses plans, gh pr create without a reason runs, writes a stub and asks the agent for its why', async ($, on) => {
  mock.clock(on, { now: NOW })
  const { puts, statuses, appended } = host(on)
  prints(on, `Creating pull request\n${URL}\n`)

  await $.tool.call({ tool: 'Bash', command: 'gh pr create --fill' })

  expect(puts.map(p => p.argv)).toEqual([['board', '--json', 'put', STUB, '--expect', 'none']])
  expect(puts[0]?.record).toEqual({
    $type: 'plans/decision/v1',
    decision: 'Widgets ship in blue',
    why: '',
    by: { program: 'claude-code', session: 'local_cd34' },
    decided: '2026-10-25T09:30:00Z',
    refs: ['/repos/widgets'],
    urls: [URL],
    review: 'wanted',
    written_by: 'runs/pr-create',
  })
  expect(appended()).toEqual([[
    {
      type: 'text',
      text:
        `The runs mod recorded ${URL} as a decision stub at ${STUB}. ` +
        'Its why is empty. Fill in why and alternatives: read it with board get, then board put it back.',
    },
  ]])
  expect(statuses).toEqual(['board: 1 record this session'])
})

test('the decisions template places the stub, with {repo} standing for the repository each time it appears', { options: { decisions_template: '/repos/{repo}/{repo}-decisions' } }, async ($, on) => {
  mock.clock(on, { now: NOW })
  const { puts } = host(on)
  prints(on, `${URL}\n`)
  await $.tool.call({ tool: 'Bash', command: 'gh pr create --fill' })
  expect(puts.map(p => p.argv.at(-3))).toEqual(['/repos/widgets/widgets-decisions/20261025T093000Z-widgets-42'])
})

const TEAM = '/boards/team one'
const HTTPS = 'https://github.com/acme/widgets.git'
const OTHER = 'https://github.com/acme/gadgets'
const REASON = "BOARD_WHY='Blue sells better'"

/** Runs `gh pr create` with its reason on the machine `world` describes, and gives each put's board and refs, the agent's note and the logs. */
async function stubbed($: Engine, on: On, world: Partial<World>) {
  mock.clock(on, { now: NOW })
  const { puts, logs, appended } = host(on, undefined, undefined, world)
  prints(on, `${URL}\n`)
  await $.tool.call({ tool: 'Bash', command: `${REASON} gh pr create --fill` })
  return { puts: puts.map(p => ({ board: written([p])[0], path: p.argv.at(-3), refs: p.record?.refs })), logs, note: JSON.stringify(appended()) }
}

/** A session's board that mounts gadgets and the team board, which mounts widgets from `origin`. */
const teamWorld = (origin: string): Partial<World> => ({
  cwd: '/here',
  boards: { '/here': { 'repos/gadgets.json': '/src/gadgets', 'repos/team.json': TEAM }, [TEAM]: { 'repos/w.json': '/src/w' } },
  origins: { '/src/gadgets': OTHER, [TEAM]: 'https://github.com/acme/team', '/src/w': origin },
  plans: [TEAM],
})

for (const origin of [HTTPS, 'git@github.com:Acme/widgets.git', 'ssh://git@github.com/acme/widgets/']) {
  test(`a stub for a repository that a mounted board mounts goes to that board, from the origin ${origin}`, async ($, on) => {
    const { puts, note } = await stubbed($, on, teamWorld(origin))
    expect(puts).toEqual([{ board: TEAM, path: STUB, refs: ['/repos/w'] }])
    expect(note).toBe('[]')
  })
}

// The session's board reaches a repository only through a pointer to a path
// in a board it mounts, so that other board holds the repository's mount.
const HOME_BOARD = `${HOME}/home`
const TEAM_BOARD = `${HOME}/team`
const FOREIGN: Partial<World> = {
  cwd: HOME_BOARD,
  boards: {
    [HOME_BOARD]: { 'repos/team.json': TEAM_BOARD, 'repos/cli.json': { alias: '/repos/team/repos/cli' } },
    [TEAM_BOARD]: { 'repos/cli.json': '~/src/cli' },
  },
  origins: { [`${HOME}/src/cli`]: 'git@github.com:acme/cli.git', [TEAM_BOARD]: 'https://github.com/acme/team' },
  known: JSON.stringify({ personal: HOME_BOARD }),
  plans: [HOME_BOARD, TEAM_BOARD],
}
const CLI = 'https://github.com/acme/cli/pull/9'

test('a pull request in a repository reached only through another board\'s mount is recorded on that board and never on the session\'s', async ($, on) => {
  mock.clock(on, { now: NOW })
  const { puts, appended, move } = host(on, undefined, undefined, FOREIGN)
  prints(on, `${CLI}\n`)
  for (const cwd of [HOME_BOARD, '/tmp']) {
    move({ cwd })
    await $.tool.call({ tool: 'Bash', command: `${REASON} gh pr create --fill` })
    expect(puts.map(p => ({ board: written([p])[0], path: p.argv.at(-3), refs: p.record?.refs }))).toEqual([
      { board: TEAM_BOARD, path: '/projects/cli/decisions/20261025T093000Z-cli-9', refs: ['/repos/cli'] },
    ])
  }
  move({ cwd: HOME_BOARD })
  await $.tool.call({ tool: 'Bash', command: 'gh pr create --fill' })
  expect(puts).toEqual([])
  await $.tool.call({ tool: 'Bash', command: `${REASON} gh pr create --fill` })
  expect(written(puts)).toEqual([TEAM_BOARD])
  expect(JSON.stringify(appended())).not.toContain(HOME_BOARD)
})

test("a stub for a repository the session's own board mounts stays there, also when a mounted board mounts it too", async ($, on) => {
  const { puts } = await stubbed($, on, {
    cwd: '/here',
    boards: { '/here': { 'repos/team.json': TEAM, 'repos/widgets.json': '/src/w' }, [TEAM]: { 'repos/w.json': '/src/w' } },
    origins: { '/src/w': HTTPS },
    plans: [TEAM],
  })
  expect(puts).toEqual([{ board: 'here', path: STUB, refs: ['/repos/widgets'] }])
})

/**
 * The agent's note when its decision was not recorded: it says so and gives
 * the `plans decide` form, and names no repository, neither by its name nor
 * by its pull request's URL.
 */
function unrecorded(note: string, because: string) {
  expect(note).toContain('The runs mod did not record the pull request you just opened as a decision')
  expect(note).toContain(because)
  expect(note).toContain("plans decide --refs <the repository's mount in that board> --decision '<the pull request's title>'")
  expect(note).toContain('--session local_cd34')
  expect(note.toLowerCase()).not.toContain('widgets')
  expect(note).not.toContain('github.com')
}

test('when two other boards with plans mount the repository, nothing is written, the transcript names both, and the agent is told how to record it', async ($, on) => {
  const { puts, logs, note } = await stubbed($, on, {
    cwd: '/here',
    boards: { '/here': { 'repos/a.json': '/boards/a', 'repos/b.json': '/boards/b' }, '/boards/a': { 'repos/w.json': '/src/w' }, '/boards/b': { 'repos/w.json': '/src/w' } },
    origins: { '/src/w': HTTPS },
    plans: ['/boards/a', '/boards/b'],
  })
  expect(puts).toEqual([])
  expect(logs).toEqual([{ text: "board: /boards/a and /boards/b each mount the pull request's repository, so no decision was written", to: 'transcript' }])
  unrecorded(note, '/boards/a and /boards/b each mount its repository')
  expect(note).toContain('board -C <one of those boards> plans decide')
})

test('a mounted board without the plans plugin gets no stub, and the one other board that has it does', async ($, on) => {
  const { puts, logs } = await stubbed($, on, {
    cwd: '/here',
    boards: { '/here': { 'repos/a.json': '/boards/a', 'repos/b.json': '/boards/b' }, '/boards/a': { 'repos/w.json': '/src/w' }, '/boards/b': { 'repos/w.json': '/src/w' } },
    origins: { '/src/w': HTTPS },
    plans: ['/boards/b'],
  })
  expect(puts).toEqual([{ board: '/boards/b', path: STUB, refs: ['/repos/w'] }])
  expect(logs.filter(log => log.to === 'debug')).toEqual([])
})

const NO_BOARD = "board: no board found from this session mounts the pull request's repository, so no decision was written"

test('when the only board that mounts the repository has no plans plugin, nothing is written and the agent is not told', async ($, on) => {
  const without = await stubbed($, on, {
    cwd: '/here',
    boards: { '/here': { 'repos/a.json': '/boards/a', 'repos/gone.json': null }, '/boards/a': { 'repos/w.json': '/src/w' } },
    origins: { '/src/w': HTTPS },
  })
  expect(without.puts).toEqual([])
  expect(without.logs).toEqual([{ text: NO_BOARD, to: 'transcript' }])
  expect(without.note).toBe('[]')
})

test('a board without the plans type gets no stub, and only the debug log says so', async ($, on) => {
  mock.clock(on, { now: NOW })
  const unknown = JSON.stringify({ code: 'board::record::unknown_type', message: 'no schema for plans/decision/v1' })
  const { logs, statuses, appended } = host(on, () => ({ exitCode: 1, stdout: unknown }))
  prints(on, `${URL}\n`)
  await $.tool.call({ tool: 'Bash', command: 'gh pr create -t x -b y' })
  expect(appended()).toEqual([])
  expect(statuses).toEqual([])
  expect(logs).toEqual([{ text: `board: no decision stub for ${STUB}: board::record::unknown_type no schema for plans/decision/v1`, to: 'debug' }])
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
    { text: `board: no decision stub for ${STUB}: board::record::invalid written_by is not allowed`, to: 'transcript' },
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
  cwd: `${HOME}/outer/notes`,
  boards: {
    [`${HOME}/outer`]: { 'repos/apples.json': '~/src/apples', 'repos/inner.json': `${HOME}/outer/inner`, 'repos/gone.json': null },
    [`${HOME}/outer/inner`]: { 'repos/pears.json': '../../src/pears' },
  },
  origins: {
    [`${HOME}/src/apples`]: 'https://github.com/acme/apples',
    [`${HOME}/outer/inner/../../src/pears`]: 'ssh://git@github.com/acme/pears.git',
    [`${HOME}/src/plums`]: 'https://github.com/acme/plums',
  },
  plans: [`${HOME}/outer`, `${HOME}/outer/inner`],
}
const PULL = { apples: 'https://github.com/acme/apples/pull/7', pears: 'https://github.com/acme/pears/pull/7', plums: 'https://github.com/acme/plums/pull/7' }

for (const [repo, board] of [['apples', 'here'], ['pears', `${HOME}/outer/inner`]] as const) {
  test(`a pull request in ${repo} is recorded on ${board === 'here' ? "the session's board" : board}, which mounts it`, async ($, on) => {
    mock.clock(on, { now: NOW })
    const { puts } = host(on, undefined, undefined, ORCHARD)
    prints(on, `${PULL[repo]}\n`)
    await $.tool.call({ tool: 'Bash', command: `${REASON} gh pr create --fill` })
    expect(written(puts)).toEqual([board])
  })
}

test('a stub on another board tells the agent the commands for that board', async ($, on) => {
  mock.clock(on, { now: NOW })
  // Outside every board no plans gate applies, so gh runs without a reason.
  const { puts, appended } = host(on, undefined, undefined, { ...ORCHARD, cwd: '/tmp', known: JSON.stringify({ boards: [`${HOME}/outer`] }) })
  prints(on, `${PULL.pears}\n`)
  await $.tool.call({ tool: 'Bash', command: 'gh pr create --fill' })
  const path = '/projects/pears/decisions/20261025T093000Z-pears-7'
  expect(written(puts)).toEqual([`${HOME}/outer/inner`])
  expect(JSON.stringify(appended())).toContain(`\`board -C ${HOME}/outer/inner get ${path}\``)
  expect(JSON.stringify(appended())).toContain(`\`board -C ${HOME}/outer/inner put ${path}\``)
})

test('a pull request in a repository no board mounts is recorded nowhere, and the transcript says so without its name', async ($, on) => {
  mock.clock(on, { now: NOW })
  const { puts, logs, appended } = host(on, undefined, undefined, { ...ORCHARD, plans: [] })
  prints(on, `${PULL.plums}\n`)
  await $.tool.call({ tool: 'Bash', command: 'gh pr create --fill' })
  expect(puts).toEqual([])
  expect(appended()).toEqual([])
  expect(logs).toEqual([{ text: "board: no board found from this session mounts the pull request's repository, so no decision stub was written", to: 'transcript' }])
})

test('a session on the inner board reaches a listed outer board, and a session outside every board reaches the listed ones', async ($, on) => {
  mock.clock(on, { now: NOW })
  const listed = `${HOME}/.config/board/../../outer`
  const { puts, move } = host(on, undefined, undefined, {
    ...ORCHARD,
    cwd: `${HOME}/outer/inner`,
    boards: { ...ORCHARD.boards, [listed]: { 'repos/apples.json': '~/src/apples' } },
    known: JSON.stringify({ boards: ['../../outer'] }),
    plans: [listed],
  })
  prints(on, `${PULL.apples}\n`)
  await $.tool.call({ tool: 'Bash', command: `${REASON} gh pr create --fill` })
  expect(written(puts)).toEqual([listed])
  move({ cwd: '/tmp' })
  await $.tool.call({ tool: 'Bash', command: `${REASON} gh pr create --fill` })
  expect(written(puts)).toEqual([listed])
})

test('a clone of a fork does not stand for the original repository', async ($, on) => {
  mock.clock(on, { now: NOW })
  const { puts, logs } = host(on, undefined, undefined, { origins: { '/src/widgets': 'https://github.com/zoe/widgets' } })
  prints(on, `${URL}\n`)
  await $.tool.call({ tool: 'Bash', command: 'gh pr create --fill' })
  expect(puts).toEqual([])
  expect(logs).toEqual([{ text: "board: no board found from this session mounts the pull request's repository, so no decision stub was written", to: 'transcript' }])
})

test('a lookup that fails writes nothing, says why and tells the agent how to record it; with no board at all only the debug log has a line', async ($, on) => {
  mock.clock(on, { now: NOW })
  prints(on, `${URL}\n`)
  const { puts, logs, appended, move } = host(on, undefined, undefined, { broken: '/work' })
  expect(await $.tool.call({ tool: 'Bash', command: 'gh pr create --fill' })).toMatchObject({ result: { stdout: `${URL}\n` } })
  expect(puts).toEqual([])
  expect(logs).toEqual([{ text: 'board: no decision stub: Error: board could not list the mounts of /work', to: 'transcript' }])
  expect(appended()).toHaveLength(1)
  unrecorded(JSON.stringify(appended()), 'its lookup of the board that mounts the repository failed: board could not list the mounts of /work')
  expect(JSON.stringify(appended())).toContain('board -C <the board that mounts the repository> plans decide')
  move({ boards: {} })
  await $.tool.call({ tool: 'Bash', command: 'gh pr create --fill' })
  expect(puts).toEqual([])
  expect(logs).toEqual([{ text: "board: no board found from this session mounts the pull request's repository, so no decision stub was written", to: 'debug' }])
  expect(appended()).toHaveLength(1)
})

test('a git, board query or gh that never answers ends the lookup within 5 seconds, nothing is written, and the agent is told', async ($, on) => {
  mock.clock(on, { now: NOW })
  prints(on, `${URL}\n`)
  // /work mounts widgets, but the lookup must still end when another board cannot be read.
  const boards = { '/work': { 'repos/widgets.json': '/src/widgets' }, '/hung': {} }
  const { puts, logs, appended, limits, move } = host(on, undefined, undefined, {
    cwd: '/tmp',
    boards,
    known: JSON.stringify({ boards: ['/work', '/hung'] }),
    plans: ['/work'],
  })
  const hangs = {
    git: (argv: readonly string[]) => argv[0] === 'git' && argv.includes('remote'),
    'board query': (argv: readonly string[]) => argv[0] === 'board' && argv[2] === '/hung' && argv.includes('query'),
    gh: (argv: readonly string[]) => argv[0] === 'gh',
  }
  for (const [i, [program, hang]] of Object.entries(hangs).entries()) {
    move({ hangs: hang })
    await $.tool.call({ tool: 'Bash', command: 'gh pr create --fill' })
    expect(puts).toEqual([])
    expect(appended()).toHaveLength(i + 1)
    unrecorded(JSON.stringify(appended().at(-1)), `failed: ${program.split(' ')[0]} did not answer within 5 s`)
    expect(logs).toEqual([{ text: `board: no decision stub: Error: ${program.split(' ')[0]} did not answer within 5 s`, to: 'transcript' }])
    expect(limits.length).toBeGreaterThan(0)
    expect(limits.filter(limit => limit === undefined || limit > 5000)).toEqual([])
  }
})

test('the plans gate gives its board queries 5 seconds, and a gate query that never answers lets the command run', async ($, on) => {
  mock.clock(on, { now: NOW })
  let runs = 0
  on('tool.call', () => {
    runs += 1
    return { result: { stdout: 'done\n', stderr: '', interrupted: false } }
  })
  const { limits } = host(on, undefined, undefined, { plans: ['/work'], hangs: argv => argv.includes(PLANS) })
  const result = await $.tool.call({ tool: 'Bash', command: 'gh pr create --fill' })
  expect(result.deny).toBeUndefined()
  expect(runs).toBe(1)
  expect(limits).toEqual([5000])
})

test('a command that only mentions gh pr create writes nothing, and nor does a URL older than the command', async ($, on) => {
  mock.clock(on, { now: NOW })
  const { puts, logs, move } = host(on)
  prints(on, `${URL}\n`)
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
    'env BOARD_WHY=x gh pr create --fill',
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
    'gh pr create --web',
    'gh pr created',
    'cat <<EOF\ngh pr create',
  ]
  expect(runs.filter(text => prCreate(text) === undefined)).toEqual([])
  expect(mentions.filter(text => prCreate(text) !== undefined)).toEqual([])
  expect(() => prCreate("echo 'unfinished; gh pr create")).toThrow('unterminated quote')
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

/** A plans board: the session's own board enables plans and mounts widgets. */
const PLANS_BOARD: Partial<World> = { plans: ['/work'] }

/**
 * Runs `command` through the Bash hook on the machine `world` describes.
 * Gives the hook's result, how many times the engine ran the command, and
 * what `host` saw.
 */
async function bash($: Engine, on: On, command: string, world: Partial<World>, answer?: (path: string) => { exitCode: number; stdout: string }) {
  mock.clock(on, { now: NOW })
  const seen = host(on, answer, undefined, world)
  let runs = 0
  on('tool.call', () => {
    runs += 1
    return { result: { stdout: `${URL}\n`, stderr: '', interrupted: false } }
  })
  const result = await $.tool.call({ tool: 'Bash', command })
  return { result, runs: () => runs, ...seen }
}

for (const command of ['gh pr create --fill', "BOARD_WHY='' gh pr create --fill", "BOARD_WHY='   ' BOARD_ALTERNATIVE='Keep red' gh pr create --fill"]) {
  test(`in a board that enables plans, ${command} is denied with the form to use, and gh does not run`, async ($, on) => {
    const { result, runs, puts } = await bash($, on, command, PLANS_BOARD)
    expect(result.deny).toContain("BOARD_WHY='<why this change>' BOARD_ALTERNATIVE='<an alternative you weighed>' gh pr create")
    expect(runs()).toBe(0)
    expect(puts).toEqual([])
  })
}

test('the twin: a reason and two alternatives run gh and write the whole decision in one put that expects no record', async ($, on) => {
  const command = `cd /src/widgets && BOARD_WHY='Blue sells better' BOARD_ALTERNATIVE='Keep red' BOARD_ALTERNATIVE="Ship both, as \\"A/B\\"" gh pr create --fill`
  const { result, runs, puts, appended } = await bash($, on, command, PLANS_BOARD)
  expect(result.deny).toBeUndefined()
  expect(runs()).toBe(1)
  expect(puts.map(p => p.argv)).toEqual([['board', '--json', 'put', STUB, '--expect', 'none']])
  expect(puts[0]?.record).toEqual({
    $type: 'plans/decision/v1',
    decision: 'Widgets ship in blue',
    why: 'Blue sells better',
    alternatives: ['Keep red', 'Ship both, as "A/B"'],
    by: { program: 'claude-code', session: 'local_cd34' },
    decided: '2026-10-25T09:30:00Z',
    refs: ['/repos/widgets'],
    urls: [URL],
    review: 'wanted',
    written_by: 'runs/pr-create',
  })
  expect(appended()).toEqual([])
})

/** A session's board that mounts only the team board, which enables plans when `plans` names it. */
const onlyTeam = (plans: string[]): Partial<World> => ({ cwd: '/here', boards: { '/here': { 'repos/team.json': TEAM }, [TEAM]: {} }, plans })

test('a board that only mounts a board enabling plans denies gh pr create without a reason too', async ($, on) => {
  const denied = await bash($, on, 'gh pr create --fill', onlyTeam([TEAM]))
  expect(denied.runs()).toBe(0)
  expect(denied.result.deny).toContain('BOARD_WHY')
})

test('a board with no plans anywhere runs gh pr create without a reason', async ($, on) => {
  const { result, runs } = await bash($, on, 'gh pr create --fill', onlyTeam([]))
  expect(result.deny).toBeUndefined()
  expect(runs()).toBe(1)
})

test('with no board, gh pr create without a reason runs', async ($, on) => {
  const { result, runs } = await bash($, on, 'gh pr create --fill', { cwd: '/tmp', boards: {} })
  expect(result.deny).toBeUndefined()
  expect(runs()).toBe(1)
})

for (const flag of ['--help', '-h', '--dry-run', '--web']) {
  test(`gh pr create ${flag} runs without a reason in a plans board`, async ($, on) => {
    const { result, runs } = await bash($, on, `gh pr create --fill ${flag}`, PLANS_BOARD)
    expect(result.deny).toBeUndefined()
    expect(runs()).toBe(1)
  })
}

for (const command of [
  `git commit -m "Run gh pr create once the tests pass"`,
  `echo 'gh pr create --fill' > notes.txt`,
  `gh pr edit 42 --body "then gh pr create"`,
  `cat <<'EOF' > body.md\ngh pr create --fill\nEOF`,
  `# gh pr create\ngh pr list`,
]) {
  test(`gh pr create inside quoted text is neither refused nor stubbed: ${JSON.stringify(command)}`, async ($, on) => {
    const { result, runs, puts } = await bash($, on, command, PLANS_BOARD)
    expect(result.deny).toBeUndefined()
    expect(runs()).toBe(1)
    expect(puts).toEqual([])
  })
}

test('a body built from a here-document in a command substitution is no command of its own, and the reason before gh counts', async ($, on) => {
  const command = [
    `BOARD_WHY='Blue sells better' gh pr create --title "Blue" --body "$(cat <<'EOF'`,
    'Says "gh pr create" and it\'s fine; (really)',
    'EOF',
    ')"',
  ].join('\n')
  const { result, runs, puts } = await bash($, on, command, PLANS_BOARD)
  expect(result.deny).toBeUndefined()
  expect(runs()).toBe(1)
  expect(puts.map(p => p.record?.why)).toEqual(['Blue sells better'])
})

for (const reason of ['BOARD_WHY="It costs $PRICE"', 'BOARD_WHY="It costs `price`"', `BOARD_WHY='ok' BOARD_ALTERNATIVE="$OTHER"`]) {
  test(`a reason or alternative the hook cannot expand is refused: ${reason}`, async ($, on) => {
    const { result, runs } = await bash($, on, `${reason} gh pr create --fill`, PLANS_BOARD)
    expect(result.deny).toContain('cannot expand')
    expect(runs()).toBe(0)
  })
}

test("the twin: a single-quoted $ is kept as it is written", async ($, on) => {
  const { result, puts } = await bash($, on, "BOARD_WHY='It costs $PRICE' gh pr create --fill", PLANS_BOARD)
  expect(result.deny).toBeUndefined()
  expect(puts[0]?.record?.why).toBe('It costs $PRICE')
})

test('when board refuses the decision, the agent is told the record and the command that writes it', async ($, on) => {
  const stale = JSON.stringify({ code: 'board::put::stale', message: 'a record is already there' })
  const { appended, logs } = await bash($, on, "BOARD_WHY='Blue sells better' gh pr create --fill", PLANS_BOARD, () => ({ exitCode: 1, stdout: stale }))
  const note = JSON.stringify(appended())
  expect(note).toContain(`board put --expect none ${STUB}`)
  expect(note).toContain('board::put::stale')
  expect(note).toContain(JSON.stringify(JSON.stringify({ why: 'Blue sells better' }).slice(1, -1)).slice(1, -1))
  expect(logs).toContainEqual({ text: `board: no decision for ${STUB}: board::put::stale a record is already there`, to: 'transcript' })
})

test('a command the hook cannot parse is taken as no pull request, and the debug log says so', async ($, on) => {
  const { result, runs, puts, logs } = await bash($, on, "gh pr create --title 'Blue", PLANS_BOARD)
  expect(result.deny).toBeUndefined()
  expect(runs()).toBe(1)
  expect(puts).toEqual([])
  expect(logs.filter(log => log.to === 'debug').map(log => log.text)).toEqual([
    'board: could not read the command as shell, so it is taken to open no pull request: unterminated quote',
  ])
})

test('prCreates finds gh pr create in command position, with the assignments before it', () => {
  expect(prCreates("a=1 BOARD_WHY='x y' gh pr create -f; gh pr create -t z | cat")).toEqual([
    { assigned: { a: ['1'], BOARD_WHY: ['x y'] }, unexpanded: [], args: ['-f'] },
    { assigned: {}, unexpanded: [], args: ['-t', 'z'] },
  ])
  expect(prCreates('git log 2>&1 && (gh pr create)')).toEqual([{ assigned: {}, unexpanded: [], args: [] }])
  expect(prCreates('BOARD_WHY="$X" gh pr create')).toEqual([{ assigned: { BOARD_WHY: ['$X'] }, unexpanded: ['BOARD_WHY'], args: [] }])
  expect(prCreates('ghx pr create; gh pr list; "gh" pr create')).toEqual([{ assigned: {}, unexpanded: [], args: [] }])
  expect(prCreates('gh "$PR" create')).toEqual([])
  expect(prCreates("if BOARD_WHY='x' gh pr create; then :; fi")).toEqual([{ assigned: { BOARD_WHY: ['x'] }, unexpanded: [], args: [] }])
})

test('when the board that mounts the repository refuses the decision, the command the agent is given names that board', async ($, on) => {
  const invalid = JSON.stringify({ code: 'board::record::invalid', message: 'refs names nothing' })
  const { appended } = await bash($, on, "BOARD_WHY='Blue sells better' gh pr create --fill", teamWorld(HTTPS), () => ({ exitCode: 1, stdout: invalid }))
  expect(JSON.stringify(appended())).toContain(`board -C '${TEAM}' put --expect none ${STUB}`)
})

const SKIPPED = { text: 'board-runs: BOARD_THROWAWAY=1, so no decision was written for this pull request', to: 'transcript' }

test('BOARD_THROWAWAY=1 lets gh pr create run without a reason, writes no decision and says so in the transcript', async ($, on) => {
  const { result, runs, puts, logs, appended } = await bash($, on, 'BOARD_THROWAWAY=1 gh pr create --fill', PLANS_BOARD)
  expect(result.deny).toBeUndefined()
  expect(runs()).toBe(1)
  expect(puts).toEqual([])
  expect(logs).toContainEqual(SKIPPED)
  expect(appended()).toEqual([])
})

test('BOARD_THROWAWAY=1 with a reason writes no decision either', async ($, on) => {
  const { result, runs, puts, logs } = await bash($, on, "BOARD_THROWAWAY=1 BOARD_WHY='x' gh pr create --fill", PLANS_BOARD)
  expect(result.deny).toBeUndefined()
  expect(runs()).toBe(1)
  expect(puts).toEqual([])
  expect(logs).toContainEqual(SKIPPED)
})

test('the twin: BOARD_THROWAWAY=0 is no marker, so gh pr create without a reason is still denied', async ($, on) => {
  const { result, runs, puts } = await bash($, on, 'BOARD_THROWAWAY=0 gh pr create --fill', PLANS_BOARD)
  expect(result.deny).toContain('BOARD_WHY is missing')
  expect(runs()).toBe(0)
  expect(puts).toEqual([])
})

test('the twin: a BOARD_THROWAWAY the hook cannot expand is no marker, so the decision is written', async ($, on) => {
  const { result, runs, puts, logs } = await bash($, on, `BOARD_THROWAWAY="$X" BOARD_WHY='x' gh pr create --fill`, PLANS_BOARD)
  expect(result.deny).toBeUndefined()
  expect(runs()).toBe(1)
  expect(puts.map(p => p.record?.why)).toEqual(['x'])
  expect(logs).not.toContainEqual(SKIPPED)
})

test('the refusal for a missing reason names BOARD_THROWAWAY=1 for a pull request that will close unmerged', async ($, on) => {
  const { result } = await bash($, on, 'gh pr create --fill', PLANS_BOARD)
  expect(result.deny).toContain('BOARD_THROWAWAY=1')
  expect(result.deny).toContain('close unmerged')
})

for (const why of ['Throwaway: checks the CI cache', 'THROWAWAY run of the cache job']) {
  test(`a reason whose first word is throwaway, without the marker, is denied and names the marker: ${why}`, async ($, on) => {
    const { result, runs, puts } = await bash($, on, `BOARD_WHY='${why}' gh pr create --fill`, PLANS_BOARD)
    expect(result.deny).toContain('BOARD_THROWAWAY=1')
    expect(result.deny).toContain('will merge')
    expect(runs()).toBe(0)
    expect(puts).toEqual([])
  })
}

test('the twin: a reason with throwaway after its first word runs gh and writes the decision', async ($, on) => {
  const { result, runs, puts } = await bash($, on, "BOARD_WHY='Removes the throwaway script' gh pr create --fill", PLANS_BOARD)
  expect(result.deny).toBeUndefined()
  expect(runs()).toBe(1)
  expect(puts.map(p => p.record?.why)).toEqual(['Removes the throwaway script'])
})
