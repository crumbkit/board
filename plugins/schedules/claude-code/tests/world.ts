import { mock } from 'claude-code/testing'
import type { On } from 'claude-code'

// Stands in for `board` and for the Claude Desktop app's scheduled-tasks MCP
// server, so the tests see every command the mod runs and every tool it calls.
// The server's answers copy the app's own texts: a list is pretty-printed JSON,
// or "No scheduled tasks found." when empty, and a missing task is
// `Scheduled task "<id>" not found.`

export const NOW = Date.UTC(2026, 11, 1, 8, 0, 0)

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
    /** Each `board` command, its argv and its stdin parsed. */
    board: [] as { argv: readonly string[]; input: unknown }[],
    statuses: [] as (string | undefined)[],
    logs: [] as { text: string; to: string }[],
    server: true,
    listsPrompts: true,
    /** The `schedules.due` refusal to answer with, as Board prints it. */
    dueFails: undefined as object | undefined,
    listFails: false,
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
        if (w.tasks.has(id)) return { value: text(`A scheduled task with ID "${id}" already exists.`, true) }
        w.tasks.set(id, { taskId: id, prompt: String(args.prompt), enabled: true, ...trigger(args) })
        return { value: text(`Created scheduled task "${id}".`) }
      }
      case 'update_scheduled_task': {
        const task = w.tasks.get(id)
        if (task === undefined) return { value: missing }
        w.tasks.set(id, { taskId: id, enabled: task.enabled, prompt: String(args.prompt ?? task.prompt), ...trigger(args) })
        return { value: text(`Updated scheduled task "${id}".`) }
      }
      case 'delete_scheduled_task': {
        if (!w.tasks.delete(id)) return { value: missing }
        return { value: text(`Deleted scheduled task "${id}".`) }
      }
    }
    throw new Error(`no tool ${e.tool}`)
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
  mock.env(on, { TZ: 'Europe/London', BOARD_MACHINE: 'studio', CLAUDE_CODE_HOST_SESSION_ID: 'local_ab12', ...env })
  return w
}

function trigger(args: Record<string, unknown>): Pick<Task, 'cronExpression' | 'fireAt'> {
  if (typeof args.cronExpression === 'string') return { cronExpression: args.cronExpression }
  if (typeof args.fireAt === 'string') return { fireAt: args.fireAt }
  return {}
}
