/**
 * What the session start read of the owner's preferences: the block Board
 * gave, a failure with Board's code, or none when no board holds the
 * session's directory and no personal board is named.
 */
export type Loaded =
  /** `name` is the board's name as the block shows it and `board` its id; each is null when load gave none. */
  | { kind: 'read'; name: string | null; board: string | null; text: string }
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
