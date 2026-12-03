import { atom, read, update } from 'claude-code'
import type { EngineInterface, Register, RenderElement } from 'claude-code'

import type { Applied, Checked, Note, Rule, StateBadge, Upgrade } from '../types'
import type { Configured, Remembered } from './rules'
import { SLOT, drawsInto, joinBand, keepOneBand } from './band'
import { toldInFull } from './lines'
import { UPGRADE_BLOCK, parseApplied, parseUpgrade, shouldApply, unshown, upgradeBlock } from './upgrade'
import {
  BLOCK,
  REMEMBERED,
  REMINDER_NOTE,
  badgeValue,
  boardName,
  checkedAt,
  contextText,
  freshText,
  recalled,
  remembering,
  rulesBadge,
  sameRules,
  paneTitle,
  parseCheck,
  badgesProblem,
  parseBadges,
  parsePersonal,
  parseForPath,
  reminder,
  sections,
  staleText,
  speedLine,
  stateBadges,
} from './rules'

// The mod reads the rules plugin and `board upgrade check`. It writes the
// board through `board upgrade apply`, which the session-start hook runs when
// check names it on a release build, and through the speed check's run
// record, which `board timing check --record` writes on its own after the
// hook returns. Outside the board it
// keeps the blobs of the notes it has shown in
// `$XDG_STATE_HOME/board/notes-shown.json`, so each machine shows a note once. It keeps each root's last good check in its own
// `$.store`, so a later session starts with those rules at once while a
// fresh check runs. It shares nothing with other mods but the band, which
// each mod draws a part of: the session's state badges and the Rules button.

const checked = atom({ plugin: 'board-rules', key: 'checked' } as const, null as Checked | null)
const told = atom({ plugin: 'board-rules', key: 'told' } as const, {} as Record<string, string[]>)
const state = atom({ plugin: 'board-rules', key: 'state' } as const, [] as StateBadge[])
const sent = atom({ plugin: 'board-rules', key: 'sent' } as const, false as boolean)
const upgrade = atom({ plugin: 'board-rules', key: 'upgrade' } as const, null as Upgrade | null)
const upgradeNotes = atom({ plugin: 'board-rules', key: 'upgradeNotes' } as const, [] as Note[])
const upgradeApplied = atom({ plugin: 'board-rules', key: 'upgradeApplied' } as const, null as Applied | null)

const PATH = '"$HOME/.local/bin:/opt/homebrew/bin:/usr/local/bin:$PATH"'
const CHECK = `PATH=${PATH} exec board --json call rules.check --path .`
const FOR_PATH = `PATH=${PATH} exec board --json call rules.for-path --path "$1"`
const UPGRADE = `PATH=${PATH} exec board --json upgrade check < /dev/null`
const APPLY = `PATH=${PATH} exec board --json upgrade apply < /dev/null`
// The board that holds the directory names its repository in the listing's summary.
const WHERE = `PATH=${PATH} exec board --json ls / --limit 1 < /dev/null`
// A configured badge's command runs with the PATH the board calls use, each
// value of its argv its own argument through "$@".
const BADGE = `PATH=${PATH} exec "$@" < /dev/null`
const PANE = 'board-rules'

// A slow or hung board holds an edit no longer than this, and a session start
// with nothing remembered waits this long for the first check.
const TIMEOUT_MS = 5000
// The session-start check runs on past the start, and is stopped after this.
const CHECK_MS = 120_000
// The hook runs apply only when at least this long is left of CHECK_MS.
const APPLY_LEAST_MS = 10_000
// A configured badge's command gets this long, once, as the session starts.
const BADGE_MS = 2000

/** The repository the session starts in, or the directory itself outside one. */
async function repositoryRoot($: EngineInterface, cwd: string): Promise<string> {
  try {
    const ran = await $.process.run(['git', 'rev-parse', '--show-toplevel'], { cwd })
    return ran.exitCode === 0 && ran.stdout.trim() !== '' ? ran.stdout.trim() : cwd
  } catch {
    return cwd
  }
}

/** Board's configuration directory: `$XDG_CONFIG_HOME/board`, or `~/.config/board`. */
async function configDir($: EngineInterface) {
  const xdg = await $.env.get('XDG_CONFIG_HOME')
  return `${xdg !== undefined && xdg !== '' ? xdg : `${(await $.env.get('HOME')) ?? ''}/.config`}/board`
}

/** The personal board's directory, from the known boards file; null when it names none. */
async function personalBoard($: EngineInterface, dir: string) {
  try {
    return parsePersonal(await $.fs.read(`${dir}/config.json`))
  } catch {
    return null
  }
}

/** The configured badges, or the red badge saying what is wrong with the file. A missing file configures none. */
async function configured($: EngineInterface, dir: string): Promise<Configured[] | StateBadge> {
  const file = `${dir}/badges.json`
  let text: string
  try {
    if (!(await $.fs.exists(file))) return []
    text = await $.fs.read(file)
  } catch (error) {
    return badgesProblem(file, `could not be read: ${String(error)}`)
  }
  const parsed = parseBadges(text)
  return 'problem' in parsed ? badgesProblem(file, parsed.problem) : parsed.badges
}

/** Runs `argv` in `cwd` and answers its badge value; null, logged, when it fails, times out or prints nothing. */
async function value($: EngineInterface, label: string, argv: string[], cwd: string, timeoutMs: number): Promise<string | null> {
  let read: { value: string } | { why: string }
  try {
    const ran = await $.process.run(['/bin/sh', '-c', BADGE, 'badge', ...argv], { cwd, timeoutMs })
    read = badgeValue(ran.exitCode, ran.stdout)
  } catch (error) {
    read = { why: `did not finish within ${timeoutMs} ms: ${String(error)}` }
  }
  if ('value' in read) return read.value
  $.ui.log(`board: the ${label} badge is hidden, because its command ${read.why}`, { to: 'debug' })
  return null
}

/** Reads the state badges once: each configured command in the session's directory, then the board's name, which it answers. */
async function readState($: EngineInterface, cwd: string, root: string): Promise<string | null> {
  const dir = await configDir($)
  const [listed, personal] = await Promise.all([configured($, dir), personalBoard($, dir)])
  const badges = Array.isArray(listed) ? listed : []
  const [values, where] = await Promise.all([
    Promise.all(badges.map(async b => ({ label: b.label, value: await value($, b.label, b.argv, cwd, BADGE_MS) }))),
    $.process.run(['/bin/sh', '-c', WHERE], { cwd: root, timeoutMs: TIMEOUT_MS }).catch(() => null),
  ])
  const shown: StateBadge[] = Array.isArray(listed)
    ? values.flatMap(b => (b.value === null ? [] : [{ label: b.label, value: b.value, problem: null }]))
    : [listed]
  const board = where === null ? null : boardName(where.exitCode, where.stdout, personal)
  await update($, state, () => stateBadges(shown, board))
  return board
}

/** Starts the speed check detached; a check that cannot start is logged and changes nothing else. */
async function speed($: EngineInterface, root: string) {
  try {
    // The desktop app names this session's `local_` id, the form questions use.
    const host = await $.env.get('CLAUDE_CODE_HOST_SESSION_ID')
    await $.process.run(['/bin/sh', '-c', speedLine(PATH, host)], { cwd: root, timeoutMs: TIMEOUT_MS })
  } catch (error) {
    $.ui.log(`board: the speed check did not start: ${String(error)}`, { to: 'debug' })
  }
}

/** The rules the block or a later check's row gives in full. */
const toldBy = (answer: Checked | null) => (answer?.kind === 'read' ? toldInFull(answer.rules) : [])

/** Runs rules.check at the repository root. */
async function check($: EngineInterface, root: string): Promise<Checked | null> {
  try {
    const ran = await $.process.run(['/bin/sh', '-c', CHECK], { cwd: root, timeoutMs: CHECK_MS })
    return parseCheck(root, ran.exitCode, ran.stdout, ran.stderr)
  } catch (error) {
    return { kind: 'failed', root, code: 'not run', message: String(error) }
  }
}

// The shown file keeps at most this many blobs, the newest last.
const SHOWN_KEPT = 200

/** The file of the notes this machine has shown: `$XDG_STATE_HOME/board/notes-shown.json`, or under `~/.local/state`. */
async function shownFile($: EngineInterface) {
  const xdg = await $.env.get('XDG_STATE_HOME')
  return `${xdg !== undefined && xdg !== '' ? xdg : `${(await $.env.get('HOME')) ?? ''}/.local/state`}/board/notes-shown.json`
}

/** The blobs of the notes this machine has shown; none when the file is missing or unreadable. */
async function shownBlobs($: EngineInterface): Promise<string[]> {
  try {
    const file = await shownFile($)
    if (!(await $.fs.exists(file))) return []
    const value: unknown = JSON.parse(await $.fs.read(file))
    return Array.isArray(value) ? value.filter((blob): blob is string => typeof blob === 'string') : []
  } catch {
    return []
  }
}

/** Runs `upgrade apply` at the root for at most `timeoutMs`, and reads what it did. */
async function runApply($: EngineInterface, root: string, timeoutMs: number): Promise<Applied> {
  try {
    const ran = await $.process.run(['/bin/sh', '-c', APPLY], { cwd: root, timeoutMs })
    return parseApplied(ran.exitCode, ran.stdout)
  } catch (error) {
    return { kind: 'failed', code: 'not run', message: String(error) }
  }
}

/**
 * Runs `upgrade check` at the root, then `upgrade apply` when check names it
 * on a release build and enough of CHECK_MS is left, and keeps their answers
 * and the notes this machine has not shown. When the first message has gone,
 * the block follows as one hidden row.
 */
async function checkUpgrade($: EngineInterface, root: string) {
  const started = await $.clock.now()
  let answer: Upgrade
  try {
    const ran = await $.process.run(['/bin/sh', '-c', UPGRADE], { cwd: root, timeoutMs: CHECK_MS })
    answer = parseUpgrade(ran.exitCode, ran.stdout)
  } catch (error) {
    answer = { kind: 'failed', code: 'not run', message: String(error) }
  }
  const left = CHECK_MS - ((await $.clock.now()) - started)
  const applied = shouldApply(answer) && left >= APPLY_LEAST_MS ? await runApply($, root, left) : null
  const notes = unshown(answer, await shownBlobs($))
  if (await read($, sent)) {
    const block = upgradeBlock(answer, notes, applied)
    if (block === null) return
    await markShown($, block.shown)
    await $.session.append({ message: { type: 'user', content: [{ type: 'text', text: block.text }] } })
    return
  }
  await update($, upgradeNotes, () => notes)
  await update($, upgradeApplied, () => applied)
  await update($, upgrade, () => answer)
}

/** Adds the blobs of `notes` to the shown file; a file that cannot be written is logged. */
async function markShown($: EngineInterface, notes: Note[]) {
  if (notes.length === 0) return
  try {
    const blobs = [...(await shownBlobs($)), ...notes.map(note => note.blob)]
    await $.fs.write(await shownFile($), JSON.stringify([...new Set(blobs)].slice(-SHOWN_KEPT)))
  } catch (error) {
    $.ui.log(`board: the shown notes could not be written: ${String(error)}`, { to: 'debug' })
  }
}

/** The store's value of remembered checks; undefined, logged, when the store cannot be read. */
async function stored($: EngineInterface): Promise<unknown> {
  try {
    return await $.store.get(REMEMBERED)
  } catch (error) {
    $.ui.log(`board: the remembered rules could not be read: ${String(error)}`, { to: 'debug' })
    return undefined
  }
}

/** Sets or removes the root's remembered check; a store that refuses is logged. */
async function remember($: EngineInterface, root: string, entry: Remembered | null) {
  try {
    await $.store.set(REMEMBERED, remembering(await stored($), root, entry))
  } catch (error) {
    $.ui.log(`board: the rules for ${root} could not be remembered: ${String(error)}`, { to: 'debug' })
  }
}

/**
 * Keeps a check's answer for the session. A failure leaves remembered rules
 * in place and marks them as possibly out of date. Once the first message has
 * carried the block, an answer that tells other rules than it did, or that
 * failure, is appended as one hidden row. The row names most rules without
 * their requirements, so it marks as told only those it gives in full.
 */
async function settle($: EngineInterface, root: string, answer: Checked | null) {
  const before = await read($, checked)
  if (answer?.kind === 'failed' && before?.kind === 'read' && before.at !== undefined) {
    $.ui.log(`board: the rules check for ${root} failed, so the session keeps the rules from the check at ${checkedAt(before.at)}: ${answer.code}: ${answer.message}`, { to: 'debug' })
    const stale = { code: answer.code, message: answer.message }
    await update($, checked, () => ({ ...before, stale }))
    if (await read($, sent)) {
      await $.session.append({ message: { type: 'user', content: [{ type: 'text', text: staleText(root, before.at, stale) }] } })
    }
    return
  }
  await update($, checked, () => answer)
  if (!(await read($, sent)) || sameRules(before, answer)) return
  await $.session.append({ message: { type: 'user', content: [{ type: 'text', text: freshText(answer, root) }] } })
  await update($, told, all => ({ ...all, '': [...(all[''] ?? []), ...toldBy(answer)] }))
}

/** Checks the root, its upgrade and the badges, keeps them for the session, and remembers a good check. */
async function refresh($: EngineInterface, cwd: string, root: string) {
  const [answer, board] = await Promise.all([
    check($, root).then(async answer => {
      await settle($, root, answer)
      return answer
    }),
    readState($, cwd, root),
    checkUpgrade($, root),
  ])
  if (answer === null) await remember($, root, null)
  else if (answer.kind === 'read') await remember($, root, { at: await $.clock.now(), rules: answer.rules, board })
}

// A file's rules depend on its own path, since a pattern such as *.rs
// differs between files of one directory, so the cache is per file. It starts
// over when the module reloads.
const forPath = new Map<string, Rule[] | null>()

/** Appends a hidden row giving the requirement of each rule on `file` the conversation has not been given. */
// The path goes to board relative to the root, so a file in a directory that
// does not exist yet is looked up too. A file outside the root, or a session
// in a repository no board holds, runs nothing.
async function beforeEdit($: EngineInterface, file: string, agentId: string | undefined) {
  const root = (await read($, checked))?.root
  if (root === undefined || !file.startsWith(`${root}/`)) return
  if (!forPath.has(file)) {
    const relative = `./${file.slice(root.length + 1)}`
    const ran = await $.process.run(['/bin/sh', '-c', FOR_PATH, 'for-path', relative], { cwd: root, timeoutMs: TIMEOUT_MS })
    forPath.set(file, parseForPath(ran.exitCode, ran.stdout))
  }
  const key = agentId ?? ''
  const known = new Set((await read($, told))[key] ?? [])
  const fresh = (forPath.get(file) ?? []).filter(c => !known.has(c.rule))
  if (fresh.length === 0) return
  await $.session.append({
    message: { type: 'user', content: [{ type: 'text', text: reminder(file, fresh) }] },
    ...(agentId === undefined ? {} : { agentId }),
  })
  await update($, told, all => ({ ...all, [key]: [...(all[key] ?? []), ...fresh.map(c => c.rule)] }))
}

export const register: Register = on => {
  // A root checked before starts with its remembered rules and badge, and
  // waits on no board command. A root with nothing remembered waits up to
  // TIMEOUT_MS for its first check. Either way the check and the state badges
  // run side by side on a timer, so they outlive the start.
  on('session.start', async ($, e, next) => {
    const started = await next(e)
    const root = await repositoryRoot($, e.cwd)
    const remembered = recalled(await stored($), root)
    const shown: Checked = remembered === null ? { kind: 'pending', root } : { kind: 'read', root, rules: remembered.rules, at: remembered.at }
    await update($, checked, () => shown)
    if (remembered !== null) {
      await update($, state, () => stateBadges([], remembered.board))
    }
    const ran = new Promise<void>(resolve => {
      $.clock.after(0, () => {
        refresh($, e.cwd, root)
          .catch((error: unknown) => $.ui.log(`board: the rules check for ${root} stopped: ${String(error)}`, { to: 'debug' }))
          .finally(resolve)
      })
    })
    await speed($, root)
    if (remembered === null) {
      let timer: { cancel: () => void } | undefined
      const waited = new Promise<void>(resolve => {
        timer = $.clock.after(TIMEOUT_MS, resolve)
      })
      await Promise.race([ran, waited])
      timer?.cancel()
    }
    return started
  })

  // One block, which the engine sends in the first request and again after a
  // compaction or /clear. The rows that gave requirements are gone then, and
  // the block names most rules without theirs, so the main conversation
  // counts as told only the rules the block gives in full. `sent` is
  // set before `checked` is read, so a check that settles in between appends
  // its row rather than being lost.
  on('prompt.context', async ($, e, next) => {
    const context = await next(e)
    await update($, sent, () => true)
    const answer = await read($, checked)
    await update($, told, all => ({ ...all, '': toldBy(answer) }))
    const text = answer === null ? null : contextText(answer)
    const upgraded = await read($, upgrade)
    const notes = await read($, upgradeNotes)
    const built = upgraded === null ? null : upgradeBlock(upgraded, notes, await read($, upgradeApplied))
    if (built !== null) await markShown($, built.shown)
    const upgradeText = built?.text ?? null
    const blocks = context.blocks.filter(b => b.name !== BLOCK && b.name !== UPGRADE_BLOCK)
    if (text !== null) blocks.push({ name: BLOCK, text })
    if (upgradeText !== null) blocks.push({ name: UPGRADE_BLOCK, text: upgradeText })
    if (text === null && upgradeText === null) return context
    return { ...context, blocks }
  })

  // A lookup that fails leaves the edit to run as it would without the mod.
  // A file written through a Bash command, such as by `board put`, gets no
  // row; the block gives rules on board record folders in full for that.
  on('tool.call', { tool: 'Edit' }, async ($, e, next) => {
    await beforeEdit($, e.file_path, e.agentId)
    return next(e)
  }).catch(($, e, next) => next(e))
  on('tool.call', { tool: 'Write' }, async ($, e, next) => {
    await beforeEdit($, e.file_path, e.agentId)
    return next(e)
  }).catch(($, e, next) => next(e))
  on('tool.call', { tool: 'NotebookEdit' }, async ($, e, next) => {
    await beforeEdit($, e.notebook_path, e.agentId)
    return next(e)
  }).catch(($, e, next) => next(e))

  // The host asks each plugin for its own row; this mod draws into every Board mod's.
  keepOneBand(on)
  on('ui.render', { component: 'AbovePrompt', plugin: '*' }, async ($, e, next) => {
    const below = await next(e)
    if (e.props.hasSurvey || !drawsInto(e.plugin)) return below
    const answer = await read($, checked)
    const badges = await read($, state)
    const button = answer === null ? null : rulesBadge(answer)
    const { Box, Button, Text } = $.ui.resolve(e)
    const parts: RenderElement[] = []
    if (badges.length > 0) {
      parts.push(
        (
          <Box key={SLOT.state} flexDirection="row" flexWrap="wrap" columnGap={1}>
            {badges.map(b =>
              b.problem !== null ? (
                <Text color="red">{b.problem}</Text>
              ) : (
                <Box columnGap={1}>
                  <Text dimColor>{b.label}</Text>
                  <Text inverse> {b.value} </Text>
                </Box>
              ),
            )}
          </Box>
        ) as RenderElement,
      )
    }
    if (button !== null && answer !== null) {
      parts.push(
        (
          <Box key={SLOT.controls}>
            <Button key="rules" label={button.label} onPress={() => void $.ui.open({ id: PANE, title: paneTitle(answer) })}>
              {button.problem ? <Text color="red">{button.label}</Text> : button.label}
            </Button>
          </Box>
        ) as RenderElement,
      )
    }
    return joinBand(below, parts)
  })

  on('ui.render', { component: 'Pane', requestId: PANE }, async ($, e) => {
    const { Box, Text } = $.ui.resolve(e)
    const answer = await read($, checked)
    if (answer === null) return <Text dimColor>No board holds this session's repository, so it has no rules.</Text>
    if (answer.kind === 'pending') return <Text dimColor>board call rules.check is still running for {answer.root}.</Text>
    if (answer.kind === 'failed') {
      return (
        <Box flexDirection="column">
          <Text color="red">board call rules.check failed for {answer.root}, so its rules are unknown.</Text>
          <Text>
            {answer.code}: {answer.message}
          </Text>
        </Box>
      )
    }
    return (
      <Box flexDirection="column">
        <Text bold>{paneTitle(answer)}</Text>
        {sections(answer.rules).map(section => (
          <Box key={section.heading} flexDirection="column" marginTop={1}>
            <Text dimColor bold>
              {section.heading}
            </Text>
            {section.rules.length === 0 ? (
              <Text dimColor>None.</Text>
            ) : (
              section.rules.map(c => (
                <Box key={c.rule} flexDirection="column">
                  <Text>
                    <Text color="suggestion">{c.rule}</Text>: {c.requirement}
                    {c.usage ? ` (now ${c.usage})` : ''}
                    {c.described ? ' (described)' : ''}
                  </Text>
                  {c.close ? <Text dimColor>{`  ${c.close}`}</Text> : null}
                </Box>
              ))
            )}
          </Box>
        ))}
        <Box marginTop={1}>
          <Text dimColor>{REMINDER_NOTE}</Text>
        </Box>
      </Box>
    )
  })
}
