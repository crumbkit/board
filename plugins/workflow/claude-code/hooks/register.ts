import type { EngineInterface, Register } from 'claude-code'

import { SKILL, capped, parseAnswer } from './block'
import type { Answer } from './block'

// When a skill loads through the Skill tool, the mod runs `board --personal
// --json call workflow.for-skill --skill <name>` beside the load and adds
// the block it prints after the skill's text. The block names the skill
// and where its steps came from: the personal board's own copy at
// /flows/skills/<name>, or the default Board ships. A skill with no
// workflow gets nothing. When the plugin is not enabled, no personal board
// is configured, or the call fails or takes over 2 seconds, the mod logs
// one debug line and the skill loads unchanged.

// Board lives in ~/.local/bin, which a session's PATH may lack. Each value
// reaches board as its own argument through "$@". The call reads stdin
// only with --stdin, and /dev/null keeps it from waiting.
const RUN = 'PATH="$HOME/.local/bin:/opt/homebrew/bin:/usr/local/bin:$PATH" exec board "$@" < /dev/null'
// A slow board holds the skill's result no longer than this.
export const TIMEOUT_MS = 2000

/** One run of the call for `skill`. Never throws. */
async function lookUp($: EngineInterface, skill: string): Promise<Answer> {
  try {
    const argv = ['/bin/sh', '-c', RUN, 'board', '--personal', '--json', 'call', 'workflow.for-skill', '--skill', skill]
    const ran = await $.process.run(argv, { timeoutMs: TIMEOUT_MS })
    return parseAnswer(ran.exitCode, ran.stdout, ran.stderr)
  } catch (error) {
    return { kind: 'failed', why: `board did not answer within ${TIMEOUT_MS / 1000} s: ${String(error)}` }
  }
}

// lookUp never throws, so next runs once. The skill loads with the input it
// was given, and the block goes only into its result.
export const register: Register = on => {
  on('tool.call', { tool: 'Skill' }, async ($, e, next) => {
    if (!SKILL.test(e.skill)) return next(e)
    const [answer, ran] = await Promise.all([lookUp($, e.skill), next(e)])
    if (ran.deny !== undefined || ran.isError === true) return ran
    if (answer.kind === 'failed') {
      $.ui.log(`board: no workflow for the ${e.skill} skill: ${answer.why}`, { to: 'debug' })
      return ran
    }
    if (answer.kind === 'none') return ran
    return { ...ran, context: [...(ran.context ?? []), capped(e.skill, answer.text)] }
  })
}
