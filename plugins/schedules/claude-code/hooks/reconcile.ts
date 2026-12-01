// One reconcile: make the Desktop app's `board-` scheduled tasks match the
// Board schedules meant for Claude Code on this machine. It holds the lock
// (lock.ts), reads `schedules.due`, the schedule records and
// `list_scheduled_tasks`, and writes no task when any of those reads fails.
//
// The store keeps, for each task the mod created, the schedule it mirrors,
// the run token in its prompt and a digest of what it wrote. A new task's
// token is stored before the create and its digest after, and an update's or
// delete's store write follows the tool call, so a crash between the two is
// repaired by the next reconcile. The run line in a task's prompt, read from
// the list or from its SKILL.md, is the evidence that the mod made it: a
// store entry lost to a crash is taken back from it.
//
// Every account on the Mac shares one folder of prompts, and each account
// lists its own tasks. A schedule fires in one account only: the one whose
// session created its task. A session of any other account sees the task in
// that account's list and leaves it, keeping its store entry. A `board-` task
// whose prompt carries no run line of the mod's was made by someone else, and
// the mod never rewrites or deletes it.

import type { EngineInterface } from 'claude-code'

import type { Action, Cadence, Mirrored, Trigger } from '../types'
import { boardCommand, call, get, machine, zone } from './board'
import { digest, trigger } from './cadence'
import { hasFolder, listedAnywhere, runLineOf } from './desktop'
import { locked } from './lock'
import { firedRun, newToken, runLine, taskPrompt } from './prompt'
import { PREFIX, load, put } from './store'

export { KEY, PREFIX } from './store'
export const SERVER = 'scheduled-tasks'
const HARNESS = 'claude-code'
/** How many ids, `board-<name>` then `board-<name>-2` and on, a schedule may try before the mod gives up. */
const IDS = 20
const NOT_FOUND = /^Scheduled task ".*" not found|task not found during delete/

type Row = { name: string; schedule: string; summary: string | null; state: 'missed' | 'due' | 'ok' | 'done' | null; code: string | null }
type Schedule = { summary: string; cadence: Cadence; action: Action }
type Listed = { taskId: string; cronExpression?: string; fireAt?: string; prompt?: string }
type Answer = { isError: boolean; text: string }
/** The schedule name and token of the run line in each `board-` task's prompt that has one, by task id. */
type Evidence = Map<string, { schedule: string; token: string }>
type Seen = { store: Mirrored; listed: Map<string, Listed>; anywhere: Set<string> | undefined; lines: Evidence }
type Placed = { id: string } | { skip: 'taken' | 'elsewhere' | 'unsure'; id: string }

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

/** The run line of each `board-` task any account lists: from the listed prompt where this account's list shows one, else from its SKILL.md. */
async function evidence($: EngineInterface, listed: Map<string, Listed>, anywhere: Set<string> | undefined): Promise<Evidence> {
  const found: Evidence = new Map()
  for (const id of new Set([...listed.keys(), ...(anywhere ?? [])])) {
    if (!id.startsWith(PREFIX)) continue
    const shown = listed.get(id)?.prompt
    const line = shown === undefined ? await runLineOf($, id) : firedRun(shown)
    if (line !== undefined) found.set(id, { schedule: line.schedule.slice('/schedules/'.length), token: line.token })
  }
  return found
}

/**
 * Where schedule `name`'s task is, or should be made: the id to create or
 * update, or why it is skipped. In order: a task this account lists that the
 * store holds for it, or whose prompt carries its run line; a task another
 * account lists for it, which that account keeps; a held id whose create a
 * crash cut short; else a fresh id, because the app refuses an id whose
 * folder a deleted task left.
 */
async function place($: EngineInterface, name: string, seen: Seen): Promise<Placed> {
  const { store, listed, anywhere, lines } = seen
  const primary = PREFIX + name
  const held = Object.keys(store).filter(id => store[id]?.schedule === name)
  const ours = held.find(id => listed.has(id))
  if (ours !== undefined) return { id: ours }
  const carrying = [...lines].filter(([id, line]) => store[id] === undefined && line.schedule === name).map(([id]) => id)
  const shown = carrying.find(id => listed.has(id))
  if (shown !== undefined) {
    await put($, store, shown, { schedule: name, token: lines.get(shown)?.token ?? '' })
    return { id: shown }
  }
  const other = [...held, ...carrying].find(id => anywhere?.has(id) === true)
  if (other !== undefined) return { skip: 'elsewhere', id: other }

  const folders = new Map<string, boolean>()
  const folder = async (id: string): Promise<boolean> => {
    if (!folders.has(id)) folders.set(id, await hasFolder($, id))
    return folders.get(id) === true
  }
  for (const id of held) if (!(await folder(id))) return { id }
  if (anywhere === undefined) {
    // The other accounts cannot be read, so a held task, or a folder carrying this schedule's run line, may be live in one of them.
    if (held[0] !== undefined) return { skip: 'unsure', id: held[0] }
    if ((await folder(primary)) && (await runLineOf($, primary))?.schedule === `/schedules/${name}`) return { skip: 'unsure', id: primary }
  }
  // Each held id now has a folder that no account lists: a task deleted by hand, whose folder blocks its id.
  for (const id of held) await put($, store, id, undefined, store[id]?.token)
  const listedAt = (id: string) => listed.has(id) || anywhere?.has(id) === true
  if (listedAt(primary) && store[primary] === undefined && !lines.has(primary)) return { skip: 'taken', id: primary }
  for (let n = 1; n <= IDS; n++) {
    const id = n === 1 ? primary : `${primary}-${n}`
    if (!listedAt(id) && store[id] === undefined && !(await folder(id))) return { id }
  }
  return { skip: 'taken', id: primary }
}

/** Runs one reconcile against `board`, the configured board directory, unless another session's reconcile holds the lock. */
export async function reconcile($: EngineInterface, board: string): Promise<void> {
  const tools = await $.tool.list()
  if (!tools.some(t => t.name === `mcp__${SERVER}__list_scheduled_tasks`)) return say($, `no ${SERVER} server in this session, nothing mirrored`)
  if ((await locked($, () => once($, board))) === 'busy') say($, 'another session is reconciling, the next tick tries again')
}

/** One reconcile, under the lock. A failed read stops it before any write. */
async function once($: EngineInterface, board: string): Promise<void> {
  const here = await machine($)
  const due = await call<{ rows: Row[] }>($, board, 'schedules.due', { all: true, harness: HARNESS, ...(here === undefined ? {} : { machine: here }) })
  if ('refused' in due) return say($, `due failed (${due.refused.code}), nothing changed`)
  const rows = due.output.rows
  const live = rows.filter(r => r.code === null && r.state !== null && r.state !== 'done')
  const read = await get($, board, live.map(r => r.schedule))
  if ('refused' in read) return say($, `reading the schedules failed (${read.refused.code}), nothing changed`)
  const listed = await list($)
  if (listed === undefined) return say($, 'list_scheduled_tasks failed, nothing changed')

  const anywhere = await listedAnywhere($)
  const seen: Seen = { store: await load($), listed, anywhere, lines: await evidence($, listed, anywhere) }
  const store = seen.store
  const [where, now] = [await zone($), await $.clock.now()]
  const command = boardCommand(board).join(' ')
  // The names of the schedules still meant for this harness and machine, whose tasks no delete touches.
  const keep = new Set(rows.filter(r => r.state !== 'done').map(r => r.name))
  const found = {
    notMirrored: [] as string[],
    unread: [] as string[],
    taken: [] as string[],
    elsewhere: [] as string[],
    unsure: [] as string[],
    letGo: [] as string[],
    refused: { create: [] as string[], update: [] as string[], delete: [] as string[] },
  }
  const count = { mirrored: 0, due: 0, missed: 0 }
  const counted = (row: Row) => {
    count.mirrored++
    if (row.state === 'due') count.due++
    if (row.state === 'missed') count.missed++
  }

  for (const row of rows) {
    if (row.state === 'done') continue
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
    const placed = await place($, row.name, seen)
    if ('skip' in placed) {
      found[placed.skip].push(placed.id)
      if (placed.skip === 'elsewhere') counted(row)
      continue
    }
    const { id } = placed
    const task = listed.get(id)
    const mine = store[id]
    // A task that got the id before the create this token was stored for: it is someone else's, and never rewritten.
    if (task !== undefined && mine !== undefined && mine.hash === undefined && !carries(task, row.name, mine.token)) {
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
      if (mine === undefined) await put($, store, id, { schedule: row.name, token })
      wrote = await tool($, 'create_scheduled_task', { taskId: id, title: id, prompt, description, ...converted.trigger, notifyOnCompletion: false })
    } else if (mine !== undefined && mine.hash !== hash && !(mine.hash === undefined && holds(task, prompt, converted.trigger))) {
      verb = 'update'
      wrote = await tool($, 'update_scheduled_task', { taskId: id, prompt, description, ...converted.trigger })
    }
    if (wrote?.isError === true) {
      found.refused[verb].push(id)
      log($, `${verb} ${id} refused: ${wrote.text}`)
      // Only a token this reconcile drew is dropped, and only while the store still holds it.
      if (verb === 'create' && mine === undefined) await put($, store, id, undefined, token)
      continue
    }
    if (store[id]?.hash !== hash) await put($, store, id, { schedule: row.name, token, hash })
    counted(row)
  }

  for (const [id, task] of listed) {
    const mine = store[id]
    // A task the mod did not create, such as one a person named board-<something>, or one a live schedule still owns.
    if (!id.startsWith(PREFIX) || mine === undefined || keep.has(mine.schedule)) continue
    // A task whose prompt no longer carries the mod's run line was rewritten by hand: it is left, and the store lets it go.
    if (!carries(task, mine.schedule, mine.token)) {
      found.letGo.push(id)
      await put($, store, id, undefined)
      continue
    }
    const answer = await tool($, 'delete_scheduled_task', { taskId: id })
    if (answer.isError && !NOT_FOUND.test(answer.text)) {
      found.refused.delete.push(id)
      log($, `delete ${id} refused: ${answer.text}`)
      continue
    }
    await put($, store, id, undefined)
  }
  // An entry for a task no account lists and no live schedule owns: removed by hand, or deleted just before a crash.
  // With the other accounts unread, an entry missing here may be another account's, so it is kept.
  if (anywhere !== undefined) {
    for (const [id, mine] of Object.entries(store)) {
      if (!keep.has(mine.schedule) && !listed.has(id) && !anywhere.has(id)) await put($, store, id, undefined)
    }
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
  named('in another account', found.elsewhere)
  named('other accounts unread', found.unsure)
  named('create refused', found.refused.create)
  named('update refused', found.refused.update)
  named('delete refused', found.refused.delete)
  say($, parts.join('; '))
}
