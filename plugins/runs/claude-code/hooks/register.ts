import { atom, read, update } from 'claude-code'
import type { EngineInterface, PluginOptions, Register } from 'claude-code'

import type { Started } from '../types'
import { boardsMounting, repository } from './boards'
import { opensPullRequest } from './shell'

// Each hook writes one record through `board put` and reports it. A hook
// never blocks what it watches: it records after the engine has answered, and
// a failure is logged, never thrown.

const started = atom({ plugin: 'board-runs', key: 'started' } as const, {} as Started)
const written = atom({ plugin: 'board-runs', key: 'written' } as const, 0)

// A put refused with one of these means the board does not take this record
// at all: no board here, or no plans plugin. Only the debug log says so.
const QUIET = ['board::config::not_found', 'board::record::unknown_type']
const PR_URL = /^https:\/\/[^\s/]+\/[^\s/]+\/([^\s/]+)\/pull\/(\d+)$/

type Config = { board: string; suite: string; decisionsTemplate: string }
type Unit = { kind: 'agent' | 'task'; id: string; agent: string | undefined; summary: string | undefined; noun: string }
const HOOK = { agent: 'subagent-stop', task: 'task-completed' }
type Refused = { code: string; message: string }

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

/** Runs `board put`; resolves the refusal's code and message, or undefined once written. */
async function put($: EngineInterface, board: string, path: string, body: object, expectNone = false): Promise<Refused | undefined> {
  const argv = ['board', ...(board === '' ? [] : ['-C', board]), '--json', 'put', path, ...(expectNone ? ['--expect', 'none'] : [])]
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

/** `text` as one word of a shell command. */
const word = (text: string) => (/^[\w@%+=:,./-]+$/.test(text) ? text : `'${text.replaceAll("'", "'\\''")}'`)

/**
 * Writes a decision stub for the pull request that the `gh pr create` begun
 * at `begun` printed, on the board that mounts its repository. A failure is
 * logged, never thrown.
 */
async function stub($: EngineInterface, { board, decisionsTemplate }: Config, stdout: string, begun: number, agentId: string | undefined) {
  const none = (why: string, to: 'debug' | 'transcript') => $.ui.log(`board: ${why}, so no decision stub was written`, { to })
  try {
    const pr = pullRequest(stdout)
    if (pr === undefined) return none('gh pr create printed no single pull request URL on a line of its own', 'debug')
    const view = await $.process.run(['gh', 'pr', 'view', pr.url, '--json', 'title,createdAt'])
    const { title = '', createdAt = '' } = view.exitCode === 0 ? (JSON.parse(view.stdout) as { title?: string; createdAt?: string }) : {}
    if (title === '') return none('gh pr view gave no title for the pull request', 'transcript')
    // GitHub gives whole seconds. Another command may have printed an older URL.
    if (!(Date.parse(createdAt) >= Math.floor(begun / 1000) * 1000)) return none('the pull request printed was opened before this command', 'debug')
    const { roots, read } = await boardsMounting($, board || (await $.session.cwd()), repository(pr.url.replace(/\/pull\/\d+$/, '')))
    const [root] = roots
    if (root === undefined) return none("no board found from this session mounts the pull request's repository", read === 0 ? 'debug' : 'transcript')
    if (roots.length > 1) return none(`${roots.join(' and ')} each mount the pull request's repository`, 'transcript')
    const now = await $.clock.now()
    const repo = segment(pr.repo)
    const path = `${decisionsTemplate.replaceAll('{repo}', repo)}/${stamp(now)}-${repo}-${pr.number}`
    const decision = {
      $type: 'plans/decision/v1',
      decision: title,
      why: '',
      by: await actor($),
      decided: iso(now),
      urls: [pr.url],
      review: 'wanted',
      written_by: 'runs/pr-create',
    }
    const refusal = await put($, root, path, decision)
    if (refusal !== undefined) return refused($, `no decision stub for ${path}`, refusal)
    await counted($, `decision stub ${path} on the board ${root} for ${pr.url}, review wanted`)
    const ask =
      `The runs mod recorded ${pr.url} as a decision stub at ${path}. ` +
      `Its why is empty. Fill in why and alternatives: read it with \`board -C ${word(root)} get ${path}\`, ` +
      `then write it back with \`board -C ${word(root)} put ${path}\`.`
    // The row goes to the agent that opened the pull request, a subagent or the main one.
    await $.session.append({ message: { type: 'user', content: [{ type: 'text', text: ask }] }, ...(agentId === undefined ? {} : { agentId }) })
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
    if (!opensPullRequest(e.command)) return next(e)
    const begun = await $.clock.now()
    const ran = await next(e)
    if (ran.deny === undefined && ran.isError !== true) await stub($, cfg, ran.result.stdout, begun, e.agentId)
    return ran
  })
}
