import { atom, read, update } from 'claude-code'
import type { EngineInterface, PluginOptions, Register } from 'claude-code'

import type { Started, Stop } from '../types'
import { actor, boardsMounting, repository, run } from './boards'
import type { Holder } from './boards'
import { dateOf, folderOf, markRecorded, pending, prune, record, shortHash } from './stops'
import type { Day } from './stops'

// A subagent that stops, or a task that is completed, is logged in a local
// file, and the first stop of a later day writes one run per board with the
// earlier day's counts. A pull request writes one decision through
// `board put`. Each is reported after the engine has answered, and a failure
// is logged, never thrown. One check runs first: in a board that takes
// decisions, `gh pr create` needs its reason before it runs, so the decision
// is written whole.

const started = atom({ plugin: 'board-runs', key: 'started' } as const, {} as Started)
const written = atom({ plugin: 'board-runs', key: 'written' } as const, 0)

// A put refused with one of these means the board does not take this record
// at all: no board here, or no plans plugin. Only the debug log says so.
const QUIET = ['board::config::not_found', 'board::record::unknown_type']
// Only to say in the debug log that a command that may open a pull request
// could not be read; `prCreates` decides whether one does.
const PR_CREATE = /\bgh\s+pr\s+create\b/
// Whether the board itself enables the plans plugin.
export const PLANS =
  "SELECT EXISTS (SELECT 1 FROM records r, json_each(r.body, '$.plugins') p " +
  "WHERE r.source = 'worktree' AND r.path = '.board/board.json' AND p.value = 'plans')"
// The flags with which `gh pr create` opens no pull request itself.
const NO_PR = ['--help', '-h', '--dry-run', '--web', '-w']
// Words that may stand before a command's name.
const BEFORE = ['if', 'then', 'elif', 'else', 'while', 'until', 'do', '!', '{', 'time', 'command', 'exec', 'env']
const FORM = "BOARD_WHY='<why this change>' BOARD_ALTERNATIVE='<an alternative you weighed>' gh pr create …"
// Each repository mount under /repos, here and in the boards mounted here, with
// its clone and whether that is a board that enables the plans plugin. An
// alias of a mount in another board is not in `mounts`. Only to tell whether
// `gh pr create` needs its reason; `boardsMounting` finds where it goes.
const MOUNTS =
  "SELECT e.logical, s.repository, EXISTS (SELECT 1 FROM records r, json_each(r.body, '$.plugins') p " +
  "WHERE r.source = m.target AND r.path = '.board/board.json' AND p.value = 'plans') " +
  'FROM mounts m JOIN entries e ON e.source = m.source AND e.path = m.path ' +
  "JOIN sources s ON s.source = m.target WHERE e.logical GLOB '/repos/*' ORDER BY e.logical"
const PR_URL = /^https:\/\/[^\s/]+\/[^\s/]+\/([^\s/]+)\/pull\/(\d+)$/

type Config = { board: string; suite: string; decisionsTemplate: string }
/** The board that mounts a pull request's repository: `root` as `-C` takes it, or none for the session's board, and the mount there. */
type Place = { root: string | undefined; mount: string }
type Unit = { kind: 'agent' | 'task'; id: string; agent: string | undefined; noun: string }
type Refused = { code: string; message: string }
/** The reason and the alternatives a `gh pr create` gives before `gh`. */
type Inputs = { why: string; alternatives: string[] }

/**
 * One simple command that runs `gh pr create`: the assignments before `gh`,
 * each name's values in order as the shell reads them; the names of those
 * whose value holds an expansion, such as `$X` or a backtick, which this
 * hook does not perform; and the words after `create`.
 */
export type PrCreate = { assigned: Record<string, string[]>; unexpanded: string[]; args: string[] }

/** A word as the shell reads it: its text with quotes removed, where its first quote or expansion starts, and whether it holds an expansion. */
type Word = { text: string; quoted: number; expands: boolean }

/**
 * Reads a Bash command as far as this hook needs: its simple commands, each
 * as its words, those inside a command substitution included. A quote, a
 * here-document's body and a comment are no command of their own. Throws on
 * an unterminated quote or substitution.
 */
class Shell {
  private i = 0
  private heredocs: { delimiter: string; strip: boolean }[] = []
  readonly commands: Word[][] = []
  constructor(private readonly s: string) {}

  /** Reads a list of commands to the end, or to the `)` that closes a substitution when `nested`, and records them. */
  list(nested = false) {
    const s = this.s
    let words: Word[] = []
    let depth = 0
    let target = false
    const end = () => {
      if (words.length > 0) this.commands.push(words)
      words = []
    }
    for (;;) {
      const c = s[this.i]
      if (c === undefined) {
        if (nested) throw new Error('unterminated command substitution')
        return end()
      }
      if (c === ' ' || c === '\t') this.i++
      else if (c === '\\' && s[this.i + 1] === '\n') this.i += 2
      else if (c === '\n') {
        this.i++
        end()
        this.bodies()
      } else if (c === '#') {
        while (this.i < s.length && s[this.i] !== '\n') this.i++
      } else if (c === ')') {
        this.i++
        end()
        if (nested && depth === 0) return
        depth--
      } else if (c === '(') {
        this.i++
        end()
        depth++
      } else if (c === '&' && s[this.i + 1] === '>') {
        this.i += 2
        while (s[this.i] === '>') this.i++
        target = true
      } else if (c === ';' || c === '|' || c === '&') {
        this.i++
        end()
      } else if (c === '<' && s[this.i + 1] === '<' && s[this.i + 2] !== '<') {
        this.i += 2
        const strip = s[this.i] === '-'
        if (strip) this.i++
        while (s[this.i] === ' ' || s[this.i] === '\t') this.i++
        this.heredocs.push({ delimiter: this.word().text, strip })
      } else if (c === '<' || c === '>') {
        while ('<>&|'.includes(s[this.i] ?? ' ')) this.i++
        target = true
      } else {
        const word = this.word()
        const descriptor = /^\d+$/.test(word.text) && word.quoted === Infinity && '<>'.includes(s[this.i] ?? ' ')
        if (target) target = false
        else if (!descriptor) words.push(word)
      }
    }
  }

  /** Skips the bodies of the here-documents whose operators the line just ended named. */
  private bodies() {
    for (const { delimiter, strip } of this.heredocs) {
      while (this.i < this.s.length) {
        const nl = this.s.indexOf('\n', this.i)
        const line = this.s.slice(this.i, nl < 0 ? undefined : nl)
        this.i = nl < 0 ? this.s.length : nl + 1
        if ((strip ? line.replace(/^\t+/, '') : line) === delimiter) break
      }
    }
    this.heredocs = []
  }

  private word(): Word {
    const s = this.s
    let text = ''
    let quoted = Infinity
    let expands = false
    const mark = () => {
      quoted = Math.min(quoted, text.length)
    }
    for (;;) {
      const c = s[this.i]
      if (c === undefined || ' \t\n;&|()<>'.includes(c)) return { text, quoted, expands }
      mark()
      if (c === "'") {
        const close = s.indexOf("'", this.i + 1)
        if (close < 0) throw new Error('unterminated quote')
        text += s.slice(this.i + 1, close)
        this.i = close + 1
      } else if (c === '"') {
        this.i++
        for (;;) {
          const d = s[this.i]
          if (d === undefined) throw new Error('unterminated quote')
          if (d === '"') break
          if (d === '\\' && '$`"\\\n'.includes(s[this.i + 1] ?? ' ')) {
            if (s[this.i + 1] !== '\n') text += s[this.i + 1]
            this.i += 2
          } else if (d === '$' || d === '`') {
            expands = true
            text += this.expansion()
          } else {
            text += d
            this.i++
          }
        }
        this.i++
      } else if (c === '\\') {
        if (s[this.i + 1] !== '\n') text += s[this.i + 1] ?? ''
        this.i += 2
      } else if (c === '$' || c === '`') {
        expands = true
        text += this.expansion()
      } else {
        if (quoted === text.length) quoted = Infinity
        text += c
        this.i++
      }
    }
  }

  /** Skips one expansion that starts at `$` or a backtick, and gives it as written. */
  private expansion(): string {
    const s = this.s
    const from = this.i
    const skip = (close: string, what: string) => {
      for (this.i++; s[this.i] !== close; this.i += s[this.i] === '\\' ? 2 : 1) {
        if (this.i >= s.length) throw new Error(`unterminated ${what}`)
      }
      this.i++
    }
    if (s[this.i] === '`') {
      skip('`', 'backquote')
      // The text between backquotes, with its escapes undone, is a command list.
      const inner = new Shell(s.slice(from + 1, this.i - 1).replace(/\\([$`\\])/g, '$1'))
      inner.list()
      this.commands.push(...inner.commands)
    } else if (s.startsWith('$((', this.i)) {
      let depth = 0
      for (this.i++; ; this.i++) {
        if (this.i >= s.length) throw new Error('unterminated arithmetic expansion')
        if (s[this.i] === '(') depth++
        if (s[this.i] === ')' && --depth === 0) break
      }
      this.i++
    } else if (s.startsWith('$(', this.i)) {
      this.i += 2
      this.list(true)
    } else if (s.startsWith('${', this.i)) {
      this.i++
      skip('}', 'parameter expansion')
    } else if (s.startsWith("$'", this.i)) {
      this.i++
      skip("'", 'quote')
    } else {
      this.i++
      const name = /^(?:[A-Za-z_]\w*|[0-9?#@*!$-])/.exec(s.slice(this.i))
      this.i += name?.[0].length ?? 0
    }
    return s.slice(from, this.i)
  }
}

/** Each simple command in `command` that runs `gh pr create`, in order. Throws when `command` cannot be read. */
export function prCreates(command: string): PrCreate[] {
  const shell = new Shell(command)
  shell.list()
  const found: PrCreate[] = []
  for (const words of shell.commands) {
    const assigned: Record<string, string[]> = {}
    const unexpanded: string[] = []
    let at = 0
    for (; at < words.length; at++) {
      const { text, quoted, expands } = words[at]!
      if (BEFORE.includes(text) && quoted === Infinity && !expands) continue
      const name = /^([A-Za-z_]\w*)=/.exec(text)
      if (name === null || name[0].length > quoted) break
      ;(assigned[name[1]!] ??= []).push(text.slice(name[0].length))
      if (expands && !unexpanded.includes(name[1]!)) unexpanded.push(name[1]!)
    }
    const [gh, pr, create, ...rest] = words.slice(at)
    const plain = (word: Word | undefined, text: string) => word !== undefined && !word.expands && word.text === text
    if (plain(gh, 'gh') && plain(pr, 'pr') && plain(create, 'create')) found.push({ assigned, unexpanded, args: rest.map(word => word.text) })
  }
  return found
}

/** The first simple command in `command` that runs `gh pr create` and opens a pull request itself. Throws when `command` cannot be read. */
export function prCreate(command: string): PrCreate | undefined {
  return prCreates(command).find(found => !found.args.some(arg => NO_PR.includes(arg)))
}

/** The reason and alternatives `create` gives, or what is wrong with them. */
function inputs({ assigned, unexpanded }: PrCreate): Inputs | string {
  const odd = unexpanded.filter(name => name === 'BOARD_WHY' || name === 'BOARD_ALTERNATIVE')
  if (odd.length > 0) return `${odd.join(' and ')} holds $ or a backtick, which the runs mod cannot expand`
  const why = assigned.BOARD_WHY?.at(-1)
  if (why === undefined) return 'BOARD_WHY is missing'
  if (why.trim() === '') return 'BOARD_WHY is empty'
  const alternatives = (assigned.BOARD_ALTERNATIVE ?? []).map(text => text.trim()).filter(text => text !== '')
  return { why: why.trim(), alternatives }
}

const refusal = (problem: string) =>
  `board-runs: ${problem}. The runs mod records each pull request as a decision, and needs its reason first. ` +
  `Write the reason, and each alternative you weighed, in single quotes before gh: ${FORM}. ` +
  'Give one BOARD_ALTERNATIVE for each alternative, or none. gh ignores these variables. ' +
  'A pull request you will close unmerged takes BOARD_THROWAWAY=1 before gh in place of a reason, and gets no decision.'

// The refusal of a reason whose first word is "throwaway" when the marker is missing.
const THROWAWAY =
  'board-runs: BOARD_WHY starts with "throwaway". Mark a pull request you will close unmerged with BOARD_THROWAWAY=1 before gh, ' +
  'and the runs mod writes no decision for it. When this one will merge, start its reason with another word.'
/** Whether `create` marks a pull request that will close unmerged. A value the hook cannot expand keeps its `$` or backtick, so it is never `1`. */
const throwaway = ({ assigned }: PrCreate) => assigned.BOARD_THROWAWAY?.at(-1) === '1'

/**
 * The pull request whose URL stands alone on a line of `stdout`, as
 * `gh pr create` prints it, with its repository's name and its number.
 * Undefined when there is none, or when lines name several.
 */
export function pullRequest(stdout: string): { url: string; repo: string; number: string } | undefined {
  const urls = new Set(stdout.split('\n').map(line => line.trim()).filter(line => PR_URL.test(line)))
  const [url = ''] = urls
  const match = PR_URL.exec(url)
  return match === null || urls.size > 1 ? undefined : { url, repo: match[1]!, number: match[2]! }
}

const iso = (ms: number) => new Date(ms).toISOString().replace(/\.\d{3}Z$/, 'Z')
const stamp = (ms: number) => iso(ms).replace(/[-:]/g, '')
const segment = (id: string) => id.toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '')

// The options' defaults are in plugin.json, which fills them in.
const config = (options: PluginOptions): Config => ({
  board: String(options.board ?? ''),
  suite: String(options.suite),
  decisionsTemplate: String(options.decisions_template),
})

const command = (board: string) => ['board', ...(board === '' ? [] : ['-C', board])]

/** `text` as a shell reads it back as one word. */
const word = (text: string) => (/^[\w@%+=:,./-]+$/.test(text) ? text : `'${text.replaceAll("'", `'\\''`)}'`)

/** Whether the board at `root` enables the plans plugin, without which it has no type for a decision. */
async function enablesPlans($: EngineInterface, root: string): Promise<boolean> {
  const ran = await run($, ['board', '-C', root, '--json', 'query', PLANS, '--all'])
  return ran.exitCode === 0 && (JSON.parse(ran.stdout) as { data: number[][] }).data[0]?.[0] === 1
}

/**
 * Where the decision for a pull request in the repository `wanted` goes. The
 * session's board, or the one the `board` option names, takes it when it
 * mounts the repository. Otherwise exactly one other board that mounts it and
 * enables the plans plugin must: `boardsMounting` says which boards are read.
 * Otherwise there is no place: `none` says why and where to log it, and
 * `boards` names the boards when several mount the repository.
 * Throws when the lookup fails or a command does not answer in time.
 */
async function placeOf(
  $: EngineInterface,
  board: string,
  wanted: string | undefined,
): Promise<Place | { none: string; to: 'debug' | 'transcript'; boards?: string[] }> {
  const { own, others, read } = await boardsMounting($, board || (await $.session.cwd()), wanted)
  if (own !== undefined) return { root: undefined, mount: own.mount }
  const taking: Holder[] = []
  for (const other of others) if (await enablesPlans($, other.root)) taking.push(other)
  const [first, ...more] = taking
  if (first === undefined) return { none: "no board found from this session mounts the pull request's repository", to: read === 0 ? 'debug' : 'transcript' }
  const roots = taking.map(({ root }) => root)
  if (more.length > 0) return { none: `${roots.join(' and ')} each mount the pull request's repository`, to: 'transcript', boards: roots }
  return first
}

/**
 * Whether `gh pr create` needs its reason here: the board enables the plans
 * plugin, or mounts at `/repos/<name>` a board that does. False on any
 * failure, such as no board or a query that does not answer in time.
 */
async function usesPlans($: EngineInterface, board: string): Promise<boolean> {
  try {
    const own = await run($, [...command(board), '--json', 'query', PLANS, '--all'])
    if (own.exitCode !== 0) return false
    if ((JSON.parse(own.stdout) as { data: number[][] }).data[0]?.[0] === 1) return true
    const listed = await run($, [...command(board), '--json', 'query', MOUNTS, '--all'])
    if (listed.exitCode !== 0) return false
    const rows = (JSON.parse(listed.stdout) as { data: [string, string, number][] }).data
    return rows.some(([path, , plans]) => plans === 1 && /^\/repos\/[^/]+$/.test(path))
  } catch {
    return false
  }
}

/** Runs `board put`; resolves the refusal's code and message, or undefined once written. */
async function put($: EngineInterface, board: string, path: string, body: object, expectNone = false): Promise<Refused | undefined> {
  const argv = [...command(board), '--json', 'put', path, ...(expectNone ? ['--expect', 'none'] : [])]
  const ran = await $.process.run(argv, { stdin: JSON.stringify(body) })
  if (ran.exitCode === 0) return undefined
  try {
    const failure = JSON.parse(ran.stdout) as Partial<Refused>
    return { code: failure.code ?? 'unknown', message: failure.message ?? ran.stderr.trim() }
  } catch {
    return { code: 'unknown', message: ran.stderr.trim() || `board exited with status ${ran.exitCode}` }
  }
}

async function counted($: EngineInterface, line: string) {
  $.ui.log(`board: ${line}`)
  const count = await update($, written, n => n + 1)
  $.ui.status(`board: ${count} record${count === 1 ? '' : 's'} this session`)
}

function refused($: EngineInterface, what: string, refusal: Refused) {
  const to = QUIET.includes(refusal.code) ? 'debug' : 'transcript'
  $.ui.log(`board: ${what}: ${refusal.code} ${refusal.message}`, { to })
}

// The boards and suites, as `<root><suite>`, whose suite this load has made
// sure exists. A reload asks again.
const suitesReady = new Set<string>()

async function begin($: EngineInterface, key: string) {
  const now = await $.clock.now()
  await update($, started, map => ({ ...map, [key]: now }))
}

/** The root of the board at `board`, or the session's when empty; undefined when that is no board. */
async function boardRoot($: EngineInterface, board: string): Promise<string | undefined> {
  const ran = await run($, ['git', '-C', board || (await $.session.cwd()), 'rev-parse', '--show-toplevel'])
  const root = ran.exitCode === 0 ? ran.stdout.trim() : ''
  return root !== '' && (await $.fs.exists(`${root}/.board/board.json`)) ? root : undefined
}

/**
 * Logs a delegated unit that stopped in a file of its own, then writes the
 * count of each earlier day of the same board that has none yet, and deletes
 * the old days already counted. Nothing of what the unit said is kept,
 * because it can name a repository that this board does not mount. A failure
 * is logged, never thrown.
 */
async function writeRun($: EngineInterface, { board, suite }: Config, unit: Unit) {
  let root: string
  let folder: string
  let finished: number
  try {
    finished = await $.clock.now()
    const key = `${unit.kind}:${unit.id}`
    const since = (await read($, started))[key]
    await update($, started, ({ [key]: _, ...rest }) => rest)
    const found = await boardRoot($, board)
    if (found === undefined) return $.ui.log(`board: no board found for the ${unit.noun}, so its stop was not logged`, { to: 'debug' })
    root = found
    folder = await folderOf($, root, suite)
    const stop: Stop = {
      kind: unit.kind === 'agent' ? 'subagent' : 'task',
      ...(unit.agent ? { agent: unit.agent } : {}),
      ...(since === undefined ? {} : { started: iso(since) }),
      finished: iso(finished),
      ...(since === undefined ? {} : { duration_s: Math.round((finished - since) / 1000) }),
    }
    await record($, folder, await $.session.id(), unit.id, stop)
  } catch (error) {
    return $.ui.log(`board: could not log the ${unit.noun}: ${String(error)}`)
  }
  const today = dateOf(finished)
  try {
    await writeDailies($, root, suite, await pending($, folder, today))
  } catch (error) {
    $.ui.log(`board: no daily count: ${String(error)}`)
  }
  try {
    await prune($, folder, today)
  } catch (error) {
    // A Claude Code older than 2.1.353 may have no $.fs.remove, and calling it
    // throws a TypeError; there the old days stay, and only the debug log says so.
    const to = error instanceof TypeError ? 'debug' : 'transcript'
    $.ui.log(`board: could not delete the stops of an old day: ${String(error)}`, { to })
  }
}

/**
 * Writes one run for each day in `days`, in the board at `root`, at
 * `<suite>/runs/<day>T000000Z-daily-<mac>`, where `<mac>` is a short hash of
 * the host name, so that two machines sharing a board write runs of their
 * own and the name is not published. A day is marked once its run is
 * written, or once Board answers that it exists; any other refusal leaves the
 * day for the next stop.
 */
async function writeDailies($: EngineInterface, root: string, suite: string, days: Day[]) {
  if (days.length === 0) return
  const host = await run($, ['hostname'])
  const name = host.exitCode === 0 ? host.stdout.trim() : ''
  if (name === '') return $.ui.log('board: hostname gave no name, so the daily counts wait for a later stop', { to: 'debug' })
  const mac = await shortHash(name)
  if (!suitesReady.has(`${root}${suite}`)) {
    const method = 'Each run counts the subagents and tasks that Claude Code sessions on one machine delegated in one UTC day.'
    const refusal = await put($, root, suite, { $type: 'runs/suite/v1', subjects: ['anthropics/claude-code'], method }, true)
    if (refusal !== undefined && refusal.code !== 'board::put::stale') return refused($, `no suite ${suite}`, refusal)
    suitesReady.add(`${root}${suite}`)
  }
  for (const day of days) {
    const from = Date.parse(`${day.date}T00:00:00Z`)
    const path = `${suite}/runs/${stamp(from)}-daily-${mac}`
    const run = {
      $type: 'runs/run/v1',
      suite,
      by: { program: 'claude-code' },
      started: iso(from),
      finished: iso(from + 86_400_000),
      scope: 'full',
      results: [],
      measures: { subagent_stops: day.subagentStops, task_completions: day.taskCompletions, duration_s: day.durationS },
      written_by: 'runs/daily-count',
    }
    const refusal = await put($, root, path, run, true)
    if (refusal !== undefined && refusal.code !== 'board::put::stale') {
      refused($, `no daily count for ${day.date}`, refusal)
      continue
    }
    await markRecorded($, day)
    if (refusal === undefined) await counted($, `recorded the daily count for ${day.date} as ${path}`)
  }
}

/**
 * Writes the decision for the pull request that the `gh pr create` begun at
 * `begun` printed, with the reason and alternatives `given`, or as a stub with
 * an empty `why` whose reason the agent is asked for. It goes to the board
 * `placeOf` finds, and nowhere when there is none. A failure is logged, never
 * thrown.
 */
async function stub(
  $: EngineInterface,
  { board, decisionsTemplate }: Config,
  stdout: string,
  begun: number,
  agentId: string | undefined,
  given: Inputs | undefined,
) {
  const what = given === undefined ? 'decision stub' : 'decision'
  const none = (why: string, to: 'debug' | 'transcript') => $.ui.log(`board: ${why}, so no ${what} was written`, { to })
  // The row goes to the agent that opened the pull request, a subagent or the main one.
  const tell = (text: string) =>
    $.session.append({ message: { type: 'user', content: [{ type: 'text', text }] }, ...(agentId === undefined ? {} : { agentId }) })
  // True from when a pull request was found until the decision is handed to `board put`.
  let looking = false
  try {
    const pr = pullRequest(stdout)
    if (pr === undefined) return none('gh pr create printed no single pull request URL on a line of its own', 'debug')
    looking = true
    const view = await run($, ['gh', 'pr', 'view', pr.url, '--json', 'title,createdAt'])
    const { title = '', createdAt = '' } = view.exitCode === 0 ? (JSON.parse(view.stdout) as { title?: string; createdAt?: string }) : {}
    if (title.trim() === '') return none('gh pr view gave no title for the pull request', 'transcript')
    // GitHub gives whole seconds. Another command may have printed an older URL.
    if (!(Date.parse(createdAt) >= Math.floor(begun / 1000) * 1000)) return none('the pull request printed was opened before this command', 'debug')
    const place = await placeOf($, board, repository(pr.url.replace(/\/pull\/\d+$/, '')))
    if ('none' in place) {
      none(place.none, place.to)
      looking = false
      if (place.boards === undefined) return
      return await tell(await unrecorded($, `${place.boards.join(' and ')} each mount its repository, so it cannot tell which board the decision belongs on`, '<one of those boards>'))
    }
    const { root, mount } = place
    const now = await $.clock.now()
    const repo = segment(pr.repo)
    const path = `${decisionsTemplate.replaceAll('{repo}', repo)}/${stamp(now)}-${repo}-${pr.number}`
    const decision = {
      $type: 'plans/decision/v1',
      decision: title.trim(),
      why: given?.why ?? '',
      ...(given === undefined || given.alternatives.length === 0 ? {} : { alternatives: given.alternatives }),
      by: await actor($),
      decided: iso(now),
      refs: [mount],
      urls: [pr.url],
      review: 'wanted',
      written_by: 'runs/pr-create',
    }
    const on = root === undefined ? '' : ` on the board at ${root}`
    const there = root === undefined ? 'board' : `board -C ${word(root)}`
    looking = false
    const refusal = await put($, root ?? board, path, decision, true)
    if (refusal !== undefined) {
      refused($, `no ${what} for ${path}`, refusal)
      if (QUIET.includes(refusal.code)) return
      return await tell(
        `The runs mod could not record ${pr.url} as a decision at ${path}${on}: ${refusal.code} ${refusal.message}. ` +
          `Write it with \`${there} put --expect none ${path}\`, with this record on stdin: ${JSON.stringify(decision)}`,
      )
    }
    await counted($, `${what} ${path}${on} for ${pr.url}, review wanted`)
    if (given !== undefined) return
    const how =
      root === undefined
        ? 'read it with board get, then board put it back.'
        : `read it with \`${there} get ${path}\`, then put it back with \`${there} put ${path}\`.`
    const ask =
      `The runs mod recorded ${pr.url} as a decision stub at ${path}${root === undefined ? '' : `${on}, which mounts its repository`}. ` +
      `Its why is empty. Fill in why and alternatives: ${how}`
    await tell(ask)
  } catch (error) {
    $.ui.log(`board: no ${what}: ${String(error)}`)
    if (!looking) return
    // Only the lookup's own errors are shown: another error's text could quote the repository.
    const message = error instanceof Error && LOOKUP_ERROR.test(error.message) ? error.message : 'an error'
    try {
      await tell(await unrecorded($, `its lookup of the board that mounts the repository failed: ${message}`, '<the board that mounts the repository>'))
    } catch (failed) {
      $.ui.log(`board: could not tell the agent that no ${what} was written: ${String(failed)}`, { to: 'debug' })
    }
  }
}

// The errors of the lookup whose text names no repository, only a program or a board.
const LOOKUP_ERROR = /^(?:\S+ did not answer within \d+ s|board could not list the mounts of .*)$/

/**
 * The note that tells the agent its pull request was not recorded as a
 * decision, and why, with the `plans decide` form that records it on `board`.
 * What would name the repository, its mount, title and URL, is left for the
 * agent to fill in.
 */
async function unrecorded($: EngineInterface, why: string, board: string): Promise<string> {
  const { session } = await actor($)
  const form =
    `board -C ${board} plans decide --refs <the repository's mount in that board> --decision '<the pull request's title>' ` +
    `--why '<why this change>' --alternatives '<an alternative you weighed>' --urls <the pull request's URL> ` +
    `--program claude-code --session ${session ?? '<your local_ session id>'} --review`
  return `The runs mod did not record the pull request you just opened as a decision: ${why}. Record it yourself on the board that mounts its repository: ${form}`
}

export const register: Register = (on, options) => {
  const cfg = config(options)

  on('classic.SubagentStart', async ($, e, next) => {
    await begin($, `agent:${e.agent_id}`)
    return next(e)
  })

  on('classic.SubagentStop', async ($, e, next) => {
    const result = await next(e)
    if (result.block !== undefined) return result
    const noun = `${e.agent_type} subagent`
    const unit = { kind: 'agent', id: e.agent_id, agent: e.agent_type, noun } as const
    await writeRun($, cfg, unit)
    return result
  })

  on('classic.TaskCreated', async ($, e, next) => {
    await begin($, `task:${e.task_id}`)
    return next(e)
  })

  on('classic.TaskCompleted', async ($, e, next) => {
    const result = await next(e)
    if (result.block !== undefined) return result
    const unit = { kind: 'task', id: e.task_id, agent: e.teammate_name, noun: `task ${e.task_id}` } as const
    await writeRun($, cfg, unit)
    return result
  })

  on('tool.call', { tool: 'Bash' }, async ($, e, next) => {
    let create: PrCreate | undefined
    try {
      create = prCreate(e.command)
    } catch (error) {
      const why = error instanceof Error ? error.message : String(error)
      if (PR_CREATE.test(e.command)) $.ui.log(`board: could not read the command as shell, so it is taken to open no pull request: ${why}`, { to: 'debug' })
    }
    if (create === undefined) return next(e)
    if (throwaway(create)) {
      $.ui.log('board-runs: BOARD_THROWAWAY=1, so no decision was written for this pull request')
      return next(e)
    }
    const given = inputs(create)
    let deny = typeof given === 'string' ? refusal(given) : undefined
    if (typeof given !== 'string' && /^throwaway\b/i.test(given.why)) deny = THROWAWAY
    if (deny !== undefined && (await usesPlans($, cfg.board))) return { deny }
    const begun = await $.clock.now()
    const ran = await next(e)
    if (ran.deny === undefined && ran.isError !== true) await stub($, cfg, ran.result.stdout, begun, e.agentId, typeof given === 'string' ? undefined : given)
    return ran
  })
}
