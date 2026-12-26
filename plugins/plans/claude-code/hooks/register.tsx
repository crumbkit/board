import { atom, read, update } from 'claude-code'
import type { EngineInterface, PluginOptions, Register, RenderElement } from 'claude-code'

import type { Open, Question, Unread, Waiting } from '../types'
import { SLOT, drawsInto, joinBand, keepOneBand } from './band'
import { isNews, isReadUndrawn, note, untold } from './line'
import type { Told } from './line'
import { begin, countCallsForList, end, isDue, REFRESH_MS, schedule, tickIsDue } from './refresh'
import type { Counted, Schedule } from './refresh'
import { unseen, whenChanged } from './stamp'
import type { Seen } from './stamp'
import { answerText, blocking, countBadge, failure, label, parseAnswered, parseOpen, parseRows, parseWaiting, plain, refused, report, REPORT_LIMIT, REPORT_SQL, WRITTEN_BY } from './plans'

// The mod reads the owner's open questions from Board, draws their count in
// the band above the prompt and lists them in a pane, where the owner answers
// one with a press or in words. /yesterday shows the morning report in a
// second pane. An answer goes through `board call plans.answer`; it is the
// owner's own press, so nothing gates it. The sentence that says what waits
// goes to the model beside a prompt when it changes, so no session polls for it.

const open = atom({ plugin: 'board-plans', key: 'open' } as const, null as Open | null)
const morning = atom({ plugin: 'board-plans', key: 'report' } as const, null as string | null)
const waiting = atom({ plugin: 'board-plans', key: 'waiting' } as const, null as Waiting | null)

// Why the last read of each count failed, so a failure shows in the band.
const failed = atom({ plugin: 'board-plans', key: 'failed' } as const, { open: null, waiting: null } as Unread)

const QUESTIONS = 'questions'
// Board lives in ~/.local/bin, which a session's PATH may lack.
const RUN = 'PATH="$HOME/.local/bin:/opt/homebrew/bin:/usr/local/bin:$PATH" exec board "$@"'
// A slow or hung board holds a refresh or an answer no longer than this.
const TIMEOUT_MS = 5000
// The read before a prompt holds the prompt no longer than this; most take half a second.
const PROMPT_MS = 2000
// plans.answer may take board's lock twice, to refresh the plugin's schemas and
// to write the answer, and each take may wait up to 5 seconds.
const ANSWER_MS = 15_000
// The pane lists this many questions; the band counts them all.
const LISTED = 100
type Ran = { exitCode: number; stdout: string; stderr: string }

/** The configured board's directory; empty for the personal board. */
const configured = (options: PluginOptions) => String(options.board ?? '')

/** Runs `board` with `args` in the configured board, the personal board when none is set. */
function board($: EngineInterface, options: PluginOptions, args: string[], timeoutMs = TIMEOUT_MS): Promise<Ran> {
  const dir = configured(options)
  const where = dir === '' ? ['--personal'] : ['-C', dir]
  return $.process.run(['/bin/sh', '-c', RUN, 'board', ...where, '--json', ...args], { timeoutMs })
}

/**
 * Reads what waits on the owner. Until the plans plugin has `waiting`, it
 * says so once and is not asked again while the module is loaded.
 */
async function refreshWaiting($: EngineInterface, options: PluginOptions, local: { absent: boolean }, timeoutMs = TIMEOUT_MS): Promise<Counted> {
  if (local.absent) return { kind: 'absent' }
  try {
    const ran = await board($, options, ['call', 'plans.waiting'], timeoutMs)
    const read = parseWaiting(ran.exitCode, ran.stdout, ran.stderr)
    if (read.kind === 'absent') local.absent = true
    if (read.kind === 'failed') $.ui.log(`board: plans.waiting failed: ${read.why}`, { to: 'debug' })
    if (read.kind === 'read') await update($, waiting, () => read.waiting)
    await update($, failed, last => ({ ...last, waiting: read.kind === 'failed' ? read.why : null }))
    return read.kind === 'read' ? { kind: 'read', total: read.waiting.total } : { kind: read.kind }
  } catch (error) {
    $.ui.log(`board: plans.waiting did not run: ${String(error)}`, { to: 'debug' })
    await update($, failed, last => ({ ...last, waiting: `plans.waiting did not run: ${String(error)}` }))
    return { kind: 'failed' }
  }
}

/** Reads the open questions again, and says whether the read worked. A failure is logged, kept for the band and keeps the last count read. */
async function refreshOpen($: EngineInterface, options: PluginOptions): Promise<boolean> {
  let found: Open | null = null
  let why: string | null = null
  try {
    const ran = await board($, options, ['call', 'plans.open', '--limit', String(LISTED)])
    found = ran.exitCode === 0 ? parseOpen(ran.stdout) : null
    if (found === null) why = failure(ran.exitCode, ran.stdout, ran.stderr)
  } catch (error) {
    why = `plans.open did not run: ${String(error)}`
  }
  if (why !== null) $.ui.log(`board: plans.open failed: ${why}`, { to: 'debug' })
  if (found !== null) await update($, open, () => found)
  await update($, failed, last => ({ ...last, open: why }))
  return found !== null
}

/** What the mod keeps between reads: whether plans.waiting is absent, its schedule, and the board's stamp the last read that worked saw. */
type Local = { absent: boolean; schedule: Schedule; seen: Seen }

/** Runs `work`, logs what it throws, so a read launched without a wait rejects nothing, and runs `done` however it ends. */
async function guarded($: EngineInterface, what: string, work: () => Promise<void>, done: () => void) {
  try {
    await work()
  } catch (error) {
    $.ui.log(`board: ${what} did not run: ${String(error)}`, { to: 'debug' })
  } finally {
    done()
  }
}

const totalOf = (counted: Counted) => (counted.kind === 'read' ? counted.total : null)

/** Reads the open questions, whose read the schedule marks begun, marks it ended beside the count `total`, and says whether it worked. */
async function list($: EngineInterface, options: PluginOptions, s: Schedule, total: number | null): Promise<boolean> {
  let worked = false
  await guarded($, 'plans.open', async () => {
    worked = await refreshOpen($, options)
  }, () => end(s, 'list', { worked, total }))
  return worked
}

/**
 * Reads the open questions and what waits on the owner, side by side, as a
 * session starts and after an answer. It reads whatever the board's stamp
 * says, and records the stamp when both reads work, so the next minute's
 * tick on an unchanged board runs no `board`.
 */
async function refreshBoth($: EngineInterface, options: PluginOptions, local: Local) {
  const s = local.schedule
  const now = await $.clock.now()
  begin(s, 'count', now)
  begin(s, 'list', now)
  let worked = false
  let counted: Counted = { kind: 'failed' }
  await guarded($, 'a refresh', async () => {
    // `always` makes whenChanged read whatever the stamp says; it is called only to record the stamp.
    await whenChanged($, configured(options), local.seen, async () => {
      ;[worked, counted] = await Promise.all([refreshOpen($, options), refreshWaiting($, options, local)])
      return worked && counted.kind !== 'failed'
    }, true)
  }, () => {
    end(s, 'count')
    end(s, 'list', { worked, total: totalOf(counted) })
  })
}

/**
 * Reads what waits on the owner, whose read the schedule marks begun, and the
 * open questions only when the count calls for them. It runs no `board` when
 * the board's stamp is the one the last read that worked saw; the schedule
 * still counts the minute as read, so the next check is a minute away.
 */
async function refreshCount($: EngineInterface, options: PluginOptions, local: Local) {
  const s = local.schedule
  await guarded($, 'plans.waiting', async () => {
    await whenChanged($, configured(options), local.seen, async () => {
      const counted = await refreshWaiting($, options, local)
      const now = await $.clock.now()
      if (!countCallsForList(s, counted, now)) return counted.kind !== 'failed'
      begin(s, 'list', now)
      return (await list($, options, s, totalOf(counted))) && counted.kind !== 'failed'
    })
  }, () => end(s, 'count'))
}

/**
 * Reads what waits on the owner before a prompt enters a session that draws
 * no band, when the last read is a minute old. It reads no open list, which
 * only the band and the pane show.
 */
async function refreshForPrompt($: EngineInterface, options: PluginOptions, local: Local) {
  const s = local.schedule
  const now = await $.clock.now()
  if (!isDue(s.count, now)) return
  begin(s, 'count', now)
  await guarded($, 'plans.waiting', async () => {
    await whenChanged($, configured(options), local.seen, async () => (await refreshWaiting($, options, local, PROMPT_MS)).kind !== 'failed')
  }, () => end(s, 'count'))
}

/** What started this session, as its process's variables say. */
const startedBy = async ($: EngineInterface) => ({
  entrypoint: await $.env.get('CLAUDE_CODE_ENTRYPOINT'),
  child: await $.env.get('CLAUDE_CODE_CHILD_SESSION'),
  thread: await $.env.get('T3CODE_THREAD_ID'),
})

/**
 * Records the owner's answer through `plans.answer`, which refuses a question
 * that is no longer open or already has an answer at any id. Then it tries to
 * send the answer to the session that asked and to each session that asked the
 * same question.
 * A question a person asked without a session is sent only to those other
 * sessions, and the toast names them.
 *
 * Only Board's own failure report says nothing was written; a run that timed
 * out or was killed may have recorded the answer, so nothing is sent then.
 *
 * Once the answer is recorded, the send is best effort. It
 * names each asking session's `local_` id as a string, the SendMessage tool's
 * spelling of a recipient, because `{ sessionId }` refuses a `local_` id.
 */
async function answer($: EngineInterface, options: PluginOptions, local: Local, q: Question, choice: string | undefined, words: string) {
  try {
    // The desktop app names this session's `local_` id, the form questions use.
    const host = await $.env.get('CLAUDE_CODE_HOST_SESSION_ID')
    // Each input is a flag; the `=` form keeps words that start with `-` as the value.
    const args = ['call', 'plans.answer', `--path=${q.path}`, `--option=${choice ?? 'none'}`, `--words=${words}`, `--given_as=${choice === undefined ? 'words' : 'option'}`]
    if (host?.startsWith('local_')) args.push(`--session=${host}`)
    args.push(`--written_by=${WRITTEN_BY}`)
    const ran = await board($, options, args, ANSWER_MS).catch(() => null)
    if (ran?.exitCode !== 0) {
      const why = ran === null ? null : refused(ran.stdout)
      return $.ui.toast(
        why === null
          ? 'The answer may have been recorded, because board did not finish. The question stays in the list until plans.open stops listing it.'
          : `No answer was recorded: ${why}`,
      )
    }
    await update($, open, found => found && { questions: found.questions.filter(o => o.path !== q.path), total: found.total - 1 })
    const text = answerText(q.path, parseAnswered(ran.stdout).answer, choice, words)
    const send = async (to: string) => {
      try {
        return (await $.session.send({ to, text })).isDelivered
      } catch {
        // A send that rejects is a send refused; the answer is in Board all the same.
        return false
      }
    }
    // A board from before plans.ask merged questions lists no `also_asked`.
    const others = (q.also_asked ?? []).filter(to => to !== q.session)
    // A person who asked without a Claude Code session has no session to send to.
    const asker = q.session === undefined ? Promise.resolve(null) : send(q.session)
    const [sent] = await Promise.all([asker, ...others.map(send)])
    $.ui.toast(
      sent === null
        ? `Answered and recorded in Board; ${q.person ?? 'the asker'} asked without a Claude Code session, so ${others.length === 0 ? 'nothing was sent' : `it was sent to ${listed(others)}, which asked the same`}.`
        : sent
          ? `Answered, and sent to ${q.session}`
          : `Answered and recorded in Board. The message to ${q.session} was not delivered`,
    )
    // The answer changes what waits, so the count and the list are read again.
    await refreshBoth($, options, local)
  } catch (error) {
    $.ui.toast(`No answer was recorded: ${String(error)}`)
  }
}

/** `items` joined as a sentence names them, such as `a, b and c`. */
const listed = (items: string[]) => (items.length < 2 ? items.join('') : `${items.slice(0, -1).join(', ')} and ${items[items.length - 1]}`)

const age = (asked: string, now: number) => {
  const hours = Math.floor((now - Date.parse(asked)) / 3_600_000)
  return hours < 1 ? 'new' : hours < 48 ? `${hours}h` : `${Math.floor(hours / 24)}d`
}

export const register: Register = (on, options) => {
  const local: Local = { absent: false, schedule: schedule(), seen: unseen() }

  // The minute's refresh starts with the first band drawn, which a `-p` run
  // never draws. Desktop sessions report `isInteractive: false`, so that flag
  // cannot gate it.
  let polling = false
  let told: Told = untold()

  on('session.start', async ($, e, next) => {
    const started = await next(e)
    await $.command.register({ name: 'yesterday', description: "Show the morning report of yesterday's Board records, from 07:00" })
    await refreshBoth($, options, local)
    return started
  })

  // The model reads the waiting line beside the first prompt after it changed.
  on('prompt.submit', async ($, e, next) => {
    if (!polling) {
      if (!isReadUndrawn(await startedBy($))) return next(e)
      await refreshForPrompt($, options, local)
    }
    const line = (await read($, waiting))?.line
    if (line === undefined || (await read($, failed)).waiting !== null || !isNews(line, told)) return next(e)
    // Marked before the prompt enters, so a second prompt in the same turn adds no line.
    const before = told
    const now = (told = { line, inTurn: true })
    const entered = await next({ ...e, context: [...(e.context ?? []), note(line)] })
    if (entered.drop !== undefined && told === now) told = before
    return entered
  })

  on('turn.complete', async (_, e, next) => {
    if (e.agentId === undefined) told = { ...told, inTurn: false }
    return next(e)
  })

  // After a compaction or a /clear the line may have left the context, so it is due again.
  on('session.compact', async (_, e, next) => {
    const compacted = await next(e)
    if (e.agentId === undefined && compacted.skip === undefined) told = untold()
    return compacted
  })
  on('session.end', async (_, e, next) => {
    told = untold()
    return next(e)
  })

  // The host asks each plugin for its own row; this mod draws into every Board mod's.
  keepOneBand(on)
  on('ui.render', { component: 'AbovePrompt', plugin: '*' }, async ($, e, next) => {
    const below = await next(e)
    if (!polling) {
      polling = true
      // A tick reads only when the band was drawn since the last read, so a session nobody draws runs no board.
      $.clock.every(REFRESH_MS, async () => {
        const now = await $.clock.now()
        if (!tickIsDue(local.schedule, now)) return
        begin(local.schedule, 'count', now)
        await refreshCount($, options, local)
      })
    }
    // Drawing may not write state, so a read the draw starts runs once the draw is done. It is
    // marked begun now, because the host may draw again first; a callback that never runs leaves
    // a read that counts as lost after LOST_MS, so it cannot stop later reads.
    const now = await $.clock.now()
    local.schedule.drawn = true
    if (isDue(local.schedule.count, now)) {
      begin(local.schedule, 'count', now)
      $.clock.after(0, () => void refreshCount($, options, local))
    }
    if (e.props.hasSurvey || !drawsInto(e.plugin)) return below
    // plans.waiting counts the open questions; when it has not answered, the button counts plans.open's.
    const badge = countBadge(await read($, waiting), await read($, open), await read($, failed))
    const { Box, Button, Text } = $.ui.resolve(e)
    const parts: RenderElement[] = []
    if (badge !== null) {
      parts.push(
        (
          <Box key={SLOT.waiting}>
            <Button key="waiting" label={badge.label} onPress={() => void $.ui.open({ id: QUESTIONS, title: 'Open questions' })}>
              <Text color={badge.problem ? 'red' : 'warning'}>{badge.label}</Text>
            </Button>
          </Box>
        ) as RenderElement,
      )
    }
    return joinBand(below, parts)
  })

  on('ui.render', { component: 'Pane', requestId: QUESTIONS }, async ($, e) => {
    // The pane's read stands beside the count last read, so an unchanged count does not read the list again.
    const shown = (await read($, waiting))?.total ?? null
    const drawn = await $.clock.now()
    if (isDue(local.schedule.list, drawn)) {
      begin(local.schedule, 'list', drawn)
      $.clock.after(0, () => void list($, options, local.schedule, shown))
    }
    const found = await read($, open)
    const unread = (await read($, failed)).open
    const now = await $.clock.now()
    const ui = $.ui.resolve(e)
    const { Box, Button, Text } = ui
    // Mobile draws no Input, so a question there is answered by its options alone.
    const Input = 'Input' in ui ? ui.Input : undefined
    const problem =
      unread === null ? null : (
        <Text color="red">{plain(`The open questions could not be read: ${unread}.${found === null ? '' : ' This list is from the last read that worked.'}`)}</Text>
      )
    if (found === null || found.questions.length === 0)
      return (
        <Box flexDirection="column">
          {problem ?? <Text dimColor>No open questions.</Text>}
        </Box>
      )
    const more = found.total - found.questions.length
    return (
      <Box flexDirection="column">
        {problem}
        {found.questions.map(q => (
          <Box key={q.path} flexDirection="column" marginBottom={1}>
            <Text dimColor>
              {label(q)} · {age(q.asked, now)}
              {blocking(q)}
            </Text>
            <Text>{q.question}</Text>
            <Box flexWrap="wrap">
              {q.options.map(o => (
                <Button
                  key={`${q.path}#${o.id}`}
                  label={`${o.id}: ${o.text}`}
                  variant={o.id === q.recommendation ? 'primary' : undefined}
                  onPress={() => answer($, options, local, q, o.id, o.text)}
                />
              ))}
            </Box>
            {Input === undefined ? null : (
              <Input key={`${q.path}#words`} placeholder="Answer in your own words" submitLabel="answer" onSubmit={words => {
                if (words.trim() !== '') void answer($, options, local, q, undefined, words)
              }} />
            )}
          </Box>
        ))}
        {more > 0 ? <Text dimColor>{more} more are open; `board call plans.open` lists them.</Text> : null}
      </Box>
    )
  })

  // The report is a plain list of record fields, drawn as Markdown. Once
  // board-ui lands (#301), this pane moves to its view and binding
  // records, and a short narrative per project from `$.model.complete` with a
  // Haiku-class model may lead it.
  on('command.run', { command: 'yesterday' }, async $ => {
    const ran = await board($, options, ['query', REPORT_SQL, '--limit', String(REPORT_LIMIT)])
    const found = ran.exitCode === 0 ? parseRows(ran.stdout) : null
    if (found === null) return { text: `board: the morning report could not be read: ${failure(ran.exitCode, ran.stdout, ran.stderr)}` }
    const built = report(found.rows, found.truncated)
    await update($, morning, () => built.markdown)
    await $.ui.open({ id: 'yesterday', title: 'Yesterday' })
    return { text: built.line }
  }).catch((_$, _e) => ({ text: 'board: the morning report did not run; `claude --debug` logs why' }))

  on('ui.render', { component: 'Pane', requestId: 'yesterday' }, async ($, e) => {
    const { Markdown, Text } = $.ui.resolve(e)
    const markdown = await read($, morning)
    return markdown === null ? <Text dimColor>Run /yesterday.</Text> : <Markdown text={markdown} />
  })
}
