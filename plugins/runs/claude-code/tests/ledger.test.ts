import { expect, mock, test } from 'claude-code/testing'
import type { Engine } from 'claude-code/testing'
import type { On } from 'claude-code'

import { finalLine, PLANS, prCreates, pullRequest } from '../hooks/register'

// These prove which `board put` and `gh` commands the hooks run, what records
// they hand `board`, and what the agent and the person are told. `board` and
// `gh` are stood in by a process.run hook, so the records are not checked
// against the shipped schemas here; tests/test_schema.py does that for the
// `written_by` field.

const NOW = Date.UTC(2026, 9, 25, 9, 30, 0)
const URL = 'https://github.com/acme/widgets/pull/42'

type Put = { argv: readonly string[]; record: Record<string, unknown> | undefined }

/** The mounts `board query` lists, each a logical path, its clone and whether it enables plans, and each clone's `origin`. */
type Mounts = { rows: [string, string, number][]; origins: Record<string, string> }

/**
 * Stands in for `board`, `git` and `gh`: each `board put` answers
 * `answer(path)`, `gh pr view` prints a title, `board query` lists
 * `mounts.rows`, the query for the board's own plugins answers `plans`, and
 * `git remote get-url` gives a clone's origin. With no `mounts`, both
 * queries fail, as they do where no board is.
 */
function host(
  on: On,
  answer: (path: string) => { exitCode: number; stdout: string } = () => ({ exitCode: 0, stdout: '{}' }),
  env: Record<string, string> = { CLAUDE_CODE_HOST_SESSION_ID: 'local_cd34' },
  mounts?: Mounts,
  plans = 0,
) {
  const puts: Put[] = []
  const logs: { text: string; to: string }[] = []
  const statuses: (string | undefined)[] = []
  const whole = { stderr: '', isStdoutTruncated: false, isStderrTruncated: false }
  on('process.run', (_, e) => {
    if (e.argv[0] === 'gh') return { value: { exitCode: 0, stdout: 'Widgets ship in blue\n', ...whole } }
    if (e.argv[0] === 'git') {
      const origin = mounts?.origins[e.argv[2]!]
      return { value: { exitCode: origin === undefined ? 2 : 0, stdout: `${origin ?? ''}\n`, ...whole } }
    }
    if (e.argv.includes('query')) {
      const data = e.argv.includes(PLANS) ? [[plans]] : mounts?.rows
      return { value: { exitCode: mounts === undefined ? 1 : 0, stdout: JSON.stringify({ data }), ...whole } }
    }
    const stdin = e.init?.stdin
    puts.push({ argv: e.argv, record: stdin === undefined ? undefined : JSON.parse(stdin) })
    const path = e.argv[e.argv.indexOf('put') + 1] ?? ''
    return { value: { ...answer(path), ...whole } }
  })
  on('ui.log', (_, e) => {
    logs.push({ text: e.text, to: e.to })
    return { value: undefined }
  })
  on('ui.status', (_, e) => {
    statuses.push(e.text)
    return { value: undefined }
  })
  on('session.id', () => ({ value: 'session-1' }))
  mock.env(on, env)
  const session = mock.session(on)
  const appended = () => session.appended().map(row => row.message.content)
  return { puts, logs, statuses, appended }
}

test('a subagent that stops is recorded as a run by Claude Code in its session, with its duration and final line', async ($, on) => {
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
    summary: 'The parser lives in src/parse.rs.',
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

test('a completed task is recorded under the configured board and suite, with its subject as the summary and no session outside the desktop app', { options: { board: '/boards/work', suite: '/suites/agents' } }, async ($, on) => {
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
    summary: 'Write the parser',
    written_by: 'runs/task-completed',
  })
})

test('outside the desktop app a decision stub keeps the session id as its agent', async ($, on) => {
  mock.clock(on, { now: NOW })
  const { puts } = host(on, undefined, {})
  on('tool.call', () => ({ result: { stdout: `Creating pull request\n${URL}\n`, stderr: '', interrupted: false } }))
  await $.tool.call({ tool: 'Bash', command: 'gh pr create --fill' })
  expect(puts[0]?.record?.by).toEqual({ program: 'claude-code', agent: 'session-1' })
})

test('where no query says whether the board uses plans, gh pr create without a reason runs, writes a stub and asks the agent for its why', async ($, on) => {
  mock.clock(on, { now: NOW })
  const { puts, statuses, appended } = host(on)
  on('tool.call', () => ({ result: { stdout: `Creating pull request\n${URL}\n`, stderr: '', interrupted: false } }))

  await $.tool.call({ tool: 'Bash', command: 'gh pr create --fill' })

  expect(puts.map(p => p.argv)).toEqual([['board', '--json', 'put', '/projects/widgets/decisions/20261025T093000Z-widgets-42', '--expect', 'none']])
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
        'Its why is empty. Fill in why and alternatives: read it with board get, then board put it back.',
    },
  ]])
  expect(statuses).toEqual(['board: 1 record this session'])
})

test('the decisions template places the stub, with {repo} standing for the repository each time it appears', { options: { decisions_template: '/repos/{repo}/{repo}-decisions' } }, async ($, on) => {
  mock.clock(on, { now: NOW })
  const { puts } = host(on)
  on('tool.call', () => ({ result: { stdout: `${URL}\n`, stderr: '', interrupted: false } }))
  await $.tool.call({ tool: 'Bash', command: 'gh pr create --fill' })
  expect(puts.map(p => p.argv.at(-3))).toEqual(['/repos/widgets/widgets-decisions/20261025T093000Z-widgets-42'])
})

const TEAM = '/boards/team one'
const HTTPS = 'https://github.com/acme/widgets.git'
const OTHER = 'https://github.com/acme/gadgets'

/** Runs `gh pr create` with `mounts` listed, and gives each put's argv and refs, the agent's note and the logs. */
async function stubbed($: Engine, on: On, mounts: Mounts) {
  mock.clock(on, { now: NOW })
  const { puts, logs, appended } = host(on, undefined, undefined, mounts)
  on('tool.call', () => ({ result: { stdout: `${URL}\n`, stderr: '', interrupted: false } }))
  await $.tool.call({ tool: 'Bash', command: `${REASON} gh pr create --fill` })
  return { puts: puts.map(p => ({ argv: p.argv, refs: p.record?.refs })), logs, note: JSON.stringify(appended()) }
}
const STUB = '/projects/widgets/decisions/20261025T093000Z-widgets-42'
const REASON = "BOARD_WHY='Blue sells better'"

for (const origin of [HTTPS, 'git@github.com:Acme/widgets.git', 'ssh://git@github.com/acme/widgets/']) {
  test(`a stub for a repository that a mounted board mounts goes to that board, from the origin ${origin}`, async ($, on) => {
    const { puts, note } = await stubbed($, on, {
      rows: [['/repos/gadgets', '/src/gadgets', 0], ['/repos/team', TEAM, 1], ['/repos/team/repos/w', '/src/w', 0]],
      origins: { '/src/gadgets': OTHER, [TEAM]: 'https://github.com/acme/team', '/src/w': origin },
    })
    expect(puts).toEqual([{ argv: ['board', '-C', TEAM, '--json', 'put', STUB, '--expect', 'none'], refs: ['/repos/w'] }])
    expect(note).toBe('[]')
  })
}

test("a stub for a repository the session's own board mounts stays there, also when a mounted board mounts it too", async ($, on) => {
  const { puts, logs } = await stubbed($, on, {
    rows: [['/repos/team', TEAM, 1], ['/repos/team/repos/w', '/src/w', 0], ['/repos/widgets', '/src/w', 0]],
    origins: { '/src/w': HTTPS },
  })
  expect(puts).toEqual([{ argv: ['board', '--json', 'put', STUB, '--expect', 'none'], refs: ['/repos/widgets'] }])
  expect(logs).toContainEqual({ text: `board: ${URL} is also of /repos/team/repos/w, which gets no stub`, to: 'debug' })
})

test('a stub for a repository two mounted boards mount goes to the first', async ($, on) => {
  const { puts } = await stubbed($, on, {
    rows: [['/repos/a', '/boards/a', 1], ['/repos/a/repos/w', '/src/w', 0], ['/repos/b', '/boards/b', 1], ['/repos/b/repos/w', '/src/w', 0]],
    origins: { '/src/w': HTTPS },
  })
  expect(puts).toEqual([{ argv: ['board', '-C', '/boards/a', '--json', 'put', STUB, '--expect', 'none'], refs: ['/repos/w'] }])
})

test('a mounted board without the plans plugin gets no stub: the next board that has it does, else this one', async ($, on) => {
  const rows: Mounts['rows'] = [['/repos/a', '/boards/a', 0], ['/repos/a/repos/w', '/src/w', 0], ['/repos/b', '/boards/b', 1], ['/repos/b/repos/w', '/src/w', 0]]
  const origins = { '/src/w': HTTPS }
  const { puts, logs } = await stubbed($, on, { rows, origins })
  expect(puts).toEqual([{ argv: ['board', '-C', '/boards/b', '--json', 'put', STUB, '--expect', 'none'], refs: ['/repos/w'] }])
  expect(logs.filter(log => log.to === 'debug')).toEqual([])
})

test('a stub whose only mounting board has no plans plugin is written here with no refs', async ($, on) => {
  const { puts } = await stubbed($, on, {
    rows: [['/repos/a', '/boards/a', 0], ['/repos/a/repos/w', '/src/w', 0]],
    origins: { '/src/w': HTTPS },
  })
  expect(puts).toEqual([{ argv: ['board', '--json', 'put', STUB, '--expect', 'none'], refs: undefined }])
})

test('a stub for a repository no board mounts is written here with no refs', async ($, on) => {
  const { puts } = await stubbed($, on, {
    rows: [['/repos/gadgets', '/src/gadgets', 0], ['/repos/gone', '/src/gone', 0], ['/repos/team/vendor/repos/w', '/src/w', 0]],
    origins: { '/src/gadgets': OTHER, '/src/w': HTTPS },
  })
  expect(puts).toEqual([{ argv: ['board', '--json', 'put', STUB, '--expect', 'none'], refs: undefined }])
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
    { text: 'board: gh pr create printed no pull request URL, so no decision stub was written', to: 'debug' },
    { text: 'board: no decision stub for /projects/widgets/decisions/20261025T093000Z-widgets-42: board::record::invalid written_by is not allowed', to: 'transcript' },
  ])
})

test('the final line is the last line with text, and a pull request URL names its repository and number', () => {
  expect(finalLine('a\n\n  b  \n\n')).toBe('b')
  expect(finalLine('\n')).toBeUndefined()
  expect(finalLine(undefined)).toBeUndefined()
  expect(pullRequest(`Warning: 1 uncommitted change\n${URL}\n`)).toEqual({ url: URL, repo: 'widgets', number: '42' })
  expect(pullRequest('https://github.com/acme/widgets/issues/42')).toBeUndefined()
})

/** A plans board: the session's own board enables plans and mounts nothing. */
const PLANS_BOARD: Mounts = { rows: [], origins: {} }
const DECISION = '/projects/widgets/decisions/20261025T093000Z-widgets-42'

/**
 * Runs `command` through the Bash hook in a board `mounts` describes, the
 * session's own board enabling plans when `plans` is 1. Gives the hook's
 * result, how many times the engine ran the command, and what `host` saw.
 */
async function bash($: Engine, on: On, command: string, mounts?: Mounts, plans = 1, answer?: (path: string) => { exitCode: number; stdout: string }) {
  mock.clock(on, { now: NOW })
  const seen = host(on, answer, undefined, mounts, plans)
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
  expect(puts.map(p => p.argv)).toEqual([['board', '--json', 'put', DECISION, '--expect', 'none']])
  expect(puts[0]?.record).toEqual({
    $type: 'plans/decision/v1',
    decision: 'Widgets ship in blue',
    why: 'Blue sells better',
    alternatives: ['Keep red', 'Ship both, as "A/B"'],
    by: { program: 'claude-code', session: 'local_cd34' },
    decided: '2026-10-25T09:30:00Z',
    urls: [URL],
    review: 'wanted',
    written_by: 'runs/pr-create',
  })
  expect(appended()).toEqual([])
})

test('a board that only mounts a board enabling plans denies gh pr create without a reason too', async ($, on) => {
  const mounts: Mounts = { rows: [['/repos/team', TEAM, 1]], origins: {} }
  const denied = await bash($, on, 'gh pr create --fill', mounts, 0)
  expect(denied.runs()).toBe(0)
  expect(denied.result.deny).toContain('BOARD_WHY')
})

test('a board with no plans anywhere, and no board at all, run gh pr create without a reason', async ($, on) => {
  const plain: Mounts = { rows: [['/repos/team', TEAM, 0]], origins: {} }
  const { result, runs } = await bash($, on, 'gh pr create --fill', plain, 0)
  expect(result.deny).toBeUndefined()
  expect(runs()).toBe(1)
})

test('with no board, gh pr create without a reason runs', async ($, on) => {
  const { result, runs } = await bash($, on, 'gh pr create --fill', undefined)
  expect(result.deny).toBeUndefined()
  expect(runs()).toBe(1)
})

for (const flag of ['--help', '-h', '--dry-run']) {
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
  const { appended, logs } = await bash($, on, "BOARD_WHY='Blue sells better' gh pr create --fill", PLANS_BOARD, 1, () => ({ exitCode: 1, stdout: stale }))
  const note = JSON.stringify(appended())
  expect(note).toContain(`board put --expect none ${DECISION}`)
  expect(note).toContain('board::put::stale')
  expect(note).toContain(JSON.stringify(JSON.stringify({ why: 'Blue sells better' }).slice(1, -1)).slice(1, -1))
  expect(logs).toContainEqual({ text: `board: no decision for ${DECISION}: board::put::stale a record is already there`, to: 'transcript' })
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
})

test('when the board that mounts the repository refuses the decision, the command the agent is given names that board', async ($, on) => {
  const mounts: Mounts = { rows: [['/repos/team', TEAM, 1], ['/repos/team/repos/w', '/src/w', 0]], origins: { '/src/w': HTTPS } }
  const invalid = JSON.stringify({ code: 'board::record::invalid', message: 'refs names nothing' })
  const { appended } = await bash($, on, "BOARD_WHY='Blue sells better' gh pr create --fill", mounts, 0, () => ({ exitCode: 1, stdout: invalid }))
  expect(JSON.stringify(appended())).toContain(`board -C '${TEAM}' put --expect none ${STUB}`)
})
