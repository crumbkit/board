// What the mod reads of the Claude Desktop app's own files, as the live check
// of 1 Dec 2026 found them. It never writes them.
//
// - Every account on the Mac keeps its task prompts in one shared folder,
//   `~/.claude/scheduled-tasks/<task id>/SKILL.md`. The app's create makes
//   the folder and refuses an id whose folder exists; its delete leaves the
//   folder.
// - Each account lists its own tasks in its own `scheduled-tasks.json`, under
//   `~/Library/Application Support/Claude/<kind>/<account>/<org>/`.

import type { EngineInterface } from 'claude-code'

import { firedRun } from './prompt'

const KINDS = ['claude-code-sessions', 'local-agent-mode-sessions']

async function home($: EngineInterface): Promise<string> {
  return (await $.env.get('HOME')) ?? ''
}

/** The folder that holds the task `id`'s SKILL.md. */
export async function folder($: EngineInterface, id: string): Promise<string> {
  return `${await home($)}/.claude/scheduled-tasks/${id}`
}

/** Whether the task `id`'s folder exists, in any account. */
export async function hasFolder($: EngineInterface, id: string): Promise<boolean> {
  return $.fs.exists(await folder($, id)).catch(() => false)
}

/** The schedule and token of the run line in the task `id`'s SKILL.md; undefined when it has none or cannot be read. */
export async function runLineOf($: EngineInterface, id: string): Promise<{ schedule: string; token: string } | undefined> {
  const text = await $.fs.read(`${await folder($, id)}/SKILL.md`).catch(() => undefined)
  return typeof text === 'string' ? firedRun(text) : undefined
}

async function names($: EngineInterface, path: string): Promise<string[] | undefined> {
  const entries = await $.fs.list(path).catch(() => undefined)
  return entries?.filter(e => e.kind === 'dir').map(e => e.name)
}

/**
 * The ids every account on this Mac lists, this one's included; undefined
 * when the app's folder cannot be listed, or when a list file exists but
 * cannot be read or parsed, as while the app rewrites it. An org folder with
 * no list file lists nothing.
 */
export async function listedAnywhere($: EngineInterface): Promise<Set<string> | undefined> {
  const root = `${await home($)}/Library/Application Support/Claude`
  const ids = new Set<string>()
  let readable = false
  for (const kind of KINDS) {
    const accounts = await names($, `${root}/${kind}`)
    if (accounts === undefined) continue
    readable = true
    for (const account of accounts) {
      for (const org of (await names($, `${root}/${kind}/${account}`)) ?? []) {
        const path = `${root}/${kind}/${account}/${org}/scheduled-tasks.json`
        try {
          if (!(await $.fs.exists(path))) continue
          const file = JSON.parse(await $.fs.read(path)) as { scheduledTasks?: { id?: unknown }[] }
          for (const task of file.scheduledTasks ?? []) if (typeof task.id === 'string') ids.add(task.id)
        } catch {
          return undefined
        }
      }
    }
  }
  return readable ? ids : undefined
}
