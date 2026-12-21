import { atom, read, update } from 'claude-code'
import type { EngineInterface, PluginOptions, Register } from 'claude-code'

import type { Started } from '../types'

// Each hook writes one record through `board put` and reports it, after the
// engine has answered, and a failure is logged, never thrown. One check runs
// first: in a board that takes decisions, `gh pr create` needs its reason
// before it runs, so the decision is written whole.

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
// The flags with which `gh pr create` opens no pull request.
const NO_PR = ['--help', '-h', '--dry-run']
const FORM = "BOARD_WHY='<why this change>' BOARD_ALTERNATIVE='<an alternative you weighed>' gh pr create …"
// Each repository mount under /repos, here and in the boards mounted here, with
// its clone and whether that is a board that enables the plans plugin. An
// alias of a mount in another board is not in `mounts`.
const MOUNTS =
  "SELECT e.logical, s.repository, EXISTS (SELECT 1 FROM records r, json_each(r.body, '$.plugins') p " +
  "WHERE r.source = m.target AND r.path = '.board/board.json' AND p.value = 'plans') " +
  'FROM mounts m JOIN entries e ON e.source = m.source AND e.path = m.path ' +
  "JOIN sources s ON s.source = m.target WHERE e.logical GLOB '/repos/*' ORDER BY e.logical"
const PR_URL = /https:\/\/[^\s/]+\/[^\s/]+\/([^\s/]+)\/pull\/(\d+)/g

type Config = { board: string; suite: string; decisionsTemplate: string }
/** The board that mounts a pull request's repository: `root` as `-C` takes it, or none for the configured board. */
type Place = { root: string | undefined; mount: string; others: string[] }
type Unit = { kind: 'agent' | 'task'; id: string; agent: string | undefined; summary: string | undefined; noun: string }
const HOOK = { agent: 'subagent-stop', task: 'task-completed' }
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
 * as its words. A quote, a here-document's body, a comment and a command
 * substitution are no command of their own. Throws on an unterminated quote
 * or substitution.
 */
class Shell {
  private i = 0
  private heredocs: { delimiter: string; strip: boolean }[] = []
  readonly commands: Word[][] = []
  constructor(private readonly s: string) {}

  /** Reads a list of commands to the end, or to the `)` that closes a substitution when `nested`; records them unless nested. */
  list(nested = false) {
    const s = this.s
    let words: Word[] = []
    let depth = 0
    let target = false
    const end = () => {
      if (!nested && words.length > 0) this.commands.push(words)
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
    if (s[this.i] === '`') skip('`', 'backquote')
    else if (s.startsWith('$((', this.i)) {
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
  'Give one BOARD_ALTERNATIVE for each alternative, or none. gh ignores these variables.'

/** A shared actor shape: `{session, program, person, agent}`, each part optional. */
type Actor = { session?: string; program?: string; person?: string; agent?: string }

/**
 * Who acts in this session: Claude Code, and the session by the `local_` id
 * the desktop app names. Outside the desktop app the session's own id names
 * no `local_` session, so it is kept as the agent, as `Actor::from_text`
 * keeps it for an owner written as text.
 */
async function actor($: EngineInterface): Promise<Actor> {
  const host = await $.env.get('CLAUDE_CODE_HOST_SESSION_ID')
  if (host?.startsWith('local_')) return { program: 'claude-code', session: host }
  return { program: 'claude-code', agent: await $.session.id() }
}

/** The last line of `text` that holds anything but spaces, trimmed. */
export function finalLine(text: string | undefined): string | undefined {
  return text?.split('\n').map(line => line.trim()).filter(line => line !== '').at(-1)
}

/** The last pull request URL in `stdout`, with its repository's name and its number. */
export function pullRequest(stdout: string): { url: string; repo: string; number: string } | undefined {
  const match = [...stdout.matchAll(PR_URL)].at(-1)
  return match === undefined ? undefined : { url: match[0], repo: match[1]!, number: match[2]! }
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

/** The owner and name that end `url`, a remote in its HTTPS or SSH form, in lower case. */
const ownerAndName = (url: string) => /([^/:]+\/[^/:]+?)(\.git)?\/*$/.exec(url.trim())?.[1]?.toLowerCase()

/** `text` as a shell reads it back as one word. */
const word = (text: string) => (/^[\w@%+=:,./-]+$/.test(text) ? text : `'${text.replaceAll("'", `'\\''`)}'`)

/**
 * Where the repository of the pull request `url` is mounted: in the board
 * itself, or else in the first board it mounts at `/repos/<name>` that has it
 * at its own `/repos/<name>` and enables the plans plugin, without which it
 * has no type for the stub. None when neither does, or on any failure.
 */
async function placeOf($: EngineInterface, board: string, url: string): Promise<Place | undefined> {
  try {
    const listed = await $.process.run([...command(board), '--json', 'query', MOUNTS, '--all'])
    if (listed.exitCode !== 0) return undefined
    const rows = (JSON.parse(listed.stdout) as { data: [string, string, number][] }).data
    const clones = new Map(rows.map(([path, clone]) => [path, clone]))
    const boards = new Set(rows.filter(([, , plans]) => plans === 1).map(([path]) => path))
    const wanted = ownerAndName(url.replace(/\/pull\/\d+$/, ''))
    const matches = new Map<string, boolean>()
    for (const clone of new Set(clones.values())) {
      const origin = await $.process.run(['git', '-C', clone, 'remote', 'get-url', 'origin'])
      matches.set(clone, origin.exitCode === 0 && ownerAndName(origin.stdout) === wanted)
    }
    const held = [...clones].filter(([, clone]) => matches.get(clone)).map(([path]) => path)
    const own = held.filter(path => /^\/repos\/[^/]+$/.test(path))
    const inner = held.filter(path => boards.has(/^(\/repos\/[^/]+)\/repos\/[^/]+$/.exec(path)?.[1] ?? ''))
    const [first, ...others] = [...own, ...inner]
    if (first === undefined) return undefined
    if (own.length > 0) return { root: undefined, mount: first, others }
    const [, , name, ...rest] = first.split('/')
    const root = clones.get(`/repos/${name}`)
    return root === undefined ? undefined : { root, mount: `/${rest.join('/')}`, others }
  } catch {
    return undefined
  }
}

/**
 * Whether `gh pr create` needs its reason here: the board enables the plans
 * plugin, or mounts at `/repos/<name>` a board that does. False on any
 * failure, such as no board.
 */
async function usesPlans($: EngineInterface, board: string): Promise<boolean> {
  try {
    const own = await $.process.run([...command(board), '--json', 'query', PLANS, '--all'])
    if (own.exitCode !== 0) return false
    if ((JSON.parse(own.stdout) as { data: number[][] }).data[0]?.[0] === 1) return true
    const listed = await $.process.run([...command(board), '--json', 'query', MOUNTS, '--all'])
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

// Whether this load has made sure the suite exists. A reload asks again.
let suiteReady = false

async function begin($: EngineInterface, key: string) {
  const now = await $.clock.now()
  await update($, started, map => ({ ...map, [key]: now }))
}

/** Writes the run of a delegated unit that stopped. A failure is logged, never thrown. */
async function writeRun($: EngineInterface, { board, suite }: Config, unit: Unit) {
  try {
    const finished = await $.clock.now()
    const key = `${unit.kind}:${unit.id}`
    const since = (await read($, started))[key]
    await update($, started, ({ [key]: _, ...rest }) => rest)
    if (!suiteReady) {
      const method = 'Each run is one subagent or task a Claude Code session delegated, recorded when it stopped.'
      const refusal = await put($, board, suite, { $type: 'runs/suite/v1', subjects: ['anthropics/claude-code'], method }, true)
      if (refusal !== undefined && refusal.code !== 'board::put::stale') return refused($, `no suite ${suite}`, refusal)
      suiteReady = true
    }
    const path = `${suite}/runs/${stamp(since ?? finished)}-${segment(unit.id)}`
    const run = {
      $type: 'runs/run/v1',
      suite,
      by: { ...(await actor($)), ...(unit.agent ? { agent: unit.agent } : {}) },
      started: iso(since ?? finished),
      finished: iso(finished),
      scope: 'full',
      results: [],
      ...(since === undefined ? {} : { measures: { duration_s: Math.round((finished - since) / 1000) } }),
      ...(unit.summary === undefined ? {} : { summary: unit.summary }),
      written_by: `runs/${HOOK[unit.kind]}`,
    }
    const refusal = await put($, board, path, run)
    if (refusal === undefined) await counted($, `recorded the ${unit.noun} as ${path}`)
    else refused($, `no run for the ${unit.noun}`, refusal)
  } catch (error) {
    $.ui.log(`board: no run for the ${unit.noun}: ${String(error)}`)
  }
}

/**
 * Writes the decision for the pull request `gh pr create` printed, with the
 * reason and alternatives `given`, or as a stub with an empty `why` whose
 * reason the agent is asked for. A failure is logged, never thrown.
 */
async function stub($: EngineInterface, { board, decisionsTemplate }: Config, stdout: string, agentId: string | undefined, given: Inputs | undefined) {
  try {
    const pr = pullRequest(stdout)
    if (pr === undefined) return $.ui.log('board: gh pr create printed no pull request URL, so no decision stub was written', { to: 'debug' })
    const view = await $.process.run(['gh', 'pr', 'view', pr.url, '--json', 'title', '--jq', '.title'])
    const title = view.stdout.trim()
    if (view.exitCode !== 0 || title === '') return $.ui.log(`board: gh pr view ${pr.url} gave no title, so no decision stub was written`)
    const now = await $.clock.now()
    const repo = segment(pr.repo)
    const path = `${decisionsTemplate.replaceAll('{repo}', repo)}/${stamp(now)}-${repo}-${pr.number}`
    const place = await placeOf($, board, pr.url)
    for (const other of place?.others ?? []) $.ui.log(`board: ${pr.url} is also of ${other}, which gets no stub`, { to: 'debug' })
    const root = place?.root
    const decision = {
      $type: 'plans/decision/v1',
      decision: title,
      why: given?.why ?? '',
      ...(given === undefined || given.alternatives.length === 0 ? {} : { alternatives: given.alternatives }),
      by: await actor($),
      decided: iso(now),
      ...(place === undefined ? {} : { refs: [place.mount] }),
      urls: [pr.url],
      review: 'wanted',
      written_by: 'runs/pr-create',
    }
    const what = given === undefined ? 'decision stub' : 'decision'
    const on = root === undefined ? '' : ` on the board at ${root}`
    const there = root === undefined ? 'board' : `board -C ${word(root)}`
    // The row goes to the agent that opened the pull request, a subagent or the main one.
    const tell = (text: string) =>
      $.session.append({ message: { type: 'user', content: [{ type: 'text', text }] }, ...(agentId === undefined ? {} : { agentId }) })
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
    $.ui.log(`board: no decision stub: ${String(error)}`)
  }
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
    const unit = { kind: 'agent', id: e.agent_id, agent: e.agent_type, summary: finalLine(e.last_assistant_message), noun } as const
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
    const unit = { kind: 'task', id: e.task_id, agent: e.teammate_name, summary: e.task_subject, noun: `task ${e.task_id}` } as const
    await writeRun($, cfg, unit)
    return result
  })

  on('tool.call', { tool: 'Bash' }, async ($, e, next) => {
    let create: PrCreate | undefined
    try {
      create = prCreates(e.command).find(found => !found.args.some(arg => NO_PR.includes(arg)))
    } catch (error) {
      const why = error instanceof Error ? error.message : String(error)
      if (PR_CREATE.test(e.command)) $.ui.log(`board: could not read the command as shell, so it is taken to open no pull request: ${why}`, { to: 'debug' })
    }
    if (create === undefined) return next(e)
    const given = inputs(create)
    if (typeof given === 'string' && (await usesPlans($, cfg.board))) return { deny: refusal(given) }
    const ran = await next(e)
    if (ran.deny === undefined && ran.isError !== true) await stub($, cfg, ran.result.stdout, e.agentId, typeof given === 'string' ? undefined : given)
    return ran
  })
}
