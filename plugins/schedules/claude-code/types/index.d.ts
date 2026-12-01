/** A schedule's cadence, as `schedules/schedule/v1` holds it: a cron with its zone, an interval from a first slot, or one moment. */
export type Cadence = { cron?: string; tz?: string; every?: string; from?: string; at?: string }

/** What a schedule does at each slot, as `schedules/schedule/v1` holds it. */
export type Action =
  | { kind: 'prompt'; prompt: string }
  | { kind: 'task'; title: string; text?: string }
  | { kind: 'call'; call: string; input?: Record<string, unknown> }

/** How a Desktop scheduled task fires: a five-field cron in the machine's zone, or once at an ISO 8601 moment. */
export type Trigger = { cronExpression: string } | { fireAt: string }

/**
 * What the store keeps for one task the mod created: the name of the
 * schedule it mirrors, the run token written into its prompt, and the digest
 * of the prompt and trigger the mod last wrote. `hash` is missing between
 * storing a new token and confirming the create that uses it.
 */
export type Held = { schedule: string; token: string; hash?: string }

/**
 * The `$.store` value under `mirrored`: for each task id the mod created,
 * `board-<name>` or a fresh `board-<name>-<n>`, what it holds of that task.
 * A `board-` task not in this map, and whose prompt carries no run line of
 * the mod's, is never rewritten or deleted. It stays on this machine, shared
 * by every Desktop account.
 */
export type Mirrored = Record<string, Held>

/** The schedule a turn that a scheduled task started names, and when the turn started, in milliseconds; null when there is none. */
export type Noted = { schedule: string; started: number } | null

declare module 'claude-code' {
  interface PluginState {
    'board-schedules': {
      noted: Noted
    }
  }
}
