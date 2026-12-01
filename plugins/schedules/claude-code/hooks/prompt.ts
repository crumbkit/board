// What a mirrored task's prompt says, and how a fired prompt names the
// schedule it runs.

import type { Action } from '../types'

const LINE = /^Board schedule: (\/schedules\/[a-z0-9][a-z0-9-]*)$/
// The Desktop app may wrap a stored prompt in a tag that names the task.
const TAG = /<scheduled-task\b[^>]*\bname="board-([a-z0-9][a-z0-9-]*)"/

/** The prompt of the task that mirrors the schedule at `path`; `board` is the command that reaches its board, such as `board --personal`. */
export function taskPrompt(path: string, action: Action, board: string): string {
  const head = `Board schedule: ${path}\n\n`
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
 * The schedule a fired prompt names: a whole line `Board schedule: <path>`,
 * the first line of every task this mod writes, or a `board-<name>` task in
 * the Desktop app's scheduled-task tag. Undefined when it names none.
 */
export function scheduleOf(text: string): string | undefined {
  for (const line of text.split('\n')) {
    const found = LINE.exec(line.trim())
    if (found !== null) return found[1]
  }
  const tag = TAG.exec(text)
  return tag === null ? undefined : `/schedules/${tag[1]}`
}
