import type { EngineInterface, Register } from 'claude-code'

import { codeIn, refusal, required, writes } from './command'
import type { Write } from './command'
import { named, unconfirmed } from './named'

// The mod writes nothing. It refuses a Bash call only when it is sure the call
// writes to GitHub and a boundary covers that destination; when anything it
// reads fails, the call runs as it would without the mod (README.md says why).
// In a checkout a boundary covers, a command with a gh word must also be a
// plain chain of simple commands (shell.ts), and a gh write must name its
// repository in a form named.ts reads, and is checked against that
// repository; any other is refused with github::repo::required. Elsewhere,
// and when board fails, only the check above runs.
// It reads the code spans and fenced blocks of an Agent call's prompt by the
// same rules, and advises the lead and the builder of each covered write,
// which the builder's own Bash call would be refused; it never refuses the call.
//
// `github.covers` decides the destination and whether a boundary covers it, by
// the sending actions' own rules. It reads the git config and the board mount
// of the directory the command names, before the person has approved the
// command: git config there is read, though no git hook runs. Every value
// reaches the shell as a positional parameter, never as script text.

const PATH = '"$HOME/.local/bin:/opt/homebrew/bin:/usr/local/bin:$PATH"'
// Starts in the write's directory, $1, relative to the session's, and runs board with the rest.
const COVERS = `d=$1; shift; case $d in "~"*) d="$HOME\${d#"~"}" ;; esac
[ -z "$d" ] || cd "$d" 2>/dev/null || exit 3
PATH=${PATH} exec board --json --personal call github.covers "$@"`

// A slow or hung board holds the Bash call no longer than this.
const TIMEOUT_MS = 5000

/** What `github.covers` answers about a write in a directory: the first destination a boundary covers, and whether the script could enter the directory. */
type Answer = { to: string | null; entered: boolean }

/** The first destination of `write` a boundary covers, null when none is or `github.covers` fails, and whether the directory could be entered (exit 3 says it could not). */
async function covered($: EngineInterface, write: Write, dir: string): Promise<Answer> {
  const args = ['--action', write.action]
  if (write.repo !== undefined) args.push('--repo', write.repo)
  else if (write.remote) args.push('--remote', write.remote)
  const ran = await $.process.run(['/bin/sh', '-c', COVERS, 'sh', dir, ...args], { timeoutMs: TIMEOUT_MS })
  if (ran.exitCode !== 0) return { to: null, entered: ran.exitCode !== 3 }
  try {
    const report = JSON.parse(ran.stdout) as { data?: { output?: { covered?: { to?: unknown }[] } } }
    const to = report.data?.output?.covered?.[0]?.to
    return { to: typeof to === 'string' ? to : null, entered: true }
  } catch {
    return { to: null, entered: true }
  }
}

/** `covered`, asked once for each directory, action, repository and remote. */
function asker($: EngineInterface): (write: Write, dir: string) => Promise<Answer> {
  const asked = new Map<string, Promise<Answer>>()
  return (write, dir) => {
    const key = [dir, write.action, write.repo ?? '', write.remote ?? ''].join('\0')
    const known = asked.get(key) ?? covered($, write, dir)
    asked.set(key, known)
    return known
  }
}

/**
 * Each reason to refuse a write `command` makes, in order, stopping at the
 * first when `first`: an unread gh write in a covered checkout, or one
 * after a cd the covers script cannot enter while the session's checkout
 * is covered, then main's check of every write, then each gh write read in
 * a covered checkout against the repository it names. Main's check reads
 * an unentered directory as uncovered, as it always has (rule 1).
 */
async function reasons(ask: (write: Write, dir: string) => Promise<Answer>, command: string, first: boolean): Promise<string[]> {
  const found: string[] = []
  const strict = named(command)
  /** Where a strict write runs: 'covered' in a covered checkout, 'unconfirmed' when its directory cannot be entered and the session's checkout is covered, or null. */
  const place = async (write: Write, dir: string): Promise<'covered' | 'unconfirmed' | null> => {
    const here = await ask({ ...write, repo: undefined }, dir)
    if (here.entered) return here.to === null ? null : 'covered'
    return (await ask({ ...write, repo: undefined }, '')).to === null ? null : 'unconfirmed'
  }
  for (const write of strict) {
    // The session's own directory is always entered, so a write there that names its repository needs no question yet.
    if (write.dir === null || (write.repo !== undefined && write.dir === '')) continue
    const at = await place(write, write.dir)
    if (at === null || (at === 'covered' && write.repo !== undefined)) continue
    found.push(at === 'unconfirmed' ? unconfirmed(write) : required(write))
    if (first) return found
  }
  for (const write of writes(command) ?? []) {
    if (write.dir === null) continue
    const { to } = await ask(write, write.dir)
    if (to === null) continue
    found.push(refusal(write, to))
    if (first) return found
  }
  for (const write of strict) {
    if (write.dir === null || write.repo === undefined || (await place(write, write.dir)) !== 'covered') continue
    const { to } = await ask(write, write.dir)
    if (to === null) continue
    found.push(refusal(write, to))
    if (first) return found
  }
  return found
}

/** The reason to refuse `command`, or null to let it run. */
async function decide($: EngineInterface, command: string): Promise<string | null> {
  return (await reasons(asker($), command, true))[0] ?? null
}

/** The advice on each refused write a code span or fenced block of `prompt` makes, or null for none. Never throws. */
async function briefAdvice($: EngineInterface, prompt: string): Promise<string | null> {
  try {
    const ask = asker($)
    const found = await Promise.all(codeIn(prompt).map(code => reasons(ask, code, false)))
    const advice = [...new Set(found.flat().map(line => (line.startsWith('github::') ? line : `github::brief::covered: ${line}`)))]
    return advice.length === 0 ? null : advice.join('\n')
  } catch {
    return null
  }
}

export const register: Register = on => {
  on('tool.call', { tool: 'Bash' }, async ($, e, next) => {
    const reason = await decide($, e.command)
    return reason === null ? next(e) : { deny: reason }
  }).catch(($, e, next) => next(e))
  // The advice goes to the builder's prompt and the lead's result; briefAdvice never throws, so next runs once.
  on('tool.call', { tool: 'Agent' }, async ($, e, next) => {
    const advice = await briefAdvice($, e.prompt)
    if (advice === null) return next(e)
    const ran = await next({ ...e, prompt: `${e.prompt}\n\n${advice}` })
    return ran.deny !== undefined ? ran : { ...ran, context: [...(ran.context ?? []), advice] }
  })
}
