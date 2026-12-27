import type { EngineInterface } from 'claude-code'

// The account's seven-day usage, as `claude /usage` reports it, and the Claude account it belongs to, as
// `claude auth status --json` names it. The mod never opens the credentials file or the Keychain.

/** The three fields of `claude auth status --json` the mod keeps. `orgId` only tells two readings apart and is never written. */
export type AuthStatus = { email: string; orgId?: string; planTier?: string }
export type Check = { kind: 'known'; percent: number } | { kind: 'unknown'; reason: string }

// `claude /usage` runs with no settings, so no hook or plugin starts in it, and keeps no session on disk.
const USAGE_ARGS = ['-p', '/usage', '--setting-sources', '', '--no-session-persistence'] as const
// `claude /usage` took about 18 seconds on the owner's machine; `claude auth status` about 0.1 seconds.
const USAGE_TIMEOUT_MS = 90_000
const AUTH_TIMEOUT_MS = 10_000

/** The account's seven-day usage in percent, from the all-models week line `claude /usage` prints, or undefined when it prints none. */
export function accountWeek(stdout: string): number | undefined {
  const line = /^Current week \(all models\): (\d+(?:\.\d+)?)% used/m.exec(stdout)
  return line === null ? undefined : Number(line[1])
}

/** The email, organisation id and plan tier of a signed-in `claude auth status --json`, and no other field, or undefined when it names no email. */
export function authStatus(stdout: string): AuthStatus | undefined {
  let parsed: unknown
  try {
    parsed = JSON.parse(stdout)
  } catch {
    return undefined
  }
  if (typeof parsed !== 'object' || parsed === null) return undefined
  const { loggedIn, email, orgId, planTier } = parsed as Record<string, unknown>
  if (loggedIn !== true || typeof email !== 'string' || email === '') return undefined
  return { email, ...(typeof orgId === 'string' ? { orgId } : {}), ...(typeof planTier === 'string' ? { planTier } : {}) }
}

/** How a figure names its account: `owner@example.com (max_20x)`, or a phrase when the account could not be read. */
export const label = (account: AuthStatus | undefined) =>
  account === undefined ? 'an account the mod could not name' : `${account.email}${account.planTier === undefined ? '' : ` (${account.planTier})`}`

/** Whether two readings name the same account: the same email, and the same organisation when both name one. */
export const same = (a: AuthStatus, b: AuthStatus) => a.email === b.email && (a.orgId === undefined || b.orgId === undefined || a.orgId === b.orgId)

/**
 * Runs `claude` with `args`, or says why it could not start. A host such as T3 Code may start Claude Code with a PATH
 * that lacks `claude`, so when the bare name cannot start it runs `$HOME/.local/bin/claude`, where Claude Code's
 * installer puts it.
 */
async function claude($: EngineInterface, args: readonly string[], timeoutMs: number) {
  const home = await $.env.get('HOME')
  const executables = home === undefined ? ['claude'] : ['claude', `${home}/.local/bin/claude`]
  let failure = ''
  for (const executable of executables) {
    try {
      return { run: await $.process.run([executable, ...args], { timeoutMs }) }
    } catch (error) {
      failure = String(error)
    }
  }
  return { failure }
}

/** The account `claude auth status --json` names, or undefined when it fails or names none. */
export async function account($: EngineInterface): Promise<AuthStatus | undefined> {
  const { run } = await claude($, ['auth', 'status', '--json'], AUTH_TIMEOUT_MS)
  return run === undefined || run.exitCode !== 0 ? undefined : authStatus(run.stdout)
}

/** The account's seven-day usage as `claude /usage` reports it, or unknown with the reason. */
export async function accountUsage($: EngineInterface): Promise<Check> {
  const { run, failure } = await claude($, USAGE_ARGS, USAGE_TIMEOUT_MS)
  if (run === undefined) return { kind: 'unknown', reason: `\`claude /usage\` could not run: ${failure}` }
  if (run.exitCode !== 0) return { kind: 'unknown', reason: `\`claude /usage\` exited with code ${run.exitCode}` }
  const percent = accountWeek(run.stdout)
  return percent === undefined ? { kind: 'unknown', reason: '`claude /usage` printed no all-models week' } : { kind: 'known', percent }
}
