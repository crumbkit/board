// The waiting line a session's model reads beside a prompt, and when it is due.
// It is the sentence plans.waiting wrote, so the mod and `board call
// plans.waiting` say the same words. register.tsx reads the count and attaches
// the note.

/** What plans.waiting says when nothing waits. */
const NOTHING = 'No questions are waiting for you.'

/** What the conversation was told: the last line added, and whether the running turn was given one. */
export type Told = { line: string | null; inTurn: boolean }

export const untold = (): Told => ({ line: null, inTurn: false })

/** What the model reads: a label, then the line to repeat on a row of its own. */
export const note = (line: string) => `The Board waiting line is now:\n${line}`

/**
 * Whether `line` is due: it differs from the last one added and this turn was
 * given none. That nothing waits is news only to a conversation told otherwise.
 */
export const isNews = (line: string, told: Told) => !told.inTurn && line !== told.line && !(told.line === null && line === NOTHING)

/** The variables of the Claude Code process that say what started it. */
export type Started = { entrypoint: string | undefined; child: string | undefined; thread: string | undefined }

/**
 * Whether a session that draws no band is still one a person reads: a T3
 * thread. Claude Code sets CLAUDE_CODE_CHILD_SESSION for the commands a session
 * runs, so a `claude -p` started there is left out although it may inherit the
 * entrypoint. A thread that another agent delegated is left out too, because
 * that agent reads its replies and its brief may fix their last line.
 */
export const isReadUndrawn = ({ entrypoint, child, thread }: Started) =>
  entrypoint === 't3-code' && !child && !thread?.startsWith('thread:delegated-task:')
