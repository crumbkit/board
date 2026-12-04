// What the write guard reads from git, the board config and `board`, and the
// words of each refusal. Pure functions, so the tests can pin every word.

/**
 * A mount in a known board: the board's directory, the mount's path, the
 * repository's directory (null when Board cannot read it) and the file of the
 * mount record, relative to the board.
 */
export type Mount = { board: string; mount: string; repo: string | null; record: string }

/** What `board get` answered for the change a brief names. */
export type Change =
  | { kind: 'found'; mount: string; phase: string; plan: string | null }
  | { kind: 'missing' }
  | { kind: 'failed'; why: string }

const BRIEF = /^board-brief:\s*(\/changes\/\S+)$/

/**
 * The change `text` names as `board-brief: /changes/<name>`, or null. The
 * first non-empty line is either that line or `{`, which opens the JSON
 * object `changes.brief` prints; its `brief_line` field then holds the line.
 */
export function briefOf(text: string): string | null {
  const lines = text.split('\n')
  const at = lines.findIndex(line => line.trim() !== '')
  const first = lines[at]?.trim()
  if (first !== '{') return first?.match(BRIEF)?.[1] ?? null
  // Board prints the object pretty, so it ends at the first line that is `}`
  // with nothing but a line end after it: every nested brace is indented.
  const end = lines.findIndex((line, i) => i > at && line.trimEnd() === '}')
  if (end < 0) return null
  let line: unknown
  try {
    line = (JSON.parse(lines.slice(at, end + 1).join('\n')) as { brief_line?: unknown }).brief_line
  } catch {
    return null
  }
  return typeof line === 'string' ? (line.match(BRIEF)?.[1] ?? null) : null
}

/** The repository's own directory from `git rev-parse --git-common-dir`, so a worktree names its repository. */
export function repositoryOf(commonDir: string): string {
  const dir = commonDir.trim().replace(/\/+$/, '')
  return dir.endsWith('/.git') ? dir.slice(0, -'/.git'.length) : dir
}

/**
 * The repository an origin URL names, as `host/owner/name` in lower case, or
 * null for an empty URL. ssh (`git@host:path`, `ssh://`) and http(s) forms of
 * one repository, with or without `.git`, give the same answer.
 */
export function originOf(url: string): string | null {
  const trimmed = url.trim()
  if (trimmed === '') return null
  const scp = trimmed.match(/^[^/@:]+@([^/:]+):(.*)$/)
  const parts = scp ?? trimmed.match(/^[a-z+]+:\/\/(?:[^@/]+@)?([^/:]+)(?::\d+)?\/(.*)$/i)
  const [host, path] = parts === null ? ['', trimmed] : [parts[1]!, parts[2]!]
  const name = path.replace(/\/+$/, '').replace(/\.git$/, '').replace(/^\/+/, '')
  return `${host}/${name}`.replace(/^\//, '').toLowerCase()
}

/**
 * The directory an origin URL names when it is a local path or a `file://`
 * URL, or null for a remote URL. A relative path is taken from `repo`, the
 * repository's own directory.
 */
export function localOrigin(url: string, repo: string): string | null {
  const trimmed = url.trim()
  const file = trimmed.match(/^file:\/\/[^/]*(\/.*)$/i)
  if (file !== null) return decodeURIComponent(file[1]!)
  if (trimmed.startsWith('/')) return trimmed
  if (trimmed.startsWith('./') || trimmed.startsWith('../')) return `${repo}/${trimmed}`
  return null
}

/** Each repository's origin from the ORIGINS script, `<repo>\t<url>` per line, by repository. */
export function parseOrigins(stdout: string): Map<string, string | null> {
  const origins = new Map<string, string | null>()
  for (const line of stdout.split('\n')) {
    const tab = line.indexOf('\t')
    if (tab > 0) origins.set(line.slice(0, tab), originOf(line.slice(tab + 1)))
  }
  return origins
}

function parseJson(text: string): unknown {
  try {
    return JSON.parse(text)
  } catch {
    return undefined
  }
}

/** The known boards' directories from the board config, or a reason it cannot be read. */
export function parseBoards(stdout: string): string[] | { why: string } {
  const config = parseJson(stdout) as { boards?: unknown } | undefined
  const boards = config?.boards
  if (Array.isArray(boards) && boards.every(b => typeof b === 'string')) return boards
  return { why: 'the board config is not JSON with a `boards` list of directories' }
}

const trimmed = (dir: string) => dir.replace(/(.)\/+$/, '$1')

/**
 * Whether two directories are the same: equal whole, with trailing slashes
 * trimmed. So a board inside a larger repository does not exempt that
 * repository. The caller follows symbolic links on both sides first.
 */
export function sameDirectory(a: string, b: string): boolean {
  return trimmed(a) === trimmed(b)
}

/** The SQL that lists a board's own mounts with the directory of each repository. */
export const MOUNTS_SQL =
  'SELECT e.logical, CASE WHEN m.code IS NULL THEN s.repository END, m.path FROM mounts m ' +
  'LEFT JOIN sources s ON s.source = m.target JOIN entries e ON e.source = m.source AND e.path = m.path ' +
  "WHERE m.source = 'worktree'"

/** The mounts in a `board --json query` report of MOUNTS_SQL, or null when it is not one. */
export function parseMounts(board: string, stdout: string): Mount[] | null {
  const report = parseJson(stdout) as { schema?: unknown; data?: unknown } | undefined
  if (report?.schema !== 'board/query-report/v2' || !Array.isArray(report.data)) return null
  return report.data
    .filter(
      (row): row is [string, string | null, string] =>
        Array.isArray(row) &&
        typeof row[0] === 'string' &&
        (typeof row[1] === 'string' || row[1] === null) &&
        typeof row[2] === 'string',
    )
    .map(([mount, repo, record]) => ({ board, mount, repo: repo?.replace(/\/+$/, '') ?? null, record }))
}

/** The change in a `board --json get` report. */
export function parseChange(stdout: string): Change {
  const report = parseJson(stdout) as
    | {
        data?: { record?: { mount?: unknown; phase?: unknown; plan?: unknown } }[]
        failures?: { code?: unknown; message?: unknown }[]
      }
    | undefined
  const record = report?.data?.[0]?.record
  if (typeof record?.mount === 'string' && typeof record.phase === 'string') {
    const plan = typeof record.plan === 'string' ? record.plan : null
    return { kind: 'found', mount: record.mount, phase: record.phase, plan }
  }
  const failure = report?.failures?.[0]
  if (failure?.code === 'board::path::not_found') return { kind: 'missing' }
  if (typeof failure?.code === 'string') return { kind: 'failed', why: `${failure.code}: ${String(failure.message)}` }
  return { kind: 'failed', why: 'it printed no change record' }
}

/** What `board get` answered for a change's `<change>/prototype`. */
export type Kind = { kind: 'prototype' } | { kind: 'build' } | { kind: 'failed'; why: string }

/**
 * The change's kind from a `board --json get` report of `<change>/prototype`:
 * a prototype when a prototype record is there and a build change when
 * nothing is. Anything else fails, so a prototype record Board does not read
 * never lets a prototype's builder off its branch.
 */
export function parseKind(stdout: string): Kind {
  const report = parseJson(stdout) as
    | { data?: { record?: { $type?: unknown } }[]; failures?: { code?: unknown; message?: unknown }[] }
    | undefined
  const found = report?.data?.[0]?.record?.$type
  if (found === 'changes/prototype/v1') return { kind: 'prototype' }
  if (found !== undefined) return { kind: 'failed', why: `it holds a ${String(found)}, not a changes/prototype/v1` }
  const failure = report?.failures?.[0]
  if (failure?.code === 'board::path::not_found') return { kind: 'build' }
  if (typeof failure?.code === 'string') return { kind: 'failed', why: `${failure.code}: ${String(failure.message)}` }
  return { kind: 'failed', why: 'it printed no prototype record' }
}

/**
 * Whether a `board --json check --healthy` report of one record says Board
 * reads it, or the code and reason that say why not. `board get` prints a
 * degraded record as it prints a valid one, so the guard asks `check`.
 */
export function parseHealth(stdout: string): { kind: 'ok' } | { kind: 'failed'; why: string } {
  const report = parseJson(stdout) as
    | { schema?: unknown; data?: { status?: unknown; code?: unknown; reason?: unknown }[]; code?: unknown; message?: unknown }
    | undefined
  const entry = report?.data?.[0]
  if (report?.schema === 'board/check-report/v2' && entry?.status === 'ok') return { kind: 'ok' }
  if (typeof entry?.code === 'string') return { kind: 'failed', why: `${entry.code}: ${String(entry.reason)}` }
  if (typeof report?.code === 'string') return { kind: 'failed', why: `${report.code}: ${String(report.message)}` }
  return { kind: 'failed', why: 'it printed no check of the record' }
}

/**
 * The refusal of an edit of the board config. Each board record refusal names `file` as the absolute real path the
 * guard judged, which a bypass grant takes as its scope.
 */
export const configRecord = (file: string) =>
  `changes::guard::config: ${file} is the board config, which changes only outside an agent's Edit, ` +
  'Write and NotebookEdit. Ask the owner to change it.'

/** The refusal of an edit of a change record. */
export const changeRecord = (file: string, board: string) =>
  `changes::guard::board_record: ${file} is a change record of the board at ${board}, which changes only ` +
  `through board commands. Use \`board -C ${board} call changes.start\`, \`changes.attach\` or ` +
  '`changes.advance`, or `board put` to drop a change.'

/** The refusal of an edit of a mount record. */
export const mountRecord = (file: string, at: Mount) =>
  `changes::guard::board_record: ${file} is the mount record of ${at.mount} in the board at ${at.board}, ` +
  `which changes only through board commands. Use \`board -C ${at.board} mount update ${at.mount}\` to ` +
  'follow its repository, or `board put` to change the mount.'

/**
 * Whether `relative`, a path inside a board, is a record only board commands change: a change at
 * `changes/<name>.json`, its prototype at `changes/<name>/prototype.json`, or a plan, which lists the records
 * attached, at `changes/<name>/plans/<stamp>.json`. A plan's Markdown text stays writable.
 */
export const isChangeRecord = (relative: string) =>
  /^changes\/[^/]+(\/prototype|\/plans\/[^/]+)?\.json$/.test(relative)

/** The advice for an edit the guard cannot check; the edit runs. */
export const unknown = (file: string, why: string) =>
  `changes::guard::unknown: this edit of ${file} ran. The guard could not tell whether it belongs to a change: ` +
  `${why}. Run the command that failed to see why; the next edit is checked again.`

/** Whether `path` ends like a change record or a mount record, for when the config that names the boards is unreadable. */
export const looksLikeRecord = (path: string) =>
  /(^|\/)(changes\/[^/]+(\/prototype|\/plans\/[^/]+)?|repos\/.+)\.json$/i.test(path)

/** The refusal of an edit of a file in a known board's checkout that the guard cannot check. */
export const unknownRecord = (file: string, why: string) =>
  `changes::guard::unknown: the guard could not tell whether ${file} is a record of a board: ${why}. This edit ` +
  'was refused, since a board record changes only through board commands; fix what failed and try again.'

/** The advice for an agent with no brief, or whose brief names a change no board that mounts the file holds. */
export function noBrief(file: string, at: Mount, named: string | null): string {
  const said =
    named === null
      ? 'this agent did not start from the brief of a change'
      : `this agent's brief names ${named}, which the board at ${at.board} does not hold`
  return (
    `changes::guard::no_brief: this edit of ${file} ran. ${file} is in ${at.mount}, which the board at ${at.board} ` +
    `mounts, and ${said}. Work on a mounted repository lands through a change: ` +
    `\`board -C ${at.board} changes start --mount ${at.mount} --title '<title>'\`, then build from ` +
    `\`board -C ${at.board} call changes.brief --path /changes/<name>\`.`
  )
}

/** The only branch a prototype's builder may edit: `proto/<name>`. */
export const prototypeBranch = (name: string) => `proto/${name.replace(/\/+$/, '').split('/').pop()}`

/**
 * The advice for a change, or null when its builder edits `file` as the change expects. `file` is checked out on
 * `branch` ('' when detached). `prototype` says whether a prototype record sits at `<name>/prototype`.
 */
export function judge(
  file: string,
  at: Mount,
  name: string,
  change: { mount: string; phase: string },
  prototype: boolean,
  branch: string,
): string | null {
  if (change.phase === 'paused') {
    return (
      `changes::guard::not_building: this edit of ${file} ran. ${name} is paused, and a change takes edits in ` +
      `build. Run \`board -C ${at.board} call changes.resume --path ${name}\` when the cap allows.`
    )
  }
  if (change.phase !== 'build') {
    return (
      `changes::guard::not_building: this edit of ${file} ran. ${name} is in phase ${change.phase}, and a change ` +
      `takes edits in build. Run \`board -C ${at.board} call changes.advance --path ${name}\` once its plan gate passes.`
    )
  }
  if (change.mount !== at.mount) {
    return (
      `changes::guard::wrong_mount: this edit of ${file} ran. ${name} is a change to ${change.mount}, and ${file} ` +
      `is in ${at.mount}. Work on ${at.mount} lands through a change to it: ` +
      `\`board -C ${at.board} changes start --mount ${at.mount} --title '<title>'\`.`
    )
  }
  const only = prototypeBranch(name)
  if (prototype && branch !== only) {
    const on = branch === '' ? 'a detached HEAD' : `branch ${branch}`
    return (
      `changes::guard::wrong_branch: this edit of ${file} ran. ${name} is a prototype, which edits ${file} on ` +
      `branch ${only}, and the file's checkout is on ${on}. Run \`git switch -c ${only}\` there, or ` +
      `\`git switch ${only}\` once it exists.`
    )
  }
  return null
}
