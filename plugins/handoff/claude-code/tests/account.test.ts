import { expect, mock, test } from 'claude-code/testing'
import type { On } from 'claude-code'

import { authStatus } from '../hooks/account'

// These prove that each usage figure the mod reports names the Claude account
// `claude auth status --json` printed before and after `claude /usage`, that
// only the email and plan are written, and that a figure read while the
// account changed asks no handoff. `claude` is stood in by the process hook.

const NOW = Date.UTC(2026, 10, 19, 9, 0, 0)
const STATE = '/home/user/.claude/board-handoff'
const SEVEN = '2026-11-24T00:00:00Z'
const ORG_A = '0a1b2c3d-org-a'
const ORG_B = '4e5f6a7b-org-b'
const whole = { stderr: '', isStdoutTruncated: false, isStderrTruncated: false }

/** What `claude auth status --json` prints, with the keys Claude Code 2.1.358 prints and a token-like field it does not. */
const status = (email: string, orgId: string, planTier = 'max_20x') =>
  JSON.stringify({ loggedIn: true, authMethod: 'claude.ai', apiProvider: 'firstParty', email, orgId, orgName: 'Example org', subscriptionType: 'max', planTier, storedLoginOrganizationUuid: orgId, token: 'not-a-real-token' })

const usageText = (percent: number) => `Current week (all models): ${percent}% used · day 2 of 7 · resets Dec 27 at 5am (Europe/London)\n`

/** Stands in for `claude`: each `auth status` takes the next answer (the last one repeats), and `/usage` prints `percent`. */
function host(on: On, auth: (string | 'fails')[], percent = 98, disk = new Map<string, string>()) {
  const submitted: string[] = []
  const logs: string[] = []
  const runs: string[][] = []
  let asked = 0
  on('process.run', (_, e) => {
    runs.push([...e.argv])
    if (e.argv[1] === 'auth') {
      const answer = auth[Math.min(asked++, auth.length - 1)]!
      if (answer === 'fails') return { value: { exitCode: 1, stdout: '', ...whole, stderr: 'not signed in' } }
      return { value: { exitCode: 0, stdout: answer, ...whole } }
    }
    return { value: { exitCode: 0, stdout: usageText(percent), ...whole } }
  })
  on('fs.write', (_, e) => (disk.set(e.path, e.text), { value: undefined }))
  on('fs.read', (_, e) => {
    const text = disk.get(e.path)
    if (text === undefined) throw new Error('missing')
    return { value: text }
  })
  on('prompt.submit', (_, e) => (submitted.push(e.text), { text: e.text }))
  on('ui.log', (_, e) => (logs.push(e.text), { value: undefined }))
  on('command.register', () => ({ value: { command: 'handoff-lines' } }))
  on('session.id', () => ({ value: 's1' }))
  on('session.start', (_, e) => ({ cwd: e.cwd }))
  on('session.measure', (_, e) => ({ changed: e.changed }))
  mock.env(on, { HOME: '/home/user' })
  return { disk, submitted, logs, runs }
}

const usage = (seven: number) => ({
  context: { window: 1_000_000, tokens: 10_000, percent: 1 },
  rateLimits: [{ kind: 'seven_day', percentUsed: seven, resetsAt: SEVEN }],
  changed: ['context' as const],
})

async function measure($: any, seven: number) {
  await $.session.start({ cwd: '/work/a', surface: 'terminal', isInteractive: true })
  await $.session.measure(usage(seven))
}

const trigger = (disk: Map<string, string>) => JSON.parse(disk.get(`${STATE}/trigger.json`)!)

test('authStatus keeps only the email, organisation id and plan tier, and reads nothing from a signed-out or garbled output', () => {
  expect(authStatus(status('owner@example.com', ORG_A))).toEqual({ email: 'owner@example.com', orgId: ORG_A, planTier: 'max_20x' })
  expect(Object.keys(authStatus(status('owner@example.com', ORG_A))!).sort()).toEqual(['email', 'orgId', 'planTier'])
  expect(authStatus(JSON.stringify({ loggedIn: false }))).toBeUndefined()
  expect(authStatus(JSON.stringify({ loggedIn: true, orgId: ORG_A }))).toBeUndefined()
  expect(authStatus('Not logged in\n')).toBeUndefined()
  expect(authStatus('null')).toBeUndefined()
})

test('a confirmed 98% crossing names the account and its plan in the prompt and the trigger, and writes the organisation id nowhere', async ($, on) => {
  mock.clock(on, { now: NOW })
  const { disk, submitted, logs, runs } = host(on, [status('owner@example.com', ORG_A)])
  await measure($, 98)

  const why = 'the seven-day usage of owner@example.com (max_20x) is 98% used, as `claude /usage` reported it'
  expect(runs).toEqual([
    ['claude', 'auth', 'status', '--json'],
    ['claude', '-p', '/usage', '--setting-sources', '', '--no-session-persistence'],
    ['claude', 'auth', 'status', '--json'],
  ])
  expect(submitted).toHaveLength(1)
  expect(submitted[0]).toContain(why)
  expect(trigger(disk)).toEqual({ key: `seven_day@${SEVEN}`, why, resetsAt: SEVEN, at: '2026-11-19T09:00:00Z', confirmed: true, account: { email: 'owner@example.com', plan: 'max_20x' } })
  expect([...submitted, ...logs, ...disk.values()].join('\n')).not.toContain('org-a')
})

test('a reading of 99% that /usage puts at 74% is logged with the account it belongs to', async ($, on) => {
  mock.clock(on, { now: NOW })
  const { disk, submitted, logs } = host(on, [status('owner@example.com', ORG_A)], 74)
  await measure($, 99)

  expect(submitted).toEqual([])
  expect(disk.has(`${STATE}/trigger.json`)).toBe(false)
  expect(logs).toEqual(['handoff: a response put the seven_day window at 99% used, but `claude /usage` puts the seven-day usage of owner@example.com (max_20x) at 74%; no handoff asked'])
})

for (const [name, auth] of [
  ['fails', ['fails']],
  ['fails before /usage', ['fails', status('owner@example.com', ORG_A)]],
  ['fails after /usage', [status('owner@example.com', ORG_A), 'fails']],
] as const) {
  test(`when \`claude auth status\` ${name} the crossing is still asked, for an account the mod could not name, and the trigger has no account`, async ($, on) => {
    mock.clock(on, { now: NOW })
    const { disk, submitted } = host(on, [...auth])
    await measure($, 98)

    const why = 'the seven-day usage of an account the mod could not name is 98% used, as `claude /usage` reported it'
    expect(submitted).toHaveLength(1)
    expect(submitted[0]).toContain(why)
    expect(trigger(disk)).toEqual({ key: `seven_day@${SEVEN}`, why, resetsAt: SEVEN, at: '2026-11-19T09:00:00Z', confirmed: true })
  })
}

test('a reading that names no organisation is the same account as one with the same email that does', async ($, on) => {
  mock.clock(on, { now: NOW })
  const bare = JSON.stringify({ loggedIn: true, email: 'owner@example.com', planTier: 'max_20x' })
  const { submitted } = host(on, [status('owner@example.com', ORG_A), bare])
  await measure($, 98)

  expect(submitted).toHaveLength(1)
  expect(submitted[0]).toContain('the seven-day usage of owner@example.com (max_20x) is 98% used')
})

for (const [name, after] of [
  ['another email', status('other@example.com', ORG_B, 'pro')],
  ['the same email in another organisation', status('owner@example.com', ORG_B)],
] as const) {
  test(`when the account after /usage is ${name}, the figure is unknown: no prompt, no trigger, and the log says the account changed`, async ($, on) => {
    const clock = mock.clock(on, { now: NOW })
    const { disk, submitted, logs, runs } = host(on, [status('owner@example.com', ORG_A), after])
    await measure($, 98)

    expect(submitted).toEqual([])
    expect(disk.has(`${STATE}/trigger.json`)).toBe(false)
    expect(logs).toEqual(['handoff: the Claude account changed during the `claude /usage` check, so the seven-day usage is unknown; no handoff asked'])

    // The next check waits the usual ten minutes.
    await clock.advance(9 * 60_000)
    await $.session.measure(usage(98))
    expect(runs).toHaveLength(3)
    await clock.advance(60_000)
    await $.session.measure(usage(98))
    expect(runs).toHaveLength(6)
  })
}

test('a 0.1.10 trigger without an account still tells the other sessions as before', async ($, on) => {
  const clock = mock.clock(on, { now: NOW })
  const why = "the account's seven-day usage is 97% used, as `claude /usage` reported it"
  const disk = new Map([[`${STATE}/trigger.json`, JSON.stringify({ key: `seven_day@${SEVEN}`, why, resetsAt: SEVEN, at: '2026-11-19T09:00:00Z', confirmed: true })]])
  const { submitted } = host(on, [status('owner@example.com', ORG_A)], 98, disk)
  await $.session.start({ cwd: '/work/b', surface: 'terminal', isInteractive: true })

  await clock.advance(30_000)

  expect(submitted).toHaveLength(1)
  expect(submitted[0]).toContain(why)
})
