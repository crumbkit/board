// What a mirrored task's prompt says, and how a fired prompt names the
// schedule it runs and the run token the mod wrote into it.

import type { Action } from '../types'

const LINE = /^Board schedule: (\/schedules\/[a-z0-9][a-z0-9-]*) run ([0-9a-f]{16})$/
// The tag the Desktop app wraps a fired task's prompt in, as the live check of 1 Dec 2026 saw it.
const TAG = /^<scheduled-task name="([^"]+)" file="[^"]*">/

/** The first line of the prompt of the task that mirrors the schedule at `path`, carrying the task's run token. */
export const runLine = (path: string, token: string): string => `Board schedule: ${path} run ${token}`

/** A new run token: sixteen hex digits from the runtime's random source. */
export const newToken = (): string => crypto.randomUUID().replace(/-/g, '').slice(0, 16)

/** The prompt of the task that mirrors the schedule at `path`; `board` is the command that reaches its board, such as `board --personal`. */
export function taskPrompt(path: string, action: Action, board: string, token: string): string {
  const head = `${runLine(path, token)}\n\n`
  switch (action.kind) {
    case 'prompt':
      return head + action.prompt
    case 'task': {
      const what = action.text === undefined ? 'title' : 'title and text'
      const text = action.text === undefined ? '' : `\n\nText:\n${action.text}`
      return `${head}File one task with \`${board} tasks add\`, giving it this ${what}, then stop.\n\nTitle: ${action.title}${text}`
    }
    case 'call':
      if (action.input === undefined) return `${head}Run \`${board} call ${action.call}\`, then stop.`
      return `${head}Run \`${board} call ${action.call}\` with this JSON on stdin, then stop:\n\n${JSON.stringify(action.input)}`
  }
}

/**
 * The schedule and run token a fired prompt names: a whole line `Board
 * schedule: <path> run <token>`, the first line of every task this mod
 * writes, which the app may wrap in more text. Undefined when no line names
 * both. Whether the token is the one the mod gave that task is for the
 * caller to check against its store.
 */
export function firedRun(text: string): { schedule: string; token: string } | undefined {
  for (const line of text.split('\n')) {
    const found = LINE.exec(line.trim())
    if (found !== null) return { schedule: found[1]!, token: found[2]! }
  }
  return undefined
}

/**
 * The task, schedule and run token of a prompt the Desktop app sent when a
 * scheduled task fired: the text opens with the app's `<scheduled-task
 * name="<task id>" file="<SKILL.md path>">` tag, and the task's prompt inside
 * it carries a run line. Undefined when either is missing.
 */
export function firedTask(text: string): { id: string; schedule: string; token: string } | undefined {
  const tag = TAG.exec(text.trimStart())
  if (tag === null) return undefined
  const run = firedRun(text)
  return run === undefined ? undefined : { id: tag[1]!, ...run }
}
