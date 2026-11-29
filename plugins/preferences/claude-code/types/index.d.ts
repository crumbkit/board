/**
 * What the session start read of the owner's preferences: the block Board
 * gave, a failure with Board's code, or none when no board holds the
 * session's directory and no personal board is named.
 */
export type Loaded =
  | { kind: 'read'; board: string; text: string }
  | { kind: 'failed'; code: string; message: string }
  | { kind: 'none' }

declare module 'claude-code' {
  interface PluginState {
    'board-preferences': {
      /** What the session start read; null before it ran. */
      loaded: Loaded | null
    }
  }
}
