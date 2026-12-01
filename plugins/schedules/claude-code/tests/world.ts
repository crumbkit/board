import { mock } from 'claude-code/testing'
import type { On } from 'claude-code'

// Stands in for `board` and for the Claude Desktop app's scheduled-tasks MCP
// server, so the tests see every command the mod runs and every tool it calls.
// The server's answers copy the app's own texts: a list is pretty-printed JSON,
// or "No scheduled tasks found." when empty, and a missing task is
// `Scheduled task "<id>" not found.` As the live check of 1 Dec 2026 found,
// every account's prompts share one folder, `~/.claude/scheduled-tasks/<id>/`,
// which a create makes and a delete leaves; a create whose folder exists is
// refused; and each account lists its own tasks in its own
// `scheduled-tasks.json` under the app's support folder.

export const NOW = Date.UTC(2026, 11, 1, 8, 0, 0)
export const HOME = '/home/me'
export const TASKS = `${HOME}/.claude/scheduled-tasks`
export const APP = `${HOME}/Library/Application Support/Claude`
export const LOCK = '/tmp/me/board-schedules-reconcile.lock'
const MINE = `${APP}/claude-code-sessions/acct-mine/org-1/scheduled-tasks.json`
/** The path of the SKILL.md that holds the prompt of the task `id`, in the folder every account shares. */
export const skill = (id: string) => `${TASKS}/${id}/SKILL.md`
/** A SKILL.md as the app writes one: front matter, then the prompt. */
export const skillText = (id: string, prompt: string) => `---\nname: ${id}\ndescription: ${id}\n---\n\n${prompt}\n`

export type Task = { taskId: string; cronExpression?: string; fireAt?: string; prompt?: string; enabled: boolean }
export type Row = {
  name: string
  schedule: string
  summary: string | null
  state: 'missed' | 'due' | 'ok' | 'done' | null
  slot: string | null
  harness: string | null
  machine: string | null
  code: string | null
  warnings: { run: string; code: string }[]
}
type Call = { tool: string; args: Record<string, unknown> }
type Answer = { content: { type: 'text'; text: string }[]; isError: boolean }

/** A `schedules.due` row for `name` in `state`. */
export const row = (name: string, state: Row['state'], code: string | null = null): Row => ({
  name,
  schedule: `/schedules/${name}`,
  summary: state === null ? null : `The ${name} schedule.`,
  state,
  slot: null,
  harness: null,
  machine: null,
  code,
  warnings: [],
})

/** A daily schedule record at 09:00 London time that runs `prompt`. */
export const daily = (prompt: string, cron = '0 9 * * *', tz = 'Europe/London') => ({
  $type: 'schedules/schedule/v1',
  summary: 'A daily schedule.',
  cadence: { cron, tz },
  grace: '1h',
  action: { kind: 'prompt', prompt },
})

const text = (value: string, isError = false): Answer => ({ content: [{ type: 'text', text: value }], isError })
const whole = { stderr: '', isStdoutTruncated: false, isStderrTruncated: false }

export type World = ReturnType<typeof world>

export function world(on: On, env: Record<string, string> = {}) {
  const w = {
    rows: [] as Row[],
    records: {} as Record<string, object>,
    tasks: new Map<string, Task>(),
    store: {} as Record<string, unknown>,
    /** Each scheduled-tasks tool call, in order. */
    calls: [] as Call[],
    /** Each `board` command, its argv and its stdin parsed; the lock's `mkdir` and `rmdir` are left out. */
    board: [] as { argv: readonly string[]; input: unknown }[],
    statuses: [] as (string | undefined)[],
    logs: [] as { text: string; to: string }[],
    server: true,
    listsPrompts: true,
    /** The `schedules.due` refusal to answer with, as Board prints it. */
    dueFails: undefined as object | undefined,
    listFails: false,
    /** The files the mod may read, by path: each task's SKILL.md, in the folder every account shares. */
    files: new Map<string, string>(),
    /** The task ids each other account lists in its own scheduled-tasks.json, by account. */
    elsewhere: new Map<string, string[]>(),
    /** Other accounts whose scheduled-tasks.json is missing, cannot be read, or holds text that is not JSON. */
    lists: new Map<string, 'missing' | 'unreadable' | 'unparsable'>(),
    /** Whether the app's support folder can be listed, for the other accounts' lists. */
    accountsReadable: true,
    /** Whether the reconcile lock is held, and since when. */
    lock: undefined as number | undefined,
    /** Runs inside the next scheduled-tasks tool call, as another session writing the store meanwhile. */
    meanwhile: undefined as (() => void) | undefined,
    /** One refusal for the next call of each tool named. */
    refuse: {} as Record<string, string>,
    /** Whether a `$.store.set` throws, as a crash before the write would leave it, after `storeSetSkips` writes succeed. */
    storeSetFails: false,
    storeSetSkips: 0,
    ranFails: undefined as object | undefined,
    status: () => w.statuses.at(-1),
    tools: () => w.calls.map(c => `${c.tool} ${String(c.args.taskId ?? '')}`.trim()),
  }

  on('process.run', (_, e) => {
    const argv = e.argv
    if (argv[0] === 'mkdir' || argv[0] === 'rmdir') {
      if (argv[1] !== LOCK) return { value: { exitCode: 1, stdout: '', ...whole, stderr: `mkdir: ${argv[1]}: not the lock` } }
      if (argv[0] === 'rmdir') {
        w.lock = undefined
        return { value: { exitCode: 0, stdout: '', ...whole } }
      }
      if (w.lock !== undefined) return { value: { exitCode: 1, stdout: '', ...whole, stderr: `mkdir: ${LOCK}: File exists` } }
      w.lock = NOW
      return { value: { exitCode: 0, stdout: '', ...whole } }
    }
    const stdin = e.init?.stdin
    w.board.push({ argv, input: stdin === undefined || stdin === '' ? undefined : JSON.parse(stdin) })
    const at = argv.indexOf('call')
    if (at >= 0 && argv[at + 1] === 'schedules.due') {
      if (w.dueFails !== undefined) return { value: { exitCode: 1, stdout: JSON.stringify(w.dueFails), ...whole } }
      const output = { at: '2026-12-01T08:00:00Z', rows: w.rows, hidden: 0, applied: null }
      return { value: { exitCode: 0, stdout: JSON.stringify({ schema: 'board/call-report/v2', data: { capability: 'due', output, plugin: 'schedules' }, failures: [] }), ...whole } }
    }
    if (at >= 0 && argv[at + 1] === 'schedules.ran') {
      if (w.ranFails !== undefined) return { value: { exitCode: 1, stdout: JSON.stringify(w.ranFails), ...whole } }
      const output = { path: '/schedules/sweep/runs/20261201T080000Z', due: '2026-12-01T08:00:00Z' }
      return { value: { exitCode: 0, stdout: JSON.stringify({ schema: 'board/call-report/v2', data: { capability: 'ran', output, plugin: 'schedules' }, failures: [] }), ...whole } }
    }
    const get = argv.indexOf('get')
    if (get >= 0) {
      const paths = argv.slice(get + 1)
      const data = paths.filter(p => p in w.records).map(p => ({ location: { display: p }, record: w.records[p] }))
      const failures = paths
        .filter(p => !(p in w.records))
        .map((p, index) => ({ key: p, index, code: 'board::path::not_found', message: `nothing is at ${p}` }))
      return { value: { exitCode: failures.length === 0 ? 0 : 1, stdout: JSON.stringify({ schema: 'board/get-report/v2', data, failures }), ...whole } }
    }
    return { value: { exitCode: 127, stdout: '', ...whole, stderr: `no stand-in for ${argv.join(' ')}` } }
  })

  on('tool.list', () => ({
    value: w.server
      ? ['list_scheduled_tasks', 'create_scheduled_task', 'update_scheduled_task', 'delete_scheduled_task'].map(name => ({
          name: `mcp__scheduled-tasks__${name}`,
          description: name,
          mcp: true,
        }))
      : [{ name: 'Bash', description: 'Bash', mcp: false }],
  }) as never)

  on('mcp.call', (_, e) => {
    if (e.server !== 'scheduled-tasks') throw new Error(`no server ${e.server}`)
    const args = e.args
    w.calls.push({ tool: e.tool, args })
    const meanwhile = w.meanwhile
    w.meanwhile = undefined
    meanwhile?.()
    const id = String(args.taskId ?? '')
    const refused = w.refuse[e.tool]
    if (refused !== undefined) {
      delete w.refuse[e.tool]
      return { value: text(refused, true) }
    }
    const missing = text(`Scheduled task "${id}" not found. Use list_scheduled_tasks to see available tasks.`, true)
    switch (e.tool) {
      case 'list_scheduled_tasks': {
        if (w.listFails) return { value: text('Failed to list scheduled tasks: the list is unreadable', true) }
        const tasks = [...w.tasks.values()].map(t => ({ ...t, prompt: w.listsPrompts ? t.prompt : undefined, schedule: 'Daily' }))
        return { value: text(tasks.length === 0 ? 'No scheduled tasks found. Use create_scheduled_task to create one.' : JSON.stringify(tasks, null, 2)) }
      }
      case 'create_scheduled_task': {
        if (w.tasks.has(id) || w.files.has(skill(id)))
          return {
            value: text(
              `Nothing was created: the ID "${id}" is already in use on the user's computer (another task's folder has that name). Try "${id}-2".`,
              true,
            ),
          }
        w.tasks.set(id, { taskId: id, prompt: String(args.prompt), enabled: true, ...trigger(args) })
        w.files.set(skill(id), skillText(id, String(args.prompt)))
        return { value: text(`Created scheduled task "${id}".`) }
      }
      case 'update_scheduled_task': {
        const task = w.tasks.get(id)
        if (task === undefined) return { value: missing }
        w.tasks.set(id, { taskId: id, enabled: task.enabled, prompt: String(args.prompt ?? task.prompt), ...trigger(args) })
        w.files.set(skill(id), skillText(id, String(args.prompt ?? task.prompt)))
        return { value: text(`Updated scheduled task "${id}".`) }
      }
      case 'delete_scheduled_task': {
        // The app leaves the task's folder and its SKILL.md on disk.
        if (!w.tasks.delete(id)) return { value: missing }
        return { value: text(`Deleted scheduled task "${id}". Its SKILL.md stays at ${skill(id)}.`) }
      }
    }
    throw new Error(`no tool ${e.tool}`)
  })

  const listing = (ids: string[]) => JSON.stringify({ scheduledTasks: ids.map(id => ({ id, enabled: true, filePath: skill(id), madeByClaude: true })) })
  const account = (path: string) => /^.*\/claude-code-sessions\/([^/]+)\/org-1\/scheduled-tasks\.json$/.exec(path)?.[1]
  const missingFile = (path: string) => Object.assign(new Error(`ENOENT: no such file or directory, open '${path}'`), { code: 'ENOENT' })
  const entry = (name: string, kind: 'file' | 'dir') => ({ name, kind, size: 0, mtimeMs: 0, isLink: false })
  on('fs.read', (_, e) => {
    if (e.path === MINE) return { value: listing([...w.tasks.keys()]) }
    const other = account(e.path)
    const list = other === undefined ? undefined : w.lists.get(other)
    if (list === 'missing') throw missingFile(e.path)
    if (list === 'unreadable') throw Object.assign(new Error(`EACCES: permission denied, open '${e.path}'`), { code: 'EACCES' })
    if (list === 'unparsable') return { value: '{"scheduledTasks": [{"id": "board-sw' }
    if (other !== undefined && w.elsewhere.has(other)) return { value: listing(w.elsewhere.get(other) ?? []) }
    const file = w.files.get(e.path)
    if (file === undefined) throw missingFile(e.path)
    return { value: file }
  })
  on('fs.list', (_, e) => {
    if (e.path.startsWith(APP) && !w.accountsReadable) throw missingFile(e.path)
    if (e.path === `${APP}/claude-code-sessions`) return { value: ['acct-mine', ...w.elsewhere.keys(), ...w.lists.keys()].map(n => entry(n, 'dir')) }
    if (e.path === `${APP}/local-agent-mode-sessions`) return { value: [] }
    if (e.path.startsWith(`${APP}/claude-code-sessions/`)) return { value: [entry('org-1', 'dir')] }
    throw missingFile(e.path)
  })
  const listExists = (path: string) => {
    if (path === MINE) return true
    const other = account(path)
    return other !== undefined && (w.elsewhere.has(other) || (w.lists.has(other) && w.lists.get(other) !== 'missing'))
  }
  on('fs.exists', (_, e) => ({ value: listExists(e.path) || w.files.has(e.path) || [...w.files.keys()].some(p => p.startsWith(`${e.path}/`)) }))
  on('fs.stat', (_, e) => {
    if (e.path === LOCK && w.lock !== undefined) return { value: { kind: 'dir', size: 0, mtimeMs: w.lock, isLink: false } }
    throw missingFile(e.path)
  })

  on('store.get', (_, e) => ({ value: w.store[e.key] }))
  on('store.set', (_, e) => {
    if (w.storeSetFails && w.storeSetSkips-- <= 0) {
      w.storeSetFails = false
      w.storeSetSkips = 0
      throw new Error('the process stopped before the store was written')
    }
    w.store[e.key] = JSON.parse(JSON.stringify(e.value))
    return { value: undefined }
  })
  on('store.delete', (_, e) => {
    delete w.store[e.key]
    return { value: undefined }
  })
  on('store.keys', () => ({ value: Object.keys(w.store) }))

  on('ui.status', (_, e) => {
    w.statuses.push(e.text)
    return { value: undefined }
  })
  on('ui.log', (_, e) => {
    w.logs.push({ text: e.text, to: e.to })
    return { value: undefined }
  })
  on('session.start', (_, e) => ({ cwd: e.cwd }))
  on('prompt.submit', (_, e) => ({ text: e.text }))
  on('turn.start', () => ({ turnId: 't1' }))
  on('turn.complete', (_, e) => ({ text: e.answer }))
  on('session.id', () => ({ value: 'session-1' }))
  mock.env(on, { TZ: 'Europe/London', BOARD_MACHINE: 'studio', CLAUDE_CODE_HOST_SESSION_ID: 'local_ab12', HOME, TMPDIR: '/tmp/me/', ...env })
  return w
}

function trigger(args: Record<string, unknown>): Pick<Task, 'cronExpression' | 'fireAt'> {
  if (typeof args.cronExpression === 'string') return { cronExpression: args.cronExpression }
  if (typeof args.fireAt === 'string') return { fireAt: args.fireAt }
  return {}
}
