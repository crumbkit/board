/** A rule's kind: a standing rule, an obligation owed, or a measured budget. */
export type Kind = 'standing' | 'obligation' | 'budget'

/** A rule that `rules.check` or `rules.for-path` named, with what it asks. */
export type Rule = {
  kind: Kind
  rule: string
  requirement: string
  /** For a measured rule, its usage, such as `412 of 1000 words` or `remaining 0 in /suites/s/runs/1, 20 h old`. */
  usage?: string
  /** True for a rule with no checker, which only a reader judges. */
  described?: boolean
  /** For an obligation, how to close it, as the rules plugin gives it. */
  close?: string
  /** The path patterns the rule names, when rules.check gives them; the session-start block prints them. */
  paths?: string[]
  /** True when every path the rule covers lies in the board's own record folders, so the block gives its requirement in full. */
  records?: boolean
}

/** Something `rules.check` says of a rule without failing it, such as `board::ref::unreadable`. */
export type Warning = { code: string; detail: string }

/**
 * What `board call rules.check` answered for the repository a session starts
 * in. A read answer with `at` is one the mod remembered from an earlier
 * check, at that time in milliseconds; `pending` is a first check still
 * running.
 */
export type Checked =
  | { kind: 'read'; root: string; rules: Rule[]; warnings?: Warning[]; at?: number; stale?: { code: string; message: string } }
  | { kind: 'failed'; root: string; code: string; message: string }
  | { kind: 'pending'; root: string }

/**
 * A read-only badge of the session's state, such as `Board personal`, or a
 * red badge that says what is wrong with the badges file.
 */
export type StateBadge = { label: string; value: string; problem: null } | { problem: string }

/** A step `board upgrade check` says the session may take, and why. */
export type Step = { command: string; why: string }

/** A note `board upgrade check` listed: its path, blob, date and text. */
export type Note = { path: string; blob: string; date: string; text: string }

/**
 * What the mod read from `board upgrade check`: its steps, its notices for
 * the person, which name no command, and its notes, whether
 * Board is a source build, the machine's label and state, or why it read nothing.
 */
export type Upgrade =
  | { kind: 'read'; steps: Step[]; notices: string[]; notes: Note[]; source: boolean; machine: string | null; state: string }
  | { kind: 'failed'; code: string; message: string }

/** What `board upgrade apply` did when the session-start hook ran it, or why it failed. */
export type Applied =
  | { kind: 'applied'; raised: string | null; enabled: string[]; migrated: string[]; refused: string[]; note: string | null; waiting: string[] }
  | { kind: 'failed'; code: string; message: string }

declare module 'claude-code' {
  interface PluginState {
    'board-rules': {
      /** The rules on the session's repository; null when no board holds it. */
      checked: Checked | null
      /** The rules whose requirement each conversation was given, keyed by agent id, '' for the main one. */
      told: Record<string, string[]>
      /** The state badges read at session start. */
      state: StateBadge[]
      /** Whether the main conversation's first message has carried the block. */
      sent: boolean
      /** What `board upgrade check` answered at session start; null until it answers. */
      upgrade: Upgrade | null
      /** The notes the upgrade block shows, which this machine had not shown before. */
      upgradeNotes: Note[]
      /** What `board upgrade apply` did when the hook ran it; null when it did not run. */
      upgradeApplied: Applied | null
    }
  }
}
