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

/** The clone each of `board`'s own mounts names. */
async function clones($: EngineInterface, board: string, home: string): Promise<string[]> {
  const rows = await output($, ['board', '-C', board, '--json', 'query', MOUNTS, '--all'])
  if (rows === undefined) throw new Error(`board could not list the mounts of ${board}`)
  const { data } = JSON.parse(rows) as { data: [string][] }
  // The index keeps one clone for each commit, so a fork at the same commit
  // could stand for the original there. The pointer's file names its own.
  const named = await Promise.all(
    data.map(async ([path]) => {
      const pointer = JSON.parse(await $.fs.read(`${board}/${path}`)) as { repo?: string; checkout?: { repo?: string } }
      return pointer.checkout?.repo ?? pointer.repo
    }),
  )
  return named.filter(repo => repo !== undefined).map(repo => absolute(repo, board, home))
}

/**
 * The roots of the boards that mount `wanted`, and how many boards were read:
 * the one holding `start`, those Board's configuration lists, and each board
 * one of these mounts. The one holding `start` is the only answer when it
 * mounts `wanted`. Throws when a board's mounts cannot be read, and when a
 * command does not answer in time.
 */
export async function boardsMounting($: EngineInterface, start: string, wanted: string | undefined): Promise<{ roots: string[]; read: number }> {
  const home = (await $.env.get('HOME')) ?? ''
  const directories = [start, ...(await listed($, home))]
  const read = new Set<string>()
  const roots: string[] = []
  // The loop also reaches the directories it adds.
  for (const directory of directories) {
    const root = await output($, ['git', '-C', directory, 'rev-parse', '--show-toplevel'])
    if (root === undefined || read.has(root) || !(await $.fs.exists(`${root}/.board/board.json`))) continue
    read.add(root)
    const mounted = await clones($, root, home)
    const origins = await Promise.all(mounted.map(clone => output($, ['git', '-C', clone, 'remote', 'get-url', 'origin'])))
    if (origins.some(origin => origin !== undefined && repository(origin) === wanted)) {
      if (directory === start) return { roots: [root], read: read.size }
      roots.push(root)
    }
    directories.push(...mounted)
  }
  return { roots, read: read.size }
}
