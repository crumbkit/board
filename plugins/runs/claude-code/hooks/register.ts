import { atom, read, update } from 'claude-code'
import type { EngineInterface, PluginOptions, Register } from 'claude-code'

import type { Started } from '../types'

// Each hook writes one record through `board put` and reports it. A hook
// never blocks what it watches: it records after the engine has answered, and
// a failure is logged, never thrown.

const started = atom({ plugin: 'board-runs', key: 'started' } as const, {} as Started)
const written = atom({ plugin: 'board-runs', key: 'written' } as const, 0)

// A put refused with one of these means the board does not take this record
// at all: no board here, or no plans plugin. Only the debug log says so.
const QUIET = ['board::config::not_found', 'board::record::unknown_type']
const PR_CREATE = /(^|[\s;&|(])gh\s+pr\s+create\b/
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

/** Writes a decision stub for the pull request `gh pr create` printed. A failure is logged, never thrown. */
async function stub($: EngineInterface, { board, decisionsTemplate }: Config, stdout: string, agentId: string | undefined) {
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
      why: '',
      by: await actor($),
      decided: iso(now),
      ...(place === undefined ? {} : { refs: [place.mount] }),
      urls: [pr.url],
      review: 'wanted',
      written_by: 'runs/pr-create',
    }
    const refusal = await put($, root ?? board, path, decision)
    if (refusal !== undefined) return refused($, `no decision stub for ${path}`, refusal)
    const on = root === undefined ? '' : ` on the board at ${root}`
    await counted($, `decision stub ${path}${on} for ${pr.url}, review wanted`)
    const there = root === undefined ? undefined : `board -C ${word(root)}`
    const how =
      there === undefined
        ? 'read it with board get, then board put it back.'
        : `read it with \`${there} get ${path}\`, then put it back with \`${there} put ${path}\`.`
    const ask =
      `The runs mod recorded ${pr.url} as a decision stub at ${path}${root === undefined ? '' : `${on}, which mounts its repository`}. ` +
      `Its why is empty. Fill in why and alternatives: ${how}`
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
    const ran = await next(e)
    if (PR_CREATE.test(e.command) && ran.deny === undefined && ran.isError !== true) await stub($, cfg, ran.result.stdout, e.agentId)
    return ran
  })
}
