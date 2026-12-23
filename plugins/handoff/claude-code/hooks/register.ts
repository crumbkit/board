import type { EngineInterface, Register } from 'claude-code'

// One mod per session, no daemon. Each session measures itself after every
// turn (`session.measure`) and polls a trigger file every 30 seconds, so a
// session that is idle when another one notices the account's usage is told
// too. The files sit in the account's Claude config directory, which every
// session on that account shares and no other account does.

/** The context limit in tokens, and the share of the seven-day usage window, in percent, at which a session is told to hand off. */
type Limits = { contextTokens: number; usage: number }
export type Crossing = { key: string; why: string; window?: { kind: string; resetsAt: string | undefined } }
type Reading = { context: { tokens?: number }; rateLimits: readonly { kind: string; percentUsed: number; resetsAt?: string }[] }
/** `confirmed` is true only on a trigger written after `claude /usage` confirmed the figure; 0.1.8 and earlier never write it. */
type Trigger = { key: string; why: string; resetsAt?: string | undefined; at: string; confirmed?: boolean }
type Session = { cwd: string; asked: string[]; status: 'asked' | 'handed-off'; line?: string }

// The limits every session uses, fixed here; the mod reads no setting from the board.
export const DEFAULTS: Limits = { contextTokens: 280_000, usage: 97 }
// The key a context crossing is asked under. 0.1.1 and earlier used `context` for a share of the window, which load() drops.
const CONTEXT = 'context-tokens'
// The one usage window whose crossing asks for a handoff. The five-hour window resets too soon to hand off for.
const USAGE_WINDOW = 'seven_day'
const POLL_MS = 30_000
// A trigger whose window gave no reset time stops telling sessions after the longest window.
const NO_RESET_MS = 5 * 3_600_000
const MAX_LINES = 20
// A window clears its trigger only this many points under its share. Each session's reading comes from its own last
// response, so one that lags by a point or two must not clear a real crossing; a usage reset falls far below the share.
const CLEAR_MARGIN = 10
const SESSION_ID = /^[A-Za-z0-9_-]+$/
// A response's `seven_day` reading is not always the account's week: in December 2026 responses put windows that reset
// on the 20th, 23rd and 24th at 97-100% while `claude /usage` put the account's week, which reset on the 27th, near 70%.
// So a seven_day crossing asks for a handoff only once `claude /usage` confirms the account's figure. It runs with no
// settings, so no hook or plugin starts in it, and keeps no session on disk.
const USAGE_ARGS = ['-p', '/usage', '--setting-sources', '', '--no-session-persistence'] as const
// `claude /usage` took about 18 seconds on the owner's machine.
const USAGE_TIMEOUT_MS = 90_000
// After a check that does not confirm a crossing, the session waits this long before it runs `claude /usage` again.
const RECHECK_MS = 10 * 60_000

/** The account's seven-day usage in percent, from the all-models week line `claude /usage` prints, or undefined when it prints none. */
export function accountWeek(stdout: string): number | undefined {
  const line = /^Current week \(all models\): (\d+(?:\.\d+)?)% used/m.exec(stdout)
  return line === null ? undefined : Number(line[1])
}

/** A whole number with a comma every three digits: 280,000. */
const count = (n: number) => String(Math.round(n)).replace(/\B(?=(\d{3})+(?!\d))/g, ',')

/** Everything a measurement crosses: the context limit, then the seven-day usage window at or over its share. */
export function crossings(reading: Reading, limits: Limits): Crossing[] {
  const found: Crossing[] = []
  const tokens = reading.context.tokens
  if (tokens !== undefined && tokens >= limits.contextTokens) {
    found.push({ key: CONTEXT, why: `its context holds ${count(tokens)} tokens, at or over its limit of ${count(limits.contextTokens)}` })
  }
  for (const w of reading.rateLimits) {
    if (w.kind === USAGE_WINDOW && w.percentUsed >= limits.usage) found.push({ key: `${w.kind}@${w.resetsAt}`, why: `the ${w.kind} usage limit is ${w.percentUsed}% used`, window: { kind: w.kind, resetsAt: w.resetsAt } })
  }
  return found
}

/** The first crossing of a measurement, if any. */
export const crossing = (reading: Reading, limits: Limits): Crossing | undefined => crossings(reading, limits)[0]

/**
 * `text` as sh, bash, zsh and fish each read it back as one word, or undefined when it holds a control or format
 * character or U+2028 or U+2029, which a terminal would not show as typed, or a backtick, which would end a Markdown
 * code span around the line early. It quotes as Board's `command::word`
 * does: bare when it holds only ASCII letters, digits and `-_./:,=+@%` and starts with neither `=` nor `%`, else
 * between single quotes with each `'` and `\` outside them as `\'` and `\\`.
 */
export function shellWord(text: string): string | undefined {
  if (/[\p{Cc}\p{Cf}\u2028\u2029`]/u.test(text)) return undefined
  if (text === '') return "''"
  if (/^[\w@%+=:,./-]+$/.test(text) && !/^[=%]/.test(text)) return text
  return text.split(/(['\\])/).map(part => (part === "'" || part === '\\' ? `\\${part}` : part === '' ? '' : `'${part}'`)).join('')
}

/** The line that resumes a session: its directory and id, then its own handoff line when it wrote one. A directory that cannot print as one word leaves out the `cd`, and the comment says where to run it. */
export function resumeLine(id: string, cwd: string, handoff?: string): string {
  const dir = shellWord(cwd)
  const resume = dir === undefined ? `claude --resume ${id}  # in the session's directory` : `cd ${dir} && claude --resume ${id}`
  return `${resume}${handoff === undefined ? '' : `  # ${handoff}`}`
}

const iso = (ms: number) => new Date(ms).toISOString().replace(/\.\d{3}Z$/, 'Z')
const handoffLine = (answer: string) => answer.split('\n').map(l => l.trim()).filter(l => l.startsWith('handoff:')).at(-1)

const message = (why: string) =>
  `Account usage or your context is near its limit: ${why}. Load the handoff skill and follow its steps now, before anything else. ` +
  'Commit and push every branch in each checkout you used, record state in the board as the skill says ' +
  '(with `board call handoff.write` only where `board plugin list` shows the handoff plugin enabled), and end your reply with the one-line handoff ' +
  '(`handoff: <board path> — resume: <command>`) and then READY TO ARCHIVE.'

type Mem = {
  /** When this session may next run `claude /usage`, in clock milliseconds, and whether a run is under way. */
  nextCheck: number
  checking: boolean
  /** The unconfirmed triggers this session has logged, by key and time, so each is logged once. */
  ignored: Set<string>
  id: string | undefined
  loading: Promise<void> | undefined
  polling: boolean
  /** The session's own latest reading of each usage window kind: its percentUsed and when it was measured, held in memory only. */
  usage: Map<string, { percent: number; at: number }>
  cwd: string
  asked: Set<string>
  status: Session['status']
  line: string | undefined
}

async function dir($: EngineInterface) {
  const config = (await $.env.get('CLAUDE_CONFIG_DIR')) ?? `${(await $.env.get('HOME')) ?? ''}/.claude`
  return `${config}/board-handoff`
}

/** Whether the session `id` runs through compaction: a file named by its id in `compacts/`. Such a session is never told about its context. */
async function compacts($: EngineInterface, id: string | undefined) {
  if (id === undefined || !SESSION_ID.test(id)) return false
  try {
    await $.fs.read(`${await dir($)}/compacts/${id}`)
    return true
  } catch {
    return false
  }
}

/** Drops the context crossing a session was told about once it runs through compaction, so a usage crossing tells it. */
async function optedOut($: EngineInterface, mem: Mem) {
  if (!(await compacts($, mem.id))) return false
  if (mem.asked.delete(CONTEXT)) await save($, mem)
  return true
}

async function readJson<T>($: EngineInterface, path: string): Promise<T | undefined> {
  try {
    return JSON.parse(await $.fs.read(path)) as T
  } catch {
    return undefined
  }
}

async function save($: EngineInterface, mem: Mem) {
  const id = await $.session.id()
  if (!SESSION_ID.test(id)) return
  const session: Session = { cwd: mem.cwd, asked: [...mem.asked], status: mem.status, ...(mem.line === undefined ? {} : { line: mem.line }) }
  try {
    await $.fs.write(`${await dir($)}/sessions/${id}.json`, JSON.stringify(session))
  } catch (error) {
    $.ui.log(`handoff: could not write the session file: ${String(error)}`)
  }
}

/** Loads what the session's own file holds. /clear and /resume change the id without a session.start, so every hook calls this first. */
async function load($: EngineInterface, mem: Mem, id: string) {
  const earlier = SESSION_ID.test(id) ? await readJson<Session>($, `${await dir($)}/sessions/${id}.json`) : undefined
  // `context` is 0.1.1's key for a share of the window, which this version no longer measures.
  mem.asked = new Set((earlier?.asked ?? []).filter(key => key !== 'context'))
  mem.usage = new Map()
  mem.status = earlier?.status ?? 'asked'
  mem.line = earlier?.line
}

/** Loads what the session's own file holds. /clear and /resume change the id without a session.start, so every hook calls this first and waits for the load. */
async function sync($: EngineInterface, mem: Mem) {
  const id = await $.session.id()
  if (mem.loading === undefined || mem.id !== id) {
    mem.id = id
    mem.loading = load($, mem, id)
  }
  await mem.loading
}

/**
 * Records each new crossing; tells the session to hand off when it has not been told yet, its last handoff is done,
 * or it reached its context limit, which it is told about even after a usage prompt.
 * Memory is updated before the write, so a failed write still holds the key and the prompt still goes.
 */
async function ask($: EngineInterface, mem: Mem, found: readonly Crossing[]) {
  const fresh = found.filter(c => !mem.asked.has(c.key))
  if (fresh.length === 0) return
  const told = mem.asked.size === 0 || mem.status === 'handed-off' ? fresh[0] : fresh.find(c => c.key === CONTEXT)
  for (const c of fresh) mem.asked.add(c.key)
  if (told !== undefined) mem.status = 'asked'
  await save($, mem)
  if (told !== undefined) void $.prompt.submit({ text: message(told.why) })
}

/** The time after which a trigger tells no session. */
type Check = { kind: 'known'; percent: number } | { kind: 'unknown'; reason: string }

/**
 * The account's seven-day usage as `claude /usage` reports it, or unknown with the reason. A host such as T3 Code may
 * start Claude Code with a PATH that lacks `claude`, so when the bare name cannot start it runs `$HOME/.local/bin/claude`,
 * where Claude Code's installer puts it.
 */
async function accountUsage($: EngineInterface): Promise<Check> {
  const home = await $.env.get('HOME')
  const executables = home === undefined ? ['claude'] : ['claude', `${home}/.local/bin/claude`]
  let failure = ''
  for (const executable of executables) {
    let run
    try {
      run = await $.process.run([executable, ...USAGE_ARGS], { timeoutMs: USAGE_TIMEOUT_MS })
    } catch (error) {
      failure = String(error)
      continue
    }
    if (run.exitCode !== 0) return { kind: 'unknown', reason: `\`claude /usage\` exited with code ${run.exitCode}` }
    const percent = accountWeek(run.stdout)
    return percent === undefined ? { kind: 'unknown', reason: '`claude /usage` printed no all-models week' } : { kind: 'known', percent }
  }
  return { kind: 'unknown', reason: `\`claude /usage\` could not run: ${failure}` }
}

/**
 * Keeps a usage crossing only when `claude /usage` puts the account at or over the share, and states that figure as its
 * reason. Otherwise it drops the crossing and logs why: the account's figure is lower, or unknown. A run under way, or
 * one less than RECHECK_MS after a check that did not confirm, drops the crossing without a run.
 */
async function confirm($: EngineInterface, mem: Mem, found: Crossing[], reading: Reading, limits: Limits): Promise<Crossing[]> {
  const usage = found.filter(c => c.window !== undefined)
  if (usage.length === 0) return found
  const rest = found.filter(c => c.window === undefined)
  const now = await $.clock.now()
  if (mem.checking || now < mem.nextCheck) return rest
  mem.checking = true
  let check: Check
  try {
    check = await accountUsage($)
  } finally {
    mem.checking = false
  }
  if (check.kind === 'known' && check.percent >= limits.usage) {
    const why = `the account's seven-day usage is ${check.percent}% used, as \`claude /usage\` reported it`
    return [...rest, ...usage.map(c => ({ ...c, why }))]
  }
  mem.nextCheck = now + RECHECK_MS
  if (check.kind === 'known') {
    const response = reading.rateLimits.find(w => w.kind === USAGE_WINDOW)?.percentUsed
    $.ui.log(`handoff: a response put the ${USAGE_WINDOW} window at ${response}% used, but \`claude /usage\` puts the account's seven-day usage at ${check.percent}%; no handoff asked`)
  } else {
    $.ui.log(`handoff: the account's seven-day usage is unknown: ${check.reason}; no handoff asked`)
  }
  return rest
}

const expiry = (trigger: Trigger) => (trigger.resetsAt === undefined ? Date.parse(trigger.at) + NO_RESET_MS : Date.parse(trigger.resetsAt))
/** The window kind a usage key names: `seven_day` in `seven_day@<resetsAt>`. */
const kindOf = (key: string): string => key.split('@')[0] ?? key

/**
 * For each usage window the reading puts CLEAR_MARGIN points under its share, expires a live trigger of that kind and re-arms the session.
 * A usage reset lowers percentUsed but keeps resetsAt, so the trigger would otherwise tell sessions until the old reset.
 * It matches on the kind alone, so a reset that also moves resetsAt clears the trigger too.
 */
async function rearm($: EngineInterface, mem: Mem, reading: Reading, limits: Limits) {
  const under = new Map(reading.rateLimits.filter(w => w.percentUsed < limits.usage - CLEAR_MARGIN).map(w => [w.kind, w.percentUsed]))
  if (under.size === 0) return
  const path = `${await dir($)}/trigger.json`
  const trigger = await readJson<Trigger>($, path)
  const now = await $.clock.now()
  if (typeof trigger?.key === 'string' && under.has(kindOf(trigger.key)) && expiry(trigger) > now) {
    const cleared: Trigger = { key: trigger.key, why: `the ${kindOf(trigger.key)} usage limit fell to ${under.get(kindOf(trigger.key))}% used`, resetsAt: iso(now), at: iso(now) }
    try {
      await $.fs.write(path, JSON.stringify(cleared))
    } catch (error) {
      $.ui.log(`handoff: could not clear the trigger: ${String(error)}`)
    }
  }
  const stale = [...mem.asked].filter(key => under.has(kindOf(key)))
  if (stale.length === 0) return
  for (const key of stale) mem.asked.delete(key)
  await save($, mem)
}

export const register: Register = (on) => {
  const mem: Mem = {
    nextCheck: 0,
    checking: false,
    ignored: new Set(),
    id: undefined,
    loading: undefined,
    polling: false,
    usage: new Map(),
    cwd: '',
    asked: new Set(),
    status: 'asked',
    line: undefined,
  }
  on('session.start', async ($, e, next) => {
    mem.cwd = e.cwd
    await sync($, mem)
    await $.command.register({ name: 'handoff-lines', description: 'Print the resume line of each session on this account that was told to hand off' })
    await $.command.register({ name: 'handoff-compacts', description: 'Never tell this session to hand off for its context; it still hands off for account usage' })
    if (mem.polling) return next(e)
    mem.polling = true
    $.clock.every(POLL_MS, async () => {
      await sync($, mem)
      const trigger = await readJson<Trigger>($, `${await dir($)}/trigger.json`)
      // A session running an earlier version may leave a trigger for the five-hour window, which asks for no handoff.
      if (typeof trigger?.key !== 'string' || kindOf(trigger.key) !== USAGE_WINDOW) return
      if (!(expiry(trigger) > (await $.clock.now()))) {
        // An expired trigger re-arms its key, so an idle session is told again if the window crosses again.
        if (mem.asked.delete(trigger.key)) await save($, mem)
        return
      }
      // A trigger no `claude /usage` check confirmed, such as one a session on 0.1.8 or earlier wrote from a response's
      // reading, holds a figure that may not be the account's, so it tells no session.
      if (trigger.confirmed !== true) {
        const seen = `${trigger.key} ${trigger.at}`
        if (!mem.ignored.has(seen)) {
          mem.ignored.add(seen)
          $.ui.log('handoff: a seven_day trigger that no `claude /usage` check confirmed was ignored')
        }
        return
      }
      // A session whose own reading of the window is newer than the trigger and under the share is not told: the trigger
      // is stale for it. Its next reading at or over the share tells it and writes a fresh trigger. A reading older than
      // the trigger, as an idle session's is, does not hold the trigger back.
      const own = mem.usage.get(kindOf(trigger.key))
      if (own !== undefined && own.at > Date.parse(trigger.at) && own.percent < DEFAULTS.usage) return
      // An opt-out written since the last measure, by /handoff-compacts or from the shell, lets this trigger tell the session.
      await optedOut($, mem)
      await ask($, mem, [{ key: trigger.key, why: trigger.why }])
    })
    return next(e)
  })

  on('session.measure', async ($, e, next) => {
    await sync($, mem)
    const limits = DEFAULTS
    const now = await $.clock.now()
    for (const w of e.rateLimits) mem.usage.set(w.kind, { percent: w.percentUsed, at: now })
    // Claude Code leaves `context.tokens` out only before the session has used any input tokens, such as just after
    // /clear; such a payload is no reading, so it makes no context check and re-arms nothing.
    const tokens = (await optedOut($, mem)) ? undefined : e.context.tokens
    const reading: Reading = { context: tokens === undefined ? {} : { tokens }, rateLimits: e.rateLimits }
    // A count back under the limit (after /compact) re-arms the context prompt.
    if (mem.asked.has(CONTEXT) && tokens !== undefined && tokens < limits.contextTokens) mem.asked.delete(CONTEXT)
    await rearm($, mem, reading, limits)
    const fresh = await confirm($, mem, crossings(reading, limits).filter(c => !mem.asked.has(c.key)), reading, limits)
    for (const c of fresh) {
      if (c.window === undefined) continue
      const trigger: Trigger = { key: c.key, why: c.why, at: iso(await $.clock.now()), ...(c.window.resetsAt === undefined ? {} : { resetsAt: c.window.resetsAt }), confirmed: true }
      try {
        await $.fs.write(`${await dir($)}/trigger.json`, JSON.stringify(trigger))
      } catch (error) {
        $.ui.log(`handoff: could not write the trigger: ${String(error)}`)
      }
    }
    await ask($, mem, fresh)
    return next(e)
  })

  // The first turn of a told session that ends with a handoff line is its handoff; an aborted turn is not.
  on('turn.complete', async ($, e, next) => {
    const result = await next(e)
    await sync($, mem)
    const handoff = handoffLine(e.answer)
    if (e.agentId !== undefined || e.isAborted || mem.status !== 'asked' || mem.asked.size === 0 || handoff === undefined) return result
    mem.status = 'handed-off'
    mem.line = resumeLine(await $.session.id(), mem.cwd, handoff)
    $.ui.log(`handoff: ${mem.line}`)
    await save($, mem)
    return result
  })

  on('command.run', { command: 'handoff-compacts' }, async ($) => {
    const id = await $.session.id()
    if (!SESSION_ID.test(id)) return { text: `The session id ${id} cannot name a file, so this session is still told about its context.` }
    const path = `${await dir($)}/compacts/${id}`
    try {
      await $.fs.write(path, '')
    } catch (error) {
      return { text: `Could not write ${path}: ${String(error)}` }
    }
    await sync($, mem)
    await optedOut($, mem)
    return { text: `This session runs through compaction: it is no longer told to hand off for its context, and is still told for account usage. Delete ${path} to undo.` }
  })

  on('command.run', { command: 'handoff-lines' }, async ($, e, next) => {
    const folder = `${await dir($)}/sessions`
    let names: string[] = []
    try {
      names = (await $.fs.list(folder)).filter(entry => entry.name.endsWith('.json') && SESSION_ID.test(entry.name.slice(0, -5))).sort((a, b) => a.mtimeMs - b.mtimeMs).map(entry => entry.name)
    } catch {
      // no session was told yet
    }
    const lines: string[] = []
    for (const name of names.slice(-MAX_LINES)) {
      const session = await readJson<Session>($, `${folder}/${name}`)
      lines.push(session?.line ?? `${resumeLine(name.slice(0, -5), session?.cwd ?? '.')}  # not handed off yet`)
    }
    if (names.length > MAX_LINES) lines.push(`(${names.length - MAX_LINES} more session files not shown)`)
    return { text: lines.length === 0 ? 'No session has been told to hand off.' : lines.join('\n') }
  })
}
