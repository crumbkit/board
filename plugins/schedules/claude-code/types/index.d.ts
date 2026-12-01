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
 * The `$.store` value under `mirrored`: for each `board-<name>` task id, the
 * digest of the prompt and trigger the mod last wrote to it. It stays on this
 * machine.
 */
export type Mirrored = Record<string, string>

/** The schedule a turn that a scheduled task started names, and when the turn started, in milliseconds; null when there is none. */
export type Noted = { schedule: string; started: number } | null

declare module 'claude-code' {
  interface PluginState {
    'board-schedules': {
      noted: Noted
    }
  }
}
