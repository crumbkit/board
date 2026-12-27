import type { EngineInterface } from 'claude-code'

// Finds the boards that mount a repository. A board mounts it when the clone
// that one of the board's own mounts names has the repository as its origin.

/** The pointer files of a board's own mounts whose clone is on this machine. */
const MOUNTS = "SELECT path FROM mounts WHERE source = 'worktree' AND code IS NULL"

/**
 * The repository a remote or a web address names, as `host/owner/name`.
 * It is in lower case, as GitHub ignores case. A directory names none.
 */
export function repository(remote: string): string | undefined {
  const url = /^[a-z][a-z+]*:\/\/(?:[^/]*@)?([^/:@]+)(?::\d+)?\/(.+)$/i.exec(remote)
  const [, host, path] = url ?? /^(?:[^/]*@)?([^/:@]+):(?!\/\/)(.+)$/.exec(remote) ?? []
  if (host === undefined || path === undefined) return undefined
  // An ssh alias such as github.com-work, and the hosts GitHub also answers on.
  const known = host.toLowerCase().replace(/^(?:(?:ssh|www)\.)?github\.com(?:-[^.]*)?$/, 'github.com')
  return `${known}/${path.toLowerCase().replace(/^\/+|\/+$/g, '').replace(/\.git$/, '')}`
}

// The Bash call that opened the pull request answers the agent only after the
// lookup, so a slow or hung git, board or gh holds it no longer than this.
const LIMIT_MS = 5000

/**
 * Runs a command of the lookup within the time limit. A command that runs out
 * of time or cannot start ends the lookup: the error names only the program,
 * as the command's arguments can name the repository.
 */
export async function run($: EngineInterface, argv: string[]) {
  try {
    return await $.process.run(argv, { timeoutMs: LIMIT_MS })
  } catch {
    throw new Error(`${argv[0]} did not answer within ${LIMIT_MS / 1000} s`)
  }
}

/** What a command prints, or undefined when it fails. */
async function output($: EngineInterface, argv: string[]): Promise<string | undefined> {
  const ran = await run($, argv)
  return ran.exitCode === 0 ? ran.stdout.trim() : undefined
}

/** `path` as a pointer or a configuration file in `from` writes it, made absolute. */
const absolute = (path: string, from: string, home: string) =>
  path.startsWith('~/') ? `${home}${path.slice(1)}` : path.startsWith('/') ? path : `${from}/${path}`

/** The boards Board's own configuration file lists, the personal one included. */
async function listed($: EngineInterface, home: string): Promise<string[]> {
  const dir = `${(await $.env.get('XDG_CONFIG_HOME')) || `${home}/.config`}/board`
  if (!(await $.fs.exists(`${dir}/config.json`))) return []
  const { boards = [], personal } = JSON.parse((await $.fs.read(`${dir}/config.json`)) || '{}') as { boards?: string[]; personal?: string }
  return [...boards, ...(personal === undefined ? [] : [personal])].map(board => absolute(board, dir, home))
}

/** Each of `board`'s own mounts that names a clone: its logical path, such as `/repos/widgets`, and the clone. */
async function clones($: EngineInterface, board: string, home: string): Promise<{ mount: string; clone: string }[]> {
  const rows = await output($, ['board', '-C', board, '--json', 'query', MOUNTS, '--all'])
  if (rows === undefined) throw new Error(`board could not list the mounts of ${board}`)
  const { data } = JSON.parse(rows) as { data: [string][] }
  // The index keeps one clone for each commit, so a fork at the same commit
  // could stand for the original there. The pointer's file names its own. A
  // pointer to a path in another board names no clone of this board.
  const named = await Promise.all(
    data.map(async ([path]) => {
      const pointer = JSON.parse(await $.fs.read(`${board}/${path}`)) as { repo?: string; checkout?: { repo?: string } }
      const repo = pointer.checkout?.repo ?? pointer.repo
      return repo === undefined ? undefined : { mount: `/${path.replace(/\.json$/, '')}`, clone: absolute(repo, board, home) }
    }),
  )
  return named.filter(found => found !== undefined)
}

/** A board that mounts the repository: its root, and the logical path of its mount. */
export type Holder = { root: string; mount: string }

/**
 * The boards that mount `wanted`, and how many boards were read: the one
 * holding `start`, those Board's configuration lists, and each board one of
 * these mounts. When the one holding `start` mounts `wanted`, it is `own` and
 * the lookup stops; otherwise `others` lists each board that does, in the
 * order they were read. Throws when a board's mounts cannot be read, and when
 * a command does not answer in time.
 */
export async function boardsMounting(
  $: EngineInterface,
  start: string,
  wanted: string | undefined,
): Promise<{ own: Holder | undefined; others: Holder[]; read: number }> {
  const home = (await $.env.get('HOME')) ?? ''
  const directories = [start, ...(await listed($, home))]
  const read = new Set<string>()
  const others: Holder[] = []
  // The loop also reaches the directories it adds.
  for (const directory of directories) {
    const root = await output($, ['git', '-C', directory, 'rev-parse', '--show-toplevel'])
    if (root === undefined || read.has(root) || !(await $.fs.exists(`${root}/.board/board.json`))) continue
    read.add(root)
    const mounted = await clones($, root, home)
    const origins = await Promise.all(mounted.map(({ clone }) => output($, ['git', '-C', clone, 'remote', 'get-url', 'origin'])))
    const match = mounted.find((_, i) => origins[i] !== undefined && repository(origins[i]) === wanted)
    if (match !== undefined) {
      const holder = { root, mount: match.mount }
      if (directory === start) return { own: holder, others: [], read: read.size }
      others.push(holder)
    }
    directories.push(...mounted.map(({ clone }) => clone))
  }
  return { own: undefined, others, read: read.size }
}

/** A shared actor shape: `{session, program, person, agent}`, each part optional. */
type Actor = { session?: string; program?: string; person?: string; agent?: string }

/**
 * Who acts in this session: Claude Code, and the session by the `local_` id
 * the desktop app names. Outside the desktop app the session's own id names
 * no `local_` session, so it is kept as the agent.
 */
export async function actor($: EngineInterface): Promise<Actor> {
  const host = await $.env.get('CLAUDE_CODE_HOST_SESSION_ID')
  if (host?.startsWith('local_')) return { program: 'claude-code', session: host }
  return { program: 'claude-code', agent: await $.session.id() }
}
