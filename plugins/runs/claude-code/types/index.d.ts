/** When each delegated unit that has not stopped yet started, in milliseconds, by `agent:<id>` or `task:<id>`. */
export type Started = Record<string, number>

/**
 * One delegated unit that stopped, as its file in the local log holds it: a
 * subagent that stopped or a task that was completed, the subagent type or
 * teammate, and when it started and finished, in ISO 8601 UTC. `started` and
 * `duration_s` are there only when the mod saw the unit start.
 */
export type Stop = {
  kind: 'subagent' | 'task'
  agent?: string
  started?: string
  finished: string
  duration_s?: number
}

declare module 'claude-code' {
  interface PluginState {
    'board-runs': {
      started: Started
      /** How many records the mod wrote this session. */
      written: number
    }
  }
}
