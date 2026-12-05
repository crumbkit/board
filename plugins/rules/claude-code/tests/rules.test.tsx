import { expect, mock, test } from 'claude-code/testing'
import type { On } from 'claude-code'
import type { Engine, MockClock } from 'claude-code/testing'

import { SLOT, bandRows } from '../hooks/band'
import {
  REMEMBERED,
  REMEMBER_ROOTS,
  badgeValue,
  boardName,
  contextText,
  freshText,
  parseBadges,
  parseCheck,
  parseForPath,
  parsePersonal,
  recalled,
  remembering,
  rulesBadge,
  sameRules,
  sections,
  SPEED_CHECK,
} from '../hooks/rules'
import type { Remembered } from '../hooks/rules'

// These prove what a session is told about rules and when, with git and
// board stood in by a process.run hook. They do not run board: the Python
// tests prove what rules.check and rules.for-path answer.

const ROOT = '/work/crumbkit'
const DOCS = { rule: '/rules/crumbkit/docs-1', requirement: 'AGENTS.md has at most 200 words.', budget: 'words', used: 196, max: 200, files: [] }
const README = { rule: '/rules/example/readme', kind: 'standing', requirement: 'Keep the usage section of the README current.', files: 3, paths: ['README.md', 'docs/*.md'], purpose: 'p' }
const SWEEP = { rule: '/rules/crumbkit/docs-sweep', kind: 'obligation', requirement: 'Sweep the docs for #12.', files: 1, paths: [], purpose: 'p' }
const DESCRIBED = { rule: '/rules/example/tone', requirement: 'Write plainly.', purpose: 'p', kind: 'standing', files: 0, paths: [], state: 'described' }
const PARSER = { rule: '/rules/crumbkit/rust-10', requirement: 'A hand-written parser says what it misses.', purpose: 'p', checker: null }
const report = (output: object) => JSON.stringify({ schema: 'board/call-report/v2', data: { plugin: 'rules', output } })
const RUST = { rule: '/rules/toolchains/rust', requirement: 'Pin the latest Rust.', at_least: '1.99.1', files: [], behind: [] }
const CHECK = report({ measured: [DOCS], stated: [README] })
const PANE_PROPS = { title: 'Rules', isFocused: false, bodyColumns: 80, placement: 'dock', scroll: { offset: 0, bodyRows: 40 }, view: {} } as const
const BAND = {
  plugin: 'board-rules',
  component: 'AbovePrompt',
  props: { hasSurvey: false, isCollapsed: false, isWorking: false, maxRows: 10, bodyColumns: 80, scroll: { offset: 0, bodyRows: 10 }, view: {} },
} as const

type Answers = {
  /** What rules.check answers; 'held' waits until the test calls `release`. */
  check?: { exitCode: number; stdout: string } | 'held'
  forPath?: Record<string, object[]> | 'fails'
  /** The known boards file's text; none when absent. */
  config?: string
  /** The badges file's text; none when absent, 'unreadable' when it exists and cannot be read. */
  badges?: string
  /** What each configured command prints, by its first argument; 'fails' exits 1, 'hangs' rejects. */
  commands?: Record<string, string>
  /** The repository `board ls /` names; none when no board holds the directory. */
  repository?: string
  /** 'fails' when the shell that starts the speed check cannot run. */
  speed?: 'fails'
  /** The session id the desktop app names, CLAUDE_CODE_HOST_SESSION_ID. */
  host?: string
  /** What the mod's store holds at the start. */
  stored?: Record<string, unknown>
  /** The clock's time at the start. */
  now?: number
  /** What `board upgrade check --json` prints; a report with no step and no note when absent. */
  upgrade?: { exitCode: number; stdout: string }
  /** What `board upgrade apply --json` prints; a report that wrote this machine's note when absent. */
  apply?: { exitCode: number; stdout: string }
  /** The shown notes file's text at the start; none when absent. */
  shown?: string
}

const CONFIG = '/home/me/.config/board/config.json'
const BADGES = '/home/me/.config/board/badges.json'
const PERSONAL = '/home/me/Code/board'
const SHOWN = '/home/me/.local/state/board/notes-shown.json'
const APPLIED = JSON.stringify({
  schema: 'board/upgrade-apply-report/v1',
  data: { raised: '0.1.10', enabled: ['rules'], migrated: [], refused: [], note: '/notes/2026-11-29-board-0.1.10-on-laptop.md', waiting: [] },
})
const QUIET = JSON.stringify({ schema: 'board/upgrade-check-report/v1', data: { steps: [], notes: [] }, failures: [] })

/** Stands in for the engine beneath the plugin: git, board, the tool list, the status line and the transcript. */
function engine(on: On, answers: Answers) {
  const events: string[] = []
  const detached: string[] = []
  const appended: string[] = []
  const logs: string[] = []
  let release: (answer: { exitCode: number; stdout: string }) => void = () => undefined
  const clock = mock.clock(on, { now: answers.now ?? 0 })
  const store: Record<string, unknown> = { ...answers.stored }
  on('store.get', (_, e) => ({ value: store[e.key] }))
  on('store.set', (_, e) => {
    store[e.key] = e.value
    return { value: undefined }
  })
  const run = (exitCode: number, stdout: string) => ({
    value: { exitCode, stdout, stderr: '', isStdoutTruncated: false, isStderrTruncated: false },
  })
  on('env.get', (_, e) => ({ value: e.name === 'HOME' ? '/home/me' : e.name === 'CLAUDE_CODE_HOST_SESSION_ID' ? answers.host : undefined }))
  const written: Record<string, string> = answers.shown === undefined ? {} : { [SHOWN]: answers.shown }
  on('fs.write', (_, e) => {
    written[e.path] = e.text
    return { value: undefined }
  })
  on('fs.exists', (_, e) => ({
    value: e.path in written || (e.path === BADGES ? answers.badges !== undefined : e.path === CONFIG && answers.config !== undefined),
  }))
  on('fs.read', (_, e) => {
    if (e.path in written) return { value: written[e.path] }
    if (e.path === CONFIG && answers.config !== undefined) return { value: answers.config }
    if (e.path === BADGES && answers.badges !== undefined && answers.badges !== 'unreadable') return { value: answers.badges }
    throw new Error(`EACCES: ${e.path}`)
  })
  on('process.run', (_, e) => {
    const line = e.argv.join(' ')
    if (line.includes('rev-parse')) return run(0, `${ROOT}\n`)
    if (line.includes('timing check')) {
      detached.push(`${e.argv[2]} in ${e.init?.cwd}`)
      if (answers.speed === 'fails') throw new Error('no shell')
      return run(0, '')
    }
    if (line.includes('ls / --limit 1')) {
      if (answers.repository === undefined) return run(1, JSON.stringify({ code: 'board::config::not_found', message: 'no board' }))
      return run(0, JSON.stringify({ schema: 'board/ls-report/v2', data: [], summary: { location: { repository: answers.repository } } }))
    }
    const name = e.argv[3] === 'badge' ? (e.argv[4] ?? '') : ''
    const command = answers.commands?.[name]
    if (command !== undefined) {
      events.push(`badge ${name} in ${e.init?.cwd}`)
      if (!String(e.argv[2]).includes('$HOME/.local/bin')) throw new Error('the badge command ran without the board PATH')
      if (command === 'hangs') throw new Error('timed out')
      return command === 'fails' ? run(1, 'x\n') : run(0, command)
    }
    if (line.includes('upgrade apply')) {
      events.push('apply')
      const applied = answers.apply ?? { exitCode: 0, stdout: APPLIED }
      return run(applied.exitCode, applied.stdout)
    }
    if (line.includes('upgrade check')) {
      const upgrade = answers.upgrade ?? { exitCode: 0, stdout: QUIET }
      return run(upgrade.exitCode, upgrade.stdout)
    }
    if (line.includes('rules.check')) {
      events.push('check')
      if (answers.check === 'held') {
        return new Promise<ReturnType<typeof run>>(resolve => {
          release = answer => resolve(run(answer.exitCode, answer.stdout))
        })
      }
      const check = answers.check ?? { exitCode: 0, stdout: CHECK }
      return run(check.exitCode, check.stdout)
    }
    const file = (e.argv.at(-1) ?? '').replace(/^\.\//, '')
    if (answers.forPath === 'fails') return run(2, '')
    events.push(`for-path ${e.init?.cwd}/${file}`)
    return run(0, report({ rules: answers.forPath?.[file] ?? [] }))
  })
  on('ui.open', () => ({ value: { isPlaced: true } }))
  on('ui.log', (_, e) => {
    logs.push(e.text)
    return { value: undefined }
  })
  on('session.append', (_, e, next) => {
    const block = e.message.content[0]
    appended.push(block?.type === 'text' ? String(block.text) : '')
    events.push('append')
    return next(e)
  })
  on('tool.call', () => {
    events.push('edit')
    return { result: {} }
  })
  on('ui.render', ($, e) => $.ui.resolve(e).Box({}))
  on('prompt.context', (_, e) => ({ blocks: e.blocks }))
  on('session.start', (_, e) => ({ cwd: e.cwd }))
  return { events, detached, appended, logs, clock, store, written, release: (answer: { exitCode: number; stdout: string }) => release(answer) }
}

const begin = ($: Engine) => $.session.start({ cwd: `${ROOT}/src`, surface: 'terminal', isInteractive: true })
/** Starts the session and lets the checks it starts on the clock answer. */
async function start($: Engine, clock: MockClock) {
  const started = begin($)
  await clock.advance(0)
  return started
}
const edit = ($: Engine, file: string) =>
  $.tool.call({ tool: 'Edit', file_path: `${ROOT}/${file}`, old_string: 'a', new_string: 'b', replace_all: false })

const INTRO =
  `The board's rules state requirements on files in ${ROOT}. Each line names a rule, and the files it covers when the rule ` +
  'gives path patterns. A rule with neither path patterns nor usage, or one whose files all lie in the board\'s own record ' +
  'folders, which `board put` writes, gives its requirement in full. Before you edit a file, run `board call rules.for-path --path <file>` in its directory to read the ' +
  'requirements on it, or `board get <rule>` to read one rule. An edit of a file a rule covers also adds that rule\'s ' +
  'requirement to this conversation.'

test('the context block names each rule on one line, with its path patterns, a budget\'s usage or a version rule\'s floor', () => {
  const checked = parseCheck(ROOT, 0, report({ measured: [DOCS], versions: [RUST], stated: [README] }), '')
  expect(checked === null ? null : contextText(checked)).toBe(
    `${INTRO}\n\n` +
      '- /rules/crumbkit/docs-1 (now 196 of 200 words)\n' +
      '- /rules/toolchains/rust (now every pin at least 1.99.1)\n' +
      '- /rules/example/readme on README.md, docs/*.md',
  )
})

test('the context block leaves out the requirement of each rule with path patterns or usage, which rules.for-path gives', () => {
  const tone = { ...DESCRIBED, paths: ['*.md'] }
  const checked = parseCheck(ROOT, 0, report({ measured: [DOCS], versions: [RUST], stated: [README, tone] }), '')
  const text = checked === null ? '' : (contextText(checked) ?? '')
  for (const rule of [DOCS, RUST, README, tone]) expect(text).not.toContain(rule.requirement)
  expect(text).toContain('`board call rules.for-path --path <file>`')
  expect(text).toContain('`board get <rule>`')
  expect(text).toMatch(/- \/rules\/example\/tone on \*\.md$/)
})

test('a rule that gives no path patterns keeps its requirement and close line in the block, and its twin with patterns prints one line', () => {
  const pathless = parseCheck(ROOT, 0, report({ measured: [], stated: [OWED, DESCRIBED] }), '')
  expect(pathless === null ? null : contextText(pathless)).toContain(
    `- /rules/crumbkit/docs-owed-9: The merge of #9 owes a docs sweep.\n  ${OWED.close}\n` + '- /rules/example/tone: Write plainly. (described)',
  )
  const patterned = parseCheck(ROOT, 0, report({ measured: [], stated: [{ ...OWED, paths: ['docs/**'] }, { ...DESCRIBED, paths: ['*.md'] }] }), '')
  const text = patterned === null ? null : contextText(patterned)
  expect(text).toContain('- /rules/crumbkit/docs-owed-9 on docs/** (obligation)\n' + '- /rules/example/tone on *.md')
  expect(text).not.toContain(OWED.close)
  expect(text).not.toContain('Write plainly.')
  expect(freshText(pathless, ROOT)).toContain(`- /rules/crumbkit/docs-owed-9: The merge of #9 owes a docs sweep.\n  ${OWED.close}`)
})

// Rules on the board's own record folders, which agents write with board put
// in a Bash command, and a rule on a mounted repository, which shows the board mounts one.
const BUDGET = { rule: '/rules/evals/budget', kind: 'standing', requirement: 'An eval that spends money states its budget.', files: 2, paths: ['evals/*.json', 'suites/*.json'], purpose: 'p' }
const HANDOFF = { rule: '/rules/handoff/lead-handoff-budget', requirement: 'A handoff holds at most 8,000 bytes.', budget: 'bytes', used: 9000, max: 8000, files: ['/projects/lead/handoff.md', '/projects/board/handoff.md'] }
const MOUNTED = { rule: '/rules/crumbkit/rust-7', kind: 'standing', requirement: 'Unit tests live in tests.rs.', files: 4, paths: ['repos/crumbkit/*.rs'], purpose: 'p' }

test('in a board that mounts repositories a rule whose paths all lie in its record folders keeps its requirement in the block', () => {
  const checked = parseCheck(ROOT, 0, report({ measured: [HANDOFF], stated: [BUDGET, MOUNTED] }), '')
  const text = checked === null ? '' : (contextText(checked) ?? '')
  expect(text).toContain('- /rules/handoff/lead-handoff-budget: A handoff holds at most 8,000 bytes. (now 9000 of 8000 bytes, over budget)\n')
  expect(text).toContain('- /rules/evals/budget: An eval that spends money states its budget.\n')
  expect(text).toMatch(/- \/rules\/crumbkit\/rust-7 on repos\/crumbkit\/\*\.rs$/)
  expect(freshText(checked, ROOT)).toContain('- /rules/evals/budget: An eval that spends money states its budget.')
})

test('a rule on record folders and a mounted repository, on a script, or in a board that mounts no repository prints one line', () => {
  const mixed = { ...BUDGET, paths: ['evals/*.json', 'repos/board/evals/*.json'] }
  const script = { ...BUDGET, rule: '/rules/scripts/tidy', paths: ['scripts/*.sh'] }
  const mounted = { ...HANDOFF, files: ['/projects/lead/handoff.md', '/repos/board/AGENTS.md'] }
  const twins = parseCheck(ROOT, 0, report({ measured: [mounted], stated: [mixed, script, MOUNTED] }), '')
  const short = twins === null ? '' : (contextText(twins) ?? '')
  expect(short).toContain('- /rules/handoff/lead-handoff-budget (now 9000 of 8000 bytes, over budget)\n')
  expect(short).toContain('- /rules/evals/budget on evals/*.json, repos/board/evals/*.json\n')
  expect(short).toContain('- /rules/scripts/tidy on scripts/*.sh\n')
  for (const rule of [BUDGET, HANDOFF, script]) expect(short).not.toContain(rule.requirement)
  const unmounted = parseCheck(ROOT, 0, report({ measured: [HANDOFF], stated: [BUDGET, README] }), '')
  const own = unmounted === null ? '' : (contextText(unmounted) ?? '')
  expect(own).toContain('- /rules/handoff/lead-handoff-budget (now 9000 of 8000 bytes, over budget)\n')
  expect(own).toContain('- /rules/evals/budget on evals/*.json, suites/*.json\n')
})

test('a rule with more than five path patterns shows five and counts the rest', () => {
  const wide = { ...README, paths: ['a/*', 'b/*', 'c/*', 'd/*', 'e/*', 'f/*', 'g/*'] }
  const five = { ...README, rule: '/rules/example/five', paths: ['a/*', 'b/*', 'c/*', 'd/*', 'e/*'] }
  const checked = parseCheck(ROOT, 0, report({ measured: [], stated: [wide, five] }), '')
  expect(checked === null ? null : contextText(checked)).toContain(
    '- /rules/example/readme on a/*, b/*, c/*, d/*, e/* and 2 more\n' + '- /rules/example/five on a/*, b/*, c/*, d/*, e/*',
  )
})

const OWED = {
  rule: '/rules/crumbkit/docs-owed-9',
  requirement: 'The merge of #9 owes a docs sweep.',
  files: 1,
  paths: [],
  purpose: 'p',
  kind: 'obligation',
  close:
    'Once the work this obligation names is committed, delete it with ' +
    "`board rm /rules/crumbkit/docs-owed-9 -m '<message naming the work>'`; merging the work does not clear it.",
}

test('the context block marks an obligation as one and leaves its close line to the edit row', () => {
  const checked = parseCheck(ROOT, 0, report({ measured: [], stated: [{ ...OWED, paths: ['docs/**'] }, README] }), '')
  const text = checked === null ? null : contextText(checked)
  expect(text).toContain('- /rules/crumbkit/docs-owed-9 on docs/** (obligation)\n' + '- /rules/example/readme on README.md, docs/*.md')
  expect(text).not.toContain(OWED.close)
  expect(text).toMatch(/docs\/\*\.md$/)
})

test('a version rule with pins behind and a budget over its max with an unreadable file say so in the block', () => {
  const behind = { ...RUST, behind: [{ file: '/r/rust-toolchain.toml', line: 2, found: '1.98.0' }] }
  const unread = { ...DOCS, used: 300, unreadable: [{ file: '/r/AGENTS.md', code: 'board::path::shadowed' }] }
  const checked = parseCheck(ROOT, 0, report({ passed: false, measured: [unread], versions: [behind], stated: [] }), '')
  expect(checked === null ? null : contextText(checked)).toContain(
    '- /rules/crumbkit/docs-1 (now 300 of 200 words, over budget, 1 unreadable)\n' +
      '- /rules/toolchains/rust (now 1 older than 1.99.1)',
  )
})

test('the context block prints each rules.check warning with its code, even beside no rules', () => {
  const warning = {
    code: 'board::ref::unreadable',
    detail: 'the control /rules/owed names /vendor/x through a mount Board could not read, so it is still owed; do not delete it',
  }
  const checked = parseCheck(ROOT, 0, report({ passed: false, measured: [], stated: [README], warnings: [warning] }), '')
  expect(checked === null ? null : contextText(checked)).toContain(
    '- /rules/example/readme on README.md, docs/*.md\n\n' +
      'Board warns about these rules:\n' +
      `- board::ref::unreadable: ${warning.detail}`,
  )
  const alone = parseCheck(ROOT, 0, report({ passed: false, measured: [], stated: [], warnings: [warning] }), '')
  expect(alone === null ? null : contextText(alone)).toBe(
    `${INTRO}\n\n` +
      'Board warns about rules it could not fully check:\n' +
      `- board::ref::unreadable: ${warning.detail}`,
  )
  const plain = parseCheck(ROOT, 0, report({ measured: [], stated: [README] }), '')
  expect(plain === null ? null : contextText(plain)).not.toContain('Board warns')
  expect(sameRules(checked, plain)).toBe(false)
  expect(freshText(checked, ROOT)).toContain(`Board warns about these rules:\n- board::ref::unreadable: ${warning.detail}`)
  expect(freshText(alone, ROOT)).toBe(
    `The rules check for ${ROOT} has answered since this session started: no rules apply to its files.\n\n` +
      'Board warns about rules it could not fully check:\n' +
      `- board::ref::unreadable: ${warning.detail}`,
  )
})

test('parseCheck shows a zero rule with its measures and run age', () => {
  const zero = (fields: object) => ({
    rule: '/rules/old-path',
    requirement: 'Delete the old path once nothing uses it.',
    suite: '/suites/old-path-users',
    run: '/suites/old-path-users/runs/7',
    age_s: 72000,
    measures: [{ name: 'remaining', value: 3 }, { name: 'unknown', value: 0 }],
    state: 'not_zero',
    kind: 'standing',
    show: 'failing',
    ...fields,
  })
  const passing = zero({ rule: '/rules/old-flag', measures: [{ name: 'remaining', value: 0 }], state: 'zero', age_s: 600 })
  const missing = zero({ rule: '/rules/old-api', run: null, age_s: null, measures: [{ name: 'remaining', value: null }], state: 'unreadable', code: 'runs::suite::not_found' })
  const checked = parseCheck(ROOT, 0, report({ passed: false, measured: [], zeros: [zero({}), passing, missing], stated: [] }), '')
  expect(checked === null ? null : contextText(checked)).toContain(
    '- /rules/old-path (now remaining 3, unknown 0 in /suites/old-path-users/runs/7, 20 h old)\n' +
      '- /rules/old-flag (now remaining 0 in /suites/old-path-users/runs/7, 10 min old)\n' +
      '- /rules/old-api (now /suites/old-path-users unreadable: runs::suite::not_found)',
  )
})

test('rules.check marks a rule with no checker as described, and rules.for-path, which gives no state, marks none', () => {
  const rules = parseForPath(0, report({ rules: [DESCRIBED, README] })) ?? []
  expect(rules.map(r => r.described ?? false)).toEqual([false, false])
  const checked = parseCheck(ROOT, 0, report({ measured: [], stated: [DESCRIBED, README] }), '')
  expect(checked?.kind === 'read' ? checked.rules.map(r => r.described ?? false) : []).toEqual([true, false])
})

test('output in the former names is refused: a check without rule fails, and a for-path without rules reads as nothing', () => {
  const former = { control: '/controls/example/readme', kind: 'standing', requirement: 'Keep it.', files: 3, paths: [], purpose: 'p' }
  expect(parseCheck(ROOT, 0, report({ measured: [], stated: [former] }), '')?.kind).toBe('failed')
  expect(parseForPath(0, report({ controls: [former] }))).toBeNull()
  expect(parseForPath(0, report({ rules: [former] }))).toBeNull()
})

test('a rule a mounted repository holds and a board rule that shadows one are read as any other rule', () => {
  const own = { ...README, rule: '/repos/crumbkit/rules/readme' }
  const shadowing = { ...OWED, shadows: '/repos/crumbkit/rules/docs-owed-9' }
  const checked = parseCheck(ROOT, 0, report({ measured: [], stated: [own, shadowing] }), '')
  expect(checked?.kind).toBe('read')
  expect(checked === null ? null : contextText(checked)).toContain('- /repos/crumbkit/rules/readme on README.md, docs/*.md')
  expect(parseForPath(0, report({ rules: [own, shadowing] }))?.map(r => r.rule)).toEqual([
    '/repos/crumbkit/rules/readme',
    '/rules/crumbkit/docs-owed-9',
  ])
})

test('a repository no board holds has no rules, and a check that fails is said plainly', () => {
  const missing = JSON.stringify({ schema: 'board/failure/v1', code: 'board::config::not_found', message: 'no board' })
  expect(parseCheck(ROOT, 1, missing, '')).toBeNull()
  const over = JSON.stringify({ schema: 'board/failure/v1', code: 'rules::rule::degraded', message: 'docs-1 is degraded' })
  expect(parseCheck(ROOT, 1, over, '')).toEqual({ kind: 'failed', root: ROOT, code: 'rules::rule::degraded', message: 'docs-1 is degraded' })
})

test('session start checks the repository root once, and the first message carries its rules as one block', async ($, on) => {
  const { clock, events } = engine(on, {})
  await start($, clock)
  const context = await $.prompt.context({ blocks: [{ name: 'claudeMd', text: 'instructions' }] })
  expect(events).toEqual(['check'])
  expect(context.blocks.map(b => b.name)).toEqual(['claudeMd', 'boardRules'])
  expect(context.blocks[1]?.text).toContain('/rules/example/readme')
})

const UPGRADING = JSON.stringify({
  schema: 'board/upgrade-check-report/v1',
  data: {
    steps: [{ command: 'board upgrade apply', why: 'this machine has left no note for Board 0.1.10; apply writes it' }],
    notes: [{ path: '/notes/2026-11-29-board-0.1.10-on-mini.md', blob: 'b1', date: '2026-11-29', text: '# Board 0.1.10 is installed on mini\n' }],
  },
  failures: [],
})

test('the first message carries the upgrade block once per note, and a quiet check adds no block', async ($, on) => {
  const { clock, written } = engine(on, { upgrade: { exitCode: 0, stdout: UPGRADING } })
  await start($, clock)
  const context = await $.prompt.context({ blocks: [] })
  expect(context.blocks.map(b => b.name)).toEqual(['boardRules', 'boardUpgrade'])
  expect(context.blocks[1]?.text).toContain('`board upgrade apply`')
  expect(context.blocks[1]?.text).toContain('/notes/2026-11-29-board-0.1.10-on-mini.md: Board 0.1.10 is installed on mini')
  expect(JSON.parse(written[SHOWN] ?? '[]')).toEqual(['b1'])
})

test('a note this machine showed before is left out of the next session, and its step stays', async ($, on) => {
  const { clock } = engine(on, { upgrade: { exitCode: 0, stdout: UPGRADING }, shown: '["b1"]' })
  await start($, clock)
  const context = await $.prompt.context({ blocks: [] })
  const block = context.blocks.find(b => b.name === 'boardUpgrade')?.text ?? ''
  expect(block).toContain('`board upgrade apply`')
  expect(block).not.toContain('/notes/')
})

const RELEASED = JSON.stringify({
  schema: 'board/upgrade-check-report/v1',
  data: {
    source: false,
    machine: 'laptop',
    state: 'current',
    steps: [{ command: 'board upgrade apply', why: 'the board holds older schemas, which apply replaces' }],
    notes: [],
  },
  failures: [],
})

test('on a release build the start hook runs apply itself and the block gives its one line instead of the step', async ($, on) => {
  const { clock, events } = engine(on, { upgrade: { exitCode: 0, stdout: RELEASED } })
  await start($, clock)
  const context = await $.prompt.context({ blocks: [] })
  const block = context.blocks.find(b => b.name === 'boardUpgrade')?.text ?? ''
  expect(events).toContain('apply')
  expect(block).toContain('`board upgrade apply` ran at session start: raised min_board to 0.1.10; enabled rules; wrote /notes/')
  expect(block).not.toContain('- `board upgrade apply`:')
})

test('on a source build the start hook never runs apply, and the block names it as a step', async ($, on) => {
  const source = RELEASED.replace('"source":false', '"source":true')
  const { clock, events } = engine(on, { upgrade: { exitCode: 0, stdout: source } })
  await start($, clock)
  const context = await $.prompt.context({ blocks: [] })
  expect(events).not.toContain('apply')
  expect(context.blocks.find(b => b.name === 'boardUpgrade')?.text).toContain('- `board upgrade apply`:')
})

test('an apply the hook ran that fails names its code in the block', async ($, on) => {
  const refused = JSON.stringify({ code: 'board::put::stale', message: 'the config moved' })
  const { clock } = engine(on, { upgrade: { exitCode: 0, stdout: RELEASED }, apply: { exitCode: 1, stdout: refused } })
  await start($, clock)
  const context = await $.prompt.context({ blocks: [] })
  expect(context.blocks.find(b => b.name === 'boardUpgrade')?.text).toContain('failed with board::put::stale')
})

test('an upgrade check that fails names its code in the block', async ($, on) => {
  const refused = JSON.stringify({ code: 'board::upgrade::release_unreachable', message: 'offline' })
  const { clock } = engine(on, { upgrade: { exitCode: 1, stdout: refused } })
  await start($, clock)
  const context = await $.prompt.context({ blocks: [] })
  expect(context.blocks.find(b => b.name === 'boardUpgrade')?.text).toContain('board::upgrade::release_unreachable')
})

test('session start starts the speed check detached at the repository root, once', async ($, on) => {
  const { clock, detached } = engine(on, {})
  await start($, clock)
  expect(detached).toHaveLength(1)
  expect(detached[0]).toContain(`${SPEED_CHECK} in ${ROOT}`)
  expect(detached[0]).toContain('$HOME/.local/bin')
  expect(SPEED_CHECK).toMatch(/nohup board timing check --record.*setsid -f.*set -m/)
  expect(detached[0]).not.toContain('session=')
})

test('the speed check names the session the desktop app names, so a question it files says who asked', async ($, on) => {
  const { clock, detached } = engine(on, { host: 'local_0a1b-2c3d' })
  await start($, clock)
  expect(detached[0]).toContain(`session=local_0a1b-2c3d; PATH=`)
  expect(SPEED_CHECK).toContain('${session:+ --session $session}')
})

test('a host session id that is not a local_ id is not passed to the shell', async ($, on) => {
  const { clock, detached } = engine(on, { host: 'local_0a; rm -rf /' })
  await start($, clock)
  expect(detached).toHaveLength(1)
  expect(detached[0]).not.toContain('session=')
})

test('a speed check that cannot start is logged and the session starts with its rules', async ($, on) => {
  const { clock, events, logs } = engine(on, { speed: 'fails' })
  await start($, clock)
  expect(events).toEqual(['check'])
  expect(logs.some(log => log.startsWith('board: the speed check did not start'))).toBe(true)
})

test('with no board the first message carries no block', async ($, on) => {
  const missing = JSON.stringify({ schema: 'board/failure/v1', code: 'board::config::not_found', message: 'no board' })
  const { clock } = engine(on, { check: { exitCode: 1, stdout: missing } })
  await start($, clock)
  const context = await $.prompt.context({ blocks: [] })
  expect(context.blocks).toEqual([])
})

test('an edit of a file with a rule the session was not told about appends a row naming it before the edit runs', async ($, on) => {
  const { clock, events, appended } = engine(on, { forPath: { 'src/listing.rs': [PARSER] } })
  await start($, clock)
  await edit($, 'src/listing.rs')
  expect(events).toEqual(['check', `for-path ${ROOT}/src/listing.rs`, 'append', 'edit'])
  expect(appended).toEqual([
    `This board rule applies to ${ROOT}/src/listing.rs, which you are editing now. Follow each one in this ` +
      'edit and any that follows.\n\n- /rules/crumbkit/rust-10: A hand-written parser says what it misses.',
  ])
})

test('the row before an edit gives an obligation its close line and a standing rule none', async ($, on) => {
  const { clock, appended } = engine(on, { forPath: { 'docs/guide.md': [OWED, PARSER] } })
  await start($, clock)
  await edit($, 'docs/guide.md')
  expect(appended).toEqual([
    `These board rules apply to ${ROOT}/docs/guide.md, which you are editing now. Follow each one in this ` +
      'edit and any that follows.\n\n' +
      '- /rules/crumbkit/docs-owed-9: The merge of #9 owes a docs sweep.\n' +
      `  ${OWED.close}\n` +
      '- /rules/crumbkit/rust-10: A hand-written parser says what it misses.',
  ])
})

test('an edit of a file whose rule the block named appends the rule\'s requirement once, and a file is asked about once', async ($, on) => {
  const { clock, events, appended } = engine(on, { forPath: { 'AGENTS.md': [DOCS], 'src/listing.rs': [PARSER] } })
  await start($, clock)
  const context = await $.prompt.context({ blocks: [] })
  expect(context.blocks[0]?.text).toContain('- /rules/crumbkit/docs-1 (now 196 of 200 words)')
  await edit($, 'AGENTS.md')
  await edit($, 'AGENTS.md')
  await edit($, 'src/listing.rs')
  await edit($, 'src/listing.rs')
  expect(events).toEqual([
    'check',
    `for-path ${ROOT}/AGENTS.md`,
    'append',
    'edit',
    'edit',
    `for-path ${ROOT}/src/listing.rs`,
    'append',
    'edit',
    'edit',
  ])
  expect(appended[0]).toContain('- /rules/crumbkit/docs-1: AGENTS.md has at most 200 words.')
})

test('an edit of a file whose rule the block gave in full appends nothing, and its twin whose rule the block named by patterns appends it', async ($, on) => {
  const { clock, appended } = engine(on, {
    check: { exitCode: 0, stdout: report({ measured: [], stated: [SWEEP, README] }) },
    forPath: { 'docs/a.md': [SWEEP], 'README.md': [README] },
  })
  await start($, clock)
  const context = await $.prompt.context({ blocks: [] })
  expect(context.blocks[0]?.text).toContain('- /rules/crumbkit/docs-sweep: Sweep the docs for #12.')
  await edit($, 'docs/a.md')
  expect(appended).toHaveLength(0)
  await edit($, 'README.md')
  expect(appended).toHaveLength(1)
  expect(appended[0]).toContain('- /rules/example/readme: Keep the usage section of the README current.')
})

test('an edit of a board record file whose rule the block gave in full appends nothing, and a NotebookEdit of a ruled file appends its rule', async ($, on) => {
  const { clock, events, appended } = engine(on, {
    check: { exitCode: 0, stdout: report({ measured: [], stated: [BUDGET, README, MOUNTED] }) },
    forPath: { 'evals/trial.json': [BUDGET], 'notes/explore.ipynb': [PARSER] },
  })
  await start($, clock)
  await $.prompt.context({ blocks: [] })
  await $.tool.call({ tool: 'Write', file_path: `${ROOT}/evals/trial.json`, content: '{}' })
  expect(appended).toHaveLength(0)
  await $.tool.call({ tool: 'NotebookEdit', notebook_path: `${ROOT}/notes/explore.ipynb`, new_source: 'x' })
  await $.tool.call({ tool: 'NotebookEdit', notebook_path: '/tmp/scratch.ipynb', new_source: 'x' })
  expect(appended).toEqual([
    `This board rule applies to ${ROOT}/notes/explore.ipynb, which you are editing now. Follow each one in this ` +
      'edit and any that follows.\n\n- /rules/crumbkit/rust-10: A hand-written parser says what it misses.',
  ])
  expect(events).toEqual([
    'check',
    `for-path ${ROOT}/evals/trial.json`,
    'edit',
    `for-path ${ROOT}/notes/explore.ipynb`,
    'append',
    'edit',
    'edit',
  ])
})

test('a fresh check after the first message counts a rule it gives in full as told, and a rule it names by patterns as not', async ($, on) => {
  const { clock, appended } = engine(on, {
    now: AT,
    stored: { [REMEMBERED]: { [ROOT]: KEPT } },
    check: { exitCode: 0, stdout: report({ measured: [], stated: [SWEEP, README] }) },
    forPath: { 'docs/a.md': [SWEEP], 'README.md': [README] },
  })
  await begin($)
  await $.prompt.context({ blocks: [] })
  await clock.advance(0)
  expect(appended).toHaveLength(1)
  expect(appended[0]).toContain('- /rules/crumbkit/docs-sweep: Sweep the docs for #12.')
  await edit($, 'docs/a.md')
  expect(appended).toHaveLength(1)
  await edit($, 'README.md')
  expect(appended).toHaveLength(2)
})

test('a fresh check after the first message does not count its rules as told, so an edit still gives their requirement', async ($, on) => {
  const { clock, appended } = engine(on, { now: AT, stored: { [REMEMBERED]: { [ROOT]: KEPT } }, forPath: { 'AGENTS.md': [DOCS] } })
  await begin($)
  await $.prompt.context({ blocks: [] })
  await clock.advance(0)
  expect(appended).toHaveLength(1)
  await edit($, 'AGENTS.md')
  expect(appended).toHaveLength(2)
  expect(appended[1]).toContain('- /rules/crumbkit/docs-1: AGENTS.md has at most 200 words.')
})

test('the Rules button counts the rules, and a failed check shows its code in red', () => {
  const checked = parseCheck(ROOT, 0, CHECK, '')
  expect(checked === null ? null : rulesBadge(checked)).toEqual({ label: 'Rules 2', problem: false })
  expect(rulesBadge({ kind: 'failed', root: ROOT, code: 'rules::rule::degraded', message: 'm' })).toEqual({
    label: 'Rules: rules::rule::degraded',
    problem: true,
  })
  expect(rulesBadge({ kind: 'read', root: ROOT, rules: [] })).toBeNull()
})

test('the pane groups the rules as standing rules, obligations owed and budgets', () => {
  const checked = parseCheck(ROOT, 0, report({ measured: [DOCS], versions: [RUST], stated: [README, SWEEP] }), '')
  const grouped = checked?.kind === 'read' ? sections(checked.rules) : []
  expect(grouped.map(g => [g.heading, g.rules.map(c => c.rule)])).toEqual([
    ['Standing rules', ['/rules/toolchains/rust', '/rules/example/readme']],
    ['Obligations owed', ['/rules/crumbkit/docs-sweep']],
    ['Budgets', ['/rules/crumbkit/docs-1']],
  ])
})

test('the badges file lists each badge\'s label and command, and a malformed file says what is wrong', () => {
  expect(parseBadges(JSON.stringify({ badges: [{ label: ' Home ', argv: ['home-name', '--short'] }] }))).toEqual({
    badges: [{ label: 'Home', argv: ['home-name', '--short'] }],
  })
  expect(parseBadges(JSON.stringify({ badges: [] }))).toEqual({ badges: [] })
  expect(parseBadges('not json')).toEqual({ problem: 'is not a JSON object' })
  expect(parseBadges('{}')).toEqual({ problem: 'has no badges list' })
  expect(parseBadges(JSON.stringify({ badges: [{ label: 'Home', argv: ['x'] }, { label: '', argv: ['y'] }] }))).toEqual({
    problem: 'entry 2 needs a label and an argv of strings',
  })
  expect(parseBadges(JSON.stringify({ badges: [{ label: 'Home', argv: [] }] }))).toEqual({ problem: 'entry 1 needs a label and an argv of strings' })
  expect(parsePersonal(JSON.stringify({ personal: PERSONAL, boards: [] }))).toBe(PERSONAL)
  expect(parsePersonal('{}')).toBeNull()
})

test('a badge shows the first line of its output, and a command that fails or prints nothing shows no badge', () => {
  expect(badgeValue(0, 'work\nmore\n')).toEqual({ value: 'work' })
  expect(badgeValue(0, '  work  ')).toEqual({ value: 'work' })
  expect(badgeValue(0, '\nwork')).toEqual({ why: 'printed nothing on its first line' })
  expect(badgeValue(0, '')).toEqual({ why: 'printed nothing on its first line' })
  expect(badgeValue(1, 'work')).toEqual({ why: 'exited with status 1' })
})

test('the Board badge names the personal board as personal, and any other board by its directory', () => {
  const listing = (repository: string) => JSON.stringify({ schema: 'board/ls-report/v2', summary: { location: { repository } } })
  expect(boardName(0, listing(PERSONAL), PERSONAL)).toBe('personal')
  expect(boardName(0, listing(`${PERSONAL}/`), PERSONAL)).toBe('personal')
  expect(boardName(0, listing(`${PERSONAL}/team`), PERSONAL)).toBe('team')
  expect(boardName(0, listing(`${PERSONAL}/team`), null)).toBe('team')
  expect(boardName(1, JSON.stringify({ code: 'board::config::not_found', message: 'no board' }), PERSONAL)).toBeNull()
})

test('the band shows the configured badges, the Board badge and the Rules button, and the button opens the grouped pane', async ($, on) => {
  const config = JSON.stringify({ personal: PERSONAL })
  const badges = JSON.stringify({
    badges: [
      { label: 'Home', argv: ['home-name'] },
      { label: 'Broken', argv: ['broken'] },
      { label: 'Slow', argv: ['slow'] },
      { label: 'Quiet', argv: ['quiet'] },
    ],
  })
  const { clock, events, logs } = engine(on, {
    config,
    badges,
    commands: { 'home-name': 'work\n', broken: 'fails', slow: 'hangs', quiet: '' },
    repository: `${PERSONAL}/team`,
  })
  await start($, clock)
  expect(events.filter(e => e.startsWith('badge')).sort()).toEqual([
    `badge broken in ${ROOT}/src`,
    `badge home-name in ${ROOT}/src`,
    `badge quiet in ${ROOT}/src`,
    `badge slow in ${ROOT}/src`,
  ])
  // The test engine words the rejected run its own way, so the slow badge's reason is matched up to it.
  expect(logs.filter(l => l.includes('badge')).sort()).toEqual([
    'board: the Broken badge is hidden, because its command exited with status 1',
    'board: the Quiet badge is hidden, because its command printed nothing on its first line',
    expect.stringMatching(/^board: the Slow badge is hidden, because its command did not finish within 2000 ms: /),
  ])
  for (const surface of ['terminal', 'desktop'] as const) {
    const band = await $.ui.mount({ ...BAND, surface })
    const texts = (await band.findAll({ type: 'Text' })).map(t => t.text)
    expect(texts).toEqual(['Home', ' work ', 'Board', ' team ', '|'])
    expect((await band.find({ key: 'rules' }))?.text).toBe('Rules 2')
    await band.press({ key: 'rules' })
    await band.unmount()
    const pane = await $.ui.mount({ plugin: 'board-rules', surface, component: 'Pane', requestId: 'board-rules', props: PANE_PROPS })
    expect(await pane.find({ text: 'Rules on crumbkit' })).toBeDefined()
    expect(await pane.find({ text: 'Standing rules' })).toBeDefined()
    expect(await pane.find({ text: '/rules/example/readme: Keep the usage section of the README current.' })).toBeDefined()
    expect(await pane.find({ text: 'Obligations owed' })).toBeDefined()
    expect(await pane.find({ text: 'None.' })).toBeDefined()
    expect(await pane.find({ text: '/rules/crumbkit/docs-1: AGENTS.md has at most 200 words. (now 196 of 200 words)' })).toBeDefined()
    expect(await pane.find({ text: 'Editing a file adds a reminder with the requirement of each rule on that file, once per session.' })).toBeDefined()
    await pane.unmount()
  }
})

test('the pane lists an obligation under Obligations owed with its close line beneath it', async ($, on) => {
  const { clock } = engine(on, { repository: PERSONAL, check: { exitCode: 0, stdout: report({ measured: [], stated: [OWED] }) } })
  await start($, clock)
  for (const surface of ['terminal', 'desktop'] as const) {
    const pane = await $.ui.mount({ plugin: 'board-rules', surface, component: 'Pane', requestId: 'board-rules', props: PANE_PROPS })
    expect(await pane.find({ text: '/rules/crumbkit/docs-owed-9: The merge of #9 owes a docs sweep.' })).toBeDefined()
    expect(await pane.find({ text: `  ${OWED.close}` })).toBeDefined()
    await pane.unmount()
  }
})

test('the parts sit in their own slots in the band row', async ($, on) => {
  const { clock } = engine(on, { repository: PERSONAL, config: JSON.stringify({ personal: PERSONAL }) })
  await start($, clock)
  const band = await $.ui.mount({ ...BAND, surface: 'terminal' })
  const drawn = await band.drawn()
  const row = bandRows(drawn)[0]
  const keys = row !== undefined ? row.children?.map(c => (typeof c === 'object' && c.type === 'Box' ? c.props?.key : 'bar')) : []
  expect(keys).toEqual([SLOT.state, 'bar', SLOT.controls])
  expect((await band.findAll({ type: 'Text' })).map(t => t.text)).toEqual(['Board', ' personal ', '|'])
})

test('a badges file that is malformed or cannot be read is one red badge naming the file and the problem', async ($, on) => {
  const answers: Answers = { badges: '{"badges": "Home"}', repository: PERSONAL, config: JSON.stringify({ personal: PERSONAL }) }
  const { clock } = engine(on, answers)
  await start($, clock)
  const band = await $.ui.mount({ ...BAND, surface: 'terminal' })
  expect((await band.findAll({ type: 'Text' })).map(t => t.text)).toEqual([`${BADGES} has no badges list`, 'Board', ' personal ', '|'])
  await band.unmount()
  answers.badges = 'unreadable'
  await start($, clock)
  const again = await $.ui.mount({ ...BAND, surface: 'terminal' })
  // The test engine words the read's failure its own way; a session shows the file system's error.
  expect((await again.find({ type: 'Text' }))?.text?.startsWith(`${BADGES} could not be read: `)).toBe(true)
})

test('a failed check shows the Rules button in red with its code', async ($, on) => {
  const failed = JSON.stringify({ schema: 'board/failure/v1', code: 'rules::rule::degraded', message: 'docs-1 is degraded' })
  const { clock } = engine(on, { check: { exitCode: 1, stdout: failed } })
  await start($, clock)
  const band = await $.ui.mount({ ...BAND, surface: 'terminal' })
  expect((await band.find({ key: 'rules' }))?.text).toBe('Rules: rules::rule::degraded')
})

test('with no board and no configured badges the band draws nothing of the mod\'s', async ($, on) => {
  const missing = JSON.stringify({ schema: 'board/failure/v1', code: 'board::config::not_found', message: 'no board' })
  const { clock } = engine(on, { check: { exitCode: 1, stdout: missing } })
  await start($, clock)
  const band = await $.ui.mount({ ...BAND, surface: 'terminal' })
  expect(await band.find({ key: 'rules' })).toBeUndefined()
  expect(await band.findAll({ type: 'Text' })).toEqual([])
})

test('a compaction forgets the rows, so the next edit names its rule again', async ($, on) => {
  const { clock, appended } = engine(on, { forPath: { 'src/listing.rs': [PARSER] } })
  await start($, clock)
  await $.prompt.context({ blocks: [] })
  await edit($, 'src/listing.rs')
  await $.prompt.context({ blocks: [] })
  await edit($, 'src/listing.rs')
  expect(appended.length).toBe(2)
})

test('a subagent is told on its own, and a file outside the repository runs nothing', async ($, on) => {
  const { clock, events } = engine(on, { forPath: { 'src/listing.rs': [PARSER] } })
  await start($, clock)
  await edit($, 'src/listing.rs')
  await $.tool.call({ tool: 'Edit', file_path: `${ROOT}/src/listing.rs`, old_string: 'a', new_string: 'b', replace_all: false, agentId: 'a1' })
  await $.tool.call({ tool: 'Write', file_path: '/tmp/notes.md', content: 'x' })
  expect(events).toEqual(['check', `for-path ${ROOT}/src/listing.rs`, 'append', 'edit', 'append', 'edit', 'edit'])
})

test('a for-path run that fails lets the edit run and appends nothing', async ($, on) => {
  const { clock, events } = engine(on, { forPath: 'fails' })
  await start($, clock)
  await edit($, 'src/listing.rs')
  expect(events).toEqual(['check', 'edit'])
})

// What the mod remembers across sessions, and the starts that use it.

const AT = Date.UTC(2026, 10, 25, 1, 56)
const KEPT: Remembered = {
  at: AT,
  rules: [{ kind: 'standing', rule: '/rules/example/readme', requirement: 'Keep the usage section of the README current.', paths: ['README.md'] }],
  board: 'team',
}
const FAILED = JSON.stringify({ schema: 'board/failure/v1', code: 'board::query::timeout', message: 'the query ran longer than 1s' })

test('only a well-formed entry for the root is recalled, and the 16 newest roots are kept', () => {
  expect(recalled({ [ROOT]: KEPT }, ROOT)).toEqual(KEPT)
  expect(recalled({ [ROOT]: KEPT }, '/work/other')).toBeNull()
  expect(recalled({ [ROOT]: { ...KEPT, rules: [{ rule: 3 }] } }, ROOT)).toBeNull()
  const older = { ...KEPT, rules: [{ kind: 'standing', rule: '/rules/example/readme', requirement: 'Keep it.' }] }
  expect(recalled({ [ROOT]: older }, ROOT)).toEqual(older)
  expect(recalled({ [ROOT]: { ...KEPT, rules: [{ ...KEPT.rules[0], paths: [3] }] } }, ROOT)).toBeNull()
  const onRecords = { ...KEPT, rules: [{ ...KEPT.rules[0], records: true }] }
  expect(recalled({ [ROOT]: onRecords }, ROOT)).toEqual(onRecords)
  expect(recalled({ [ROOT]: { ...KEPT, rules: [{ ...KEPT.rules[0], records: 'yes' }] } }, ROOT)).toBeNull()
  expect(recalled({ [ROOT]: { ...KEPT, at: 'soon' } }, ROOT)).toBeNull()
  expect(recalled('not a map', ROOT)).toBeNull()
  const many = Object.fromEntries(Array.from({ length: REMEMBER_ROOTS }, (_, i) => [`/work/r${i}`, { ...KEPT, at: AT + i }]))
  const kept = remembering(many, ROOT, { ...KEPT, at: AT + 100 })
  expect(Object.keys(kept)).toHaveLength(REMEMBER_ROOTS)
  expect(kept['/work/r0']).toBeUndefined()
  expect(kept[ROOT]?.at).toBe(AT + 100)
  expect(remembering({ [ROOT]: KEPT, '/work/x': KEPT }, ROOT, null)).toEqual({ '/work/x': KEPT })
  expect(remembering('junk', ROOT, KEPT)).toEqual({ [ROOT]: KEPT })
})

test('the block names the time of a remembered check, and a pending check says the rules will follow', () => {
  expect(contextText({ kind: 'read', root: ROOT, rules: KEPT.rules, at: AT })).toContain(
    'These are from the check at 2026-11-25 01:56 UTC. A fresh check runs now, and this session is told if it finds other rules.',
  )
  expect(contextText({ kind: 'pending', root: ROOT })).toBe(
    `\`board call rules.check\` is still running for ${ROOT}. The rules on its files will follow in a message when it answers. ` +
      'Until then, run `board call rules.for-path --path <file>` in its directory before you edit a file.',
  )
  expect(rulesBadge({ kind: 'pending', root: ROOT })).toEqual({ label: 'Rules …', problem: false })
  expect(freshText(null, ROOT)).toBe(`The rules check for ${ROOT} has answered: no board holds it, so it has no rules.`)
  expect(freshText({ kind: 'read', root: ROOT, rules: [] }, ROOT)).toBe(
    `The rules check for ${ROOT} has answered since this session started: no rules apply to its files.`,
  )
})

test('a start with a remembered answer runs no board command before it returns, and the block carries the remembered rules', async ($, on) => {
  const { clock, events, store } = engine(on, { repository: PERSONAL, now: AT + 60_000, stored: { [REMEMBERED]: { [ROOT]: KEPT } } })
  await begin($)
  expect(events).toEqual([])
  const context = await $.prompt.context({ blocks: [] })
  expect(context.blocks[0]?.text).toMatch(/- \/rules\/example\/readme on README\.md$/)
  expect(context.blocks[0]?.text).not.toContain('Keep the usage section')
  expect(context.blocks[0]?.text).toContain('from the check at 2026-11-25 01:56 UTC')
  const band = await $.ui.mount({ ...BAND, surface: 'terminal' })
  expect((await band.findAll({ type: 'Text' })).map(t => t.text)).toEqual(['Board', ' team ', '|'])
  await band.unmount()
  await clock.advance(0)
  // The remembered rules differ from the fresh ones, so their row follows the check.
  expect(events).toEqual(['check', 'append'])
  const fresh = parseCheck(ROOT, 0, CHECK, '')
  expect(store[REMEMBERED]).toEqual({ [ROOT]: { at: AT + 60_000, rules: fresh?.kind === 'read' ? fresh.rules : [], board: 'board' } })
})

test('a fresh answer that names other rules appends one row with them; the same rules append nothing', async ($, on) => {
  const { clock, appended } = engine(on, { now: AT, stored: { [REMEMBERED]: { [ROOT]: KEPT } } })
  await begin($)
  await $.prompt.context({ blocks: [] })
  await clock.advance(0)
  expect(appended).toHaveLength(1)
  expect(appended[0]).toContain(`The rules check for ${ROOT} has answered since this session started, and these rules replace any listed before.`)
  expect(appended[0]).toContain('- /rules/crumbkit/docs-1 (now 196 of 200 words)')
  expect(appended[0]).toContain('`board call rules.for-path --path <file>`')
  expect(appended[0]).not.toContain('AGENTS.md has at most 200 words.')
  await begin($)
  await $.prompt.context({ blocks: [] })
  await clock.advance(0)
  expect(appended).toHaveLength(1)
})

const STALE =
  `The fresh rules check for ${ROOT} failed, so the rules from the check at 2026-11-25 01:56 UTC may be out of date: ` +
  'board::query::timeout: the query ran longer than 1s. Before you edit a file, run `board call rules.for-path --path <file>` in its directory.'

test('a fresh check that fails after the first message keeps the remembered rules, logs why and says so in one row', async ($, on) => {
  const { clock, appended, logs, store } = engine(on, { now: AT, check: { exitCode: 1, stdout: FAILED }, stored: { [REMEMBERED]: { [ROOT]: KEPT } } })
  await begin($)
  await $.prompt.context({ blocks: [] })
  await clock.advance(0)
  expect(appended).toEqual([STALE])
  expect(logs).toContain(
    `board: the rules check for ${ROOT} failed, so the session keeps the rules from the check at 2026-11-25 01:56 UTC: board::query::timeout: the query ran longer than 1s`,
  )
  const context = await $.prompt.context({ blocks: [] })
  expect(context.blocks[0]?.text).toContain('/rules/example/readme')
  expect(context.blocks[0]?.text).toContain(STALE)
  expect(context.blocks[0]?.text).not.toContain('A fresh check runs now')
  expect(store[REMEMBERED]).toEqual({ [ROOT]: KEPT })
})

test('a fresh check that fails before the first message appends nothing, and the block says the rules may be out of date', async ($, on) => {
  const { clock, appended } = engine(on, { now: AT, check: { exitCode: 1, stdout: FAILED }, stored: { [REMEMBERED]: { [ROOT]: KEPT } } })
  await start($, clock)
  const context = await $.prompt.context({ blocks: [] })
  expect(context.blocks[0]?.text).toContain('/rules/example/readme')
  expect(context.blocks[0]?.text).toContain(STALE)
  await clock.advance(0)
  expect(appended).toEqual([])
})

test('a fresh check that answers while the first block is built is not lost', async ($, on) => {
  const { clock, appended, release } = engine(on, { now: AT, check: 'held', stored: { [REMEMBERED]: { [ROOT]: KEPT } } })
  await start($, clock)
  const building = $.prompt.context({ blocks: [] })
  release({ exitCode: 0, stdout: CHECK })
  const context = await building
  await clock.advance(0)
  const told = [context.blocks[0]?.text ?? '', ...appended].join('\n')
  expect(told).toContain('- /rules/crumbkit/docs-1 (now 196 of 200 words)')
})

test('with nothing remembered a check slower than 5 seconds is said to be running, and its answer follows as one row', async ($, on) => {
  const { clock, appended, release, store } = engine(on, { now: AT, check: 'held' })
  const started = begin($)
  await clock.advance(0)
  await clock.advance(5_000)
  await started
  const context = await $.prompt.context({ blocks: [] })
  expect(context.blocks[0]?.text).toContain('is still running')
  release({ exitCode: 0, stdout: CHECK })
  await clock.advance(0)
  expect(appended).toHaveLength(1)
  expect(appended[0]).toContain('- /rules/example/readme on README.md, docs/*.md')
  expect(Object.keys(store[REMEMBERED] as object)).toEqual([ROOT])
})

test('with nothing remembered a failed check is said as today and nothing is stored', async ($, on) => {
  const { clock, store } = engine(on, { now: AT, check: { exitCode: 1, stdout: FAILED } })
  await start($, clock)
  const context = await $.prompt.context({ blocks: [] })
  expect(context.blocks[0]?.text).toContain('`board call rules.check` failed for')
  expect(store[REMEMBERED]).toBeUndefined()
})

test('a root no board holds any more is forgotten', async ($, on) => {
  const missing = JSON.stringify({ schema: 'board/failure/v1', code: 'board::config::not_found', message: 'no board' })
  const { clock, store } = engine(on, { now: AT, check: { exitCode: 1, stdout: missing }, stored: { [REMEMBERED]: { [ROOT]: KEPT, '/work/x': KEPT } } })
  await begin($)
  await clock.advance(0)
  expect(store[REMEMBERED]).toEqual({ '/work/x': KEPT })
})
