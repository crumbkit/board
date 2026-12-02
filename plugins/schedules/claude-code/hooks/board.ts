// The `board` commands the mod runs, and what it reads of the machine: its
// Board machine label and its time zone.

import type { EngineInterface } from 'claude-code'

/** A refusal, as Board prints it with `--json`: its code and message. */
export type Refused = { code: string; message: string }

/** The command that reaches the configured board: the directory given, or the personal board when it is empty. */
export const boardCommand = (board: string): string[] => (board === '' ? ['board', '--personal'] : ['board', '-C', board])

function refusal(stdout: string, stderr: string, exitCode: number): Refused {
  try {
    const failure = JSON.parse(stdout) as Partial<Refused>
    if (typeof failure.code === 'string') return { code: failure.code, message: failure.message ?? '' }
  } catch {
    // not JSON: fall through to stderr
  }
  return { code: 'unknown', message: stderr.trim() || `board exited with status ${exitCode}` }
}

/** Runs `board call <target>` with `input` on stdin; resolves its output, or the refusal. */
export async function call<T>($: EngineInterface, board: string, target: string, input: object): Promise<{ output: T } | { refused: Refused }> {
  const ran = await $.process.run([...boardCommand(board), '--json', 'call', target], { stdin: JSON.stringify(input) })
  if (ran.exitCode !== 0) return { refused: refusal(ran.stdout, ran.stderr, ran.exitCode) }
  try {
    return { output: (JSON.parse(ran.stdout) as { data: { output: T } }).data.output }
  } catch {
    return { refused: { code: 'unknown', message: `board call ${target} printed no report` } }
  }
}

/** Runs `board get` on `paths`; resolves each record read by its path, or the refusal when nothing could be read. A path it could not read is left out. */
export async function get($: EngineInterface, board: string, paths: readonly string[]): Promise<{ records: Map<string, unknown> } | { refused: Refused }> {
  if (paths.length === 0) return { records: new Map() }
  const ran = await $.process.run([...boardCommand(board), '--json', 'get', ...paths])
  try {
    const report = JSON.parse(ran.stdout) as { data?: { location?: { display?: string }; record?: unknown }[] }
    if (!Array.isArray(report.data)) return { refused: refusal(ran.stdout, ran.stderr, ran.exitCode) }
    const records = new Map<string, unknown>()
    for (const each of report.data) if (each.location?.display !== undefined && each.record !== undefined) records.set(each.location.display, each.record)
    return { records }
  } catch {
    return { refused: refusal(ran.stdout, ran.stderr, ran.exitCode) }
  }
}

/** A label as Board makes one: lower case, each run of other characters one hyphen, none at either end. */
function label(text: string | undefined): string | undefined {
  const slug = (text ?? '').trim().toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-+|-+$/g, '')
  return slug === '' ? undefined : slug
}

/**
 * This machine's Board label, read as Board reads it: `BOARD_MACHINE`, else
 * the first line of `~/.config/board/machine`, else `scutil --get
 * LocalHostName`, else `hostname -s`. Undefined when none names one.
 */
export async function machine($: EngineInterface): Promise<string | undefined> {
  const variable = label(await $.env.get('BOARD_MACHINE'))
  if (variable !== undefined) return variable
  const home = await $.env.get('HOME')
  if (home !== undefined && home !== '') {
    try {
      const file = label((await $.fs.read(`${home}/.config/board/machine`)).split('\n')[0])
      if (file !== undefined) return file
    } catch {
      // no file: ask the system
    }
  }
  const scutil = await $.process.run(['scutil', '--get', 'LocalHostName']).catch(() => undefined)
  const local = scutil?.exitCode === 0 ? label(scutil.stdout) : undefined
  if (local !== undefined) return local
  const hostname = await $.process.run(['hostname', '-s']).catch(() => undefined)
  return label(hostname?.stdout)
}

/** This machine's IANA time zone: `TZ` when it names one, else the zone the runtime reports. */
export async function zone($: EngineInterface): Promise<string> {
  const variable = (await $.env.get('TZ'))?.replace(/^:/, '')
  if (variable !== undefined && variable !== '') {
    try {
      return new Intl.DateTimeFormat('en-US', { timeZone: variable }).resolvedOptions().timeZone
    } catch {
      // not a zone name: use the runtime's
    }
  }
  return Intl.DateTimeFormat().resolvedOptions().timeZone
}
