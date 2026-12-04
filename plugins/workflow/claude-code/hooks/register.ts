import type { EngineInterface, Register } from 'claude-code'

import { SKILL, capped, parseAnswer } from './block'
import type { Answer } from './block'

// When a skill loads through the Skill tool, the mod runs `board --personal
// --json call workflow.for-skill --skill <name>` beside the load and adds
// the block it prints after the skill's text. The block names the skill
// and where its steps came from: the personal board's own copy at
// /flows/skills/<name>, or the default Board ships. A skill with no
// workflow gets nothing. When the plugin is not enabled, no personal board
// is configured, or the call fails, the mod logs one debug line and the
// skill loads unchanged. A call that takes over 1.5 seconds, or over the 2
// second limit, shows a line naming the next step, so a board that grows
// slow is seen before skills lose their workflow.

// Board lives in ~/.local/bin, which a session's PATH may lack. Each value
// reaches board as its own argument through "$@". The call reads stdin
// only with --stdin, and /dev/null keeps it from waiting.
const RUN = 'PATH="$HOME/.local/bin:/opt/homebrew/bin:/usr/local/bin:$PATH" exec board "$@" < /dev/null'
// A slow board holds the skill's result no longer than this.
export const TIMEOUT_MS = 2000
// A call slower than this shows a line before the limit is reached.
export const SLOW_MS = 1500
// What the person does about a slow call, as plugins/workflow/README.md in
// crumbkit/board spells it out. The line names both steps, because the mod
// is installed from the marketplace and the README is not at hand.
const NEXT =
  'run `board timing check` and follow its report; if only this call is slow, raise TIMEOUT_MS and SLOW_MS in ' +
  'plugins/workflow/claude-code/hooks/register.ts in crumbkit/board and reinstall the mod'

/** One run of the call for `skill`. Never throws. */
async function lookUp($: EngineInterface, skill: string): Promise<Answer> {
  try {
    const argv = ['/bin/sh', '-c', RUN, 'board', '--personal', '--json', 'call', 'workflow.for-skill', '--skill', skill]
    const ran = await $.process.run(argv, { timeoutMs: TIMEOUT_MS })
    return parseAnswer(ran.exitCode, ran.stdout, ran.stderr)
  } catch (error) {
    return { kind: 'failed', why: `board did not answer within ${TIMEOUT_MS / 1000} s, so ${NEXT}: ${String(error)}`, late: true }
  }
}

/** lookUp for `skill` and the milliseconds it took since `started`. Never throws. */
async function timed($: EngineInterface, skill: string, started: number): Promise<[Answer, number]> {
  const answer = await lookUp($, skill)
  return [answer, (await $.clock.now()) - started]
}

// lookUp never throws, so next runs once. The skill loads with the input it
// was given, and the block goes only into its result.
export const register: Register = on => {
  on('tool.call', { tool: 'Skill' }, async ($, e, next) => {
    if (!SKILL.test(e.skill)) return next(e)
    const started = await $.clock.now()
    const [[answer, took], ran] = await Promise.all([timed($, e.skill, started), next(e)])
    if (ran.deny !== undefined || ran.isError === true) return ran
    if (answer.kind === 'failed') {
      const line = `board: no workflow for the ${e.skill} skill: ${answer.why}`
      if (answer.late === true) $.ui.log(line)
      else $.ui.log(line, { to: 'debug' })
      return ran
    }
    if (took > SLOW_MS) {
      $.ui.log(
        `board: workflow.for-skill took ${(took / 1000).toFixed(1)} s for the ${e.skill} skill; ` +
          `past ${TIMEOUT_MS / 1000} s the skill loads without its workflow. ` +
          `Run \`board workflow for-skill --skill ${e.skill}\` to time it, then ${NEXT}.`,
      )
    }
    if (answer.kind === 'none') return ran
    return { ...ran, context: [...(ran.context ?? []), capped(e.skill, answer.text)] }
  })
}
