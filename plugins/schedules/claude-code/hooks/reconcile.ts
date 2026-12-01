// One reconcile: make the Desktop app's `board-<name>` scheduled tasks match
// the Board schedules meant for Claude Code on this machine. It reads
// `schedules.due`, the schedule records and `list_scheduled_tasks` first, and
// writes no task when any of those reads fails. The store keeps, for each task
// the mod created, the run token in its prompt and a digest of what it wrote.
// A new task's token is stored before the create and its digest after, and an
// update's or delete's store write follows the tool call, so a crash between
// the two is repaired by the next reconcile. A `board-` task the store does
// not hold was made by someone else, and the mod never rewrites or deletes
// it.

import type { EngineInterface } from 'claude-code'

import type { Action, Cadence, Held, Mirrored, Trigger } from '../types'
import { boardCommand, call, get, machine, zone } from './board'
import { digest, trigger } from './cadence'
import { newToken, runLine, taskPrompt } from './prompt'

export const SERVER = 'scheduled-tasks'
export const PREFIX = 'board-'
export const KEY = 'mirrored'
const HARNESS = 'claude-code'

type Row = { name: string; schedule: string; summary: string | null; state: 'missed' | 'due' | 'ok' | 'done' | null; code: string | null }
type Schedule = { summary: string; cadence: Cadence; action: Action }
type Listed = { taskId: string; cronExpression?: string; fireAt?: string; prompt?: string }
type Answer = { isError: boolean; text: string }

function say($: EngineInterface, text: string): void {
  $.ui.status(`board schedules: ${text}`)
}

function log($: EngineInterface, text: string, to: 'transcript' | 'debug' = 'transcript'): void {
  $.ui.log(`board schedules: ${text}`, { to })
}

/** Calls one scheduled-tasks tool; a call that throws is answered as an error. */
async function tool($: EngineInterface, name: string, args: Record<string, unknown>): Promise<Answer> {
  try {
    const result = await $.mcp.call(SERVER, name, args)
    const text = result.content.map(block => ('text' in block && typeof block.text === 'string' ? block.text : '')).join('\n')
    return { isError: result.isError, text }
  } catch (error) {
    return { isError: true, text: String(error) }
  }
}

/** The tasks `list_scheduled_tasks` lists, by id; undefined when the list cannot be read. */
async function list($: EngineInterface): Promise<Map<string, Listed> | undefined> {
  const answer = await tool($, 'list_scheduled_tasks', {})
  if (answer.isError) return undefined
  if (answer.text.startsWith('No scheduled tasks found')) return new Map()
  try {
    // The app prints the list as indented JSON, then may add a paragraph about tasks it does not list.
    const tasks = JSON.parse(answer.text.split('\n\n')[0] ?? '') as Listed[]
    return new Map(tasks.filter(t => typeof t.taskId === 'string').map(t => [t.taskId, t]))
  } catch {
    return undefined
  }
}

/** Whether a listed task already holds `prompt` and `wanted`, so it can be adopted without a write. */
function holds(task: Listed, prompt: string, wanted: Trigger): boolean {
  if (task.prompt !== prompt) return false
  if ('cronExpression' in wanted) return task.cronExpression === wanted.cronExpression && task.fireAt === undefined
  return task.cronExpression === undefined && task.fireAt !== undefined && Date.parse(task.fireAt) === Date.parse(wanted.fireAt)
}

/** Whether a listed task's prompt, where the list shows one, still carries the run line the mod wrote for schedule `name` with `token`. */
function carries(task: Listed, name: string, token: string): boolean {
  if (task.prompt === undefined) return true
  const line = runLine(`/schedules/${name}`, token)
  return task.prompt.split('\n').some(each => each.trim() === line)
}

/** The store's entries, keeping only those of the shape this mod writes. */
export function held(value: unknown): Mirrored {
  const store: Mirrored = {}
  if (typeof value !== 'object' || value === null) return store
  for (const [id, entry] of Object.entries(value as Record<string, unknown>)) {
    const each = entry as Partial<Held> | null
    if (typeof each?.token === 'string') store[id] = { token: each.token, ...(typeof each.hash === 'string' ? { hash: each.hash } : {}) }
  }
  return store
}

const NOT_FOUND = /^Scheduled task ".*" not found|task not found during delete/

/** Runs one reconcile against `board`, the configured board directory. A failed read stops it before any write. */
export async function reconcile($: EngineInterface, board: string): Promise<void> {
  const tools = await $.tool.list()
  if (!tools.some(t => t.name === `mcp__${SERVER}__list_scheduled_tasks`)) return say($, `no ${SERVER} server in this session, nothing mirrored`)
  const here = await machine($)
  const due = await call<{ rows: Row[] }>($, board, 'schedules.due', { all: true, harness: HARNESS, ...(here === undefined ? {} : { machine: here }) })
  if ('refused' in due) return say($, `due failed (${due.refused.code}), nothing changed`)
  const rows = due.output.rows
  const live = rows.filter(r => r.code === null && r.state !== null && r.state !== 'done')
  const read = await get($, board, live.map(r => r.schedule))
  if ('refused' in read) return say($, `reading the schedules failed (${read.refused.code}), nothing changed`)
  const listed = await list($)
  if (listed === undefined) return say($, 'list_scheduled_tasks failed, nothing changed')

  const store = held(await $.store.get(KEY))
  const save = () => $.store.set(KEY, store)
  const [where, now] = [await zone($), await $.clock.now()]
  const command = boardCommand(board).join(' ')
  // The ids of the tasks a live schedule still owns, which no delete touches.
  const kept = new Set<string>()
  const found = { notMirrored: [] as string[], unread: [] as string[], taken: [] as string[], letGo: [] as string[], refused: { create: [] as string[], update: [] as string[], delete: [] as string[] } }
  const count = { mirrored: 0, due: 0, missed: 0 }

  for (const row of rows) {
    if (row.state === 'done') continue
    const id = PREFIX + row.name
    kept.add(id)
    const record = row.code === null && row.state !== null ? (read.records.get(row.schedule) as Schedule | undefined) : undefined
    if (record === undefined) {
      found.unread.push(row.name)
      continue
    }
    const converted = trigger(record.cadence, where, now)
    if ('unmirrored' in converted) {
      found.notMirrored.push(row.name)
      log($, `${row.name} is not mirrored: ${converted.unmirrored}`, 'debug')
      continue
    }
    const task = listed.get(id)
    const mine = store[id]
    if (task !== undefined && mine === undefined) {
      found.taken.push(id)
      continue
    }
    const token = mine?.token ?? newToken()
    const prompt = taskPrompt(row.schedule, record.action, command, token)
    const hash = digest(prompt, converted.trigger)
    const description = row.summary ?? record.summary
    let wrote: Answer | undefined
    let verb: 'create' | 'update' = 'create'
    if (task === undefined) {
      // The token is stored before the create, so a task left by a crash after the create is one the store holds.
      if (mine === undefined) {
        store[id] = { token }
        await save()
      }
      wrote = await tool($, 'create_scheduled_task', { taskId: id, title: id, prompt, description, ...converted.trigger, notifyOnCompletion: false })
    } else if (mine !== undefined && mine.hash !== hash && !(mine.hash === undefined && holds(task, prompt, converted.trigger))) {
      verb = 'update'
      wrote = await tool($, 'update_scheduled_task', { taskId: id, prompt, description, ...converted.trigger })
    }
    if (wrote?.isError === true) {
      found.refused[verb].push(id)
      log($, `${verb} ${id} refused: ${wrote.text}`)
      if (verb === 'create') {
        delete store[id]
        await save()
      }
      continue
    }
    if (store[id]?.hash !== hash) {
      store[id] = { token, hash }
      await save()
    }
    count.mirrored++
    if (row.state === 'due') count.due++
    if (row.state === 'missed') count.missed++
  }

  for (const [id, task] of listed) {
    if (!id.startsWith(PREFIX) || kept.has(id)) continue
    const mine = store[id]
    // A task the mod did not create, such as one a person named board-<something>.
    if (mine === undefined) continue
    // A task whose prompt no longer carries the mod's run line was rewritten by hand: it is left, and the store lets it go.
    if (!carries(task, id.slice(PREFIX.length), mine.token)) {
      found.letGo.push(id)
      delete store[id]
      await save()
      continue
    }
    const answer = await tool($, 'delete_scheduled_task', { taskId: id })
    if (answer.isError && !NOT_FOUND.test(answer.text)) {
      found.refused.delete.push(id)
      log($, `delete ${id} refused: ${answer.text}`)
      continue
    }
    if (id in store) {
      delete store[id]
      await save()
    }
  }
  // An entry for a task that is gone and that no live schedule owns: removed by hand, or deleted just before a crash.
  const stale = Object.keys(store).filter(id => !kept.has(id) && !listed.has(id))
  if (stale.length > 0) {
    for (const id of stale) delete store[id]
    await save()
  }

  if (found.letGo.length > 0) {
    const [names, one] = [[...found.letGo].sort().join(', '), found.letGo.length === 1]
    log($, `left ${names}: ${one ? 'its prompt no longer carries' : 'their prompts no longer carry'} the run line the mod wrote`)
  }

  const parts = [`${count.mirrored} mirrored, ${count.due} due, ${count.missed} missed`]
  const named = (what: string, names: string[]) => names.length > 0 && parts.push(`${what}: ${[...names].sort().join(', ')}`)
  named('not mirrored', found.notMirrored)
  named('unread', found.unread)
  named('taken', found.taken)
  named('create refused', found.refused.create)
  named('update refused', found.refused.update)
  named('delete refused', found.refused.delete)
  say($, parts.join('; '))
}
