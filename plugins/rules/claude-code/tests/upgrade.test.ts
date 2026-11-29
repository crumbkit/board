import { expect, test } from 'claude-code/testing'

import { BLOCK_WORDS, appliedLine, parseApplied, parseUpgrade, shouldApply, unshown, upgradeBlock, upgradeText } from '../hooks/upgrade'
import { ITEMS, measure, overBudget, words } from './context-budget'

// These pin how the mod reads `board upgrade check --json`, which notes it
// shows once per machine, and hold the upgrade block to lint.toml's
// [mod_context] budget on five items: two steps and three long notes.

const LONG = Array.from({ length: 200 }, (_, index) => `word${index}`).join(' ')
const note = (index: number) => ({
  path: `/notes/2026-11-2${index}-board-0.1.10-on-mini-${index}.md`,
  blob: `b${index}`,
  date: `2026-11-2${index}`,
  text: `# Board 0.1.10 is installed on mini-${index}\n\n${LONG}\n`,
})
const STEPS = [
  { command: 'brew upgrade crumbkit/tap/board && board skills install', why: 'Board 0.1.11 is released and this machine runs 0.1.10' },
  { command: 'board upgrade apply', why: 'this machine has left no note for Board 0.1.10; apply writes it' },
]
const report = (data: object) => JSON.stringify({ schema: 'board/upgrade-check-report/v1', data, failures: [] })

test('a check report gives its steps and notes, and a refusal gives its code and message', () => {
  const read = parseUpgrade(0, report({ steps: STEPS, notes: [note(1)] }))
  expect(read).toEqual({ kind: 'read', steps: STEPS, notices: [], notes: [note(1)], source: true, machine: null, state: 'current' })
  const refusal = JSON.stringify({ code: 'board::upgrade::release_unreachable', message: 'offline' })
  expect(parseUpgrade(1, refusal)).toEqual({ kind: 'failed', code: 'board::upgrade::release_unreachable', message: 'offline' })
  expect(parseUpgrade(1, '').kind).toBe('failed')
})

test('a note this machine showed before is left out, and one it has not is shown', () => {
  const read = parseUpgrade(0, report({ steps: [], notes: [note(1), note(2)] }))
  expect(unshown(read, ['b1']).map(shown => shown.blob)).toEqual(['b2'])
  expect(unshown(read, ['b1', 'b2'])).toEqual([])
})

test('the block names each step and the start of each note, and is absent with neither', () => {
  const read = parseUpgrade(0, report({ steps: STEPS, notes: [note(1)] }))
  const text = upgradeText(read, unshown(read, [])) ?? ''
  expect(text).toContain('`board upgrade apply`: this machine has left no note')
  expect(text).toContain('Install the newest Board on this machine')
  expect(text).toContain('/notes/2026-11-21-board-0.1.10-on-mini-1.md: Board 0.1.10 is installed on mini-1.')
  expect(text).toContain('`board get /notes/2026-11-21-board-0.1.10-on-mini-1.md` prints the rest')
  const quiet = parseUpgrade(0, report({ steps: [], notes: [] }))
  expect(upgradeText(quiet, [])).toBeNull()
  const failed = upgradeText({ kind: 'failed', code: 'exit 2', message: 'no such command' }, [])
  expect(failed).toContain('failed with exit 2')
})

test('the block for two steps and three long notes keeps within the mod_context budget', () => {
  const items = [...STEPS.map(step => ({ step })), ...[1, 2, 3].map(index => ({ note: note(index) }))]
  expect(items.length).toBe(ITEMS)
  const block = (chosen: number[]) => {
    const picked = chosen.flatMap(index => items[index] ?? [])
    const steps = picked.flatMap(item => ('step' in item ? [item.step] : []))
    const notes = picked.flatMap(item => ('note' in item ? [item.note] : []))
    const read = parseUpgrade(0, report({ steps, notes }))
    return upgradeText(read, unshown(read, []))
  }
  expect(overBudget(measure(block))).toBeNull()
  expect(words(block([0, 1, 2, 3, 4]))).toBeGreaterThan(100)
})

test('the hook applies only for an installed release build that check names apply for, and never below min_board', () => {
  const at = (data: object) => parseUpgrade(0, report({ steps: STEPS, notes: [], machine: 'laptop', state: 'behind', ...data }))
  expect(shouldApply(at({ source: false }))).toBe(true)
  expect(shouldApply(at({ source: true }))).toBe(false)
  expect(shouldApply(at({}))).toBe(false)
  expect(shouldApply(at({ source: false, state: 'too_old' }))).toBe(false)
  expect(shouldApply(at({ source: false, steps: [STEPS[0]] }))).toBe(false)
  expect(shouldApply({ kind: 'failed', code: 'exit 1', message: '' })).toBe(false)
})

test('an apply report is one line naming what it raised, enabled, ran, refused and wrote, and a refusal names its code', () => {
  const applied = parseApplied(
    0,
    JSON.stringify({
      schema: 'board/upgrade-apply-report/v1',
      data: { raised: '0.1.10', enabled: ['rules'], migrated: ['github.migrate'], refused: [], note: '/notes/n.md', waiting: ['mini'] },
    }),
  )
  const line = appliedLine(applied)
  expect(line.split('\n')).toHaveLength(1)
  expect(line).toContain('`board upgrade apply` ran at session start')
  expect(line).toContain('raised min_board to 0.1.10')
  expect(line).toContain('enabled rules')
  expect(line).toContain('wrote /notes/n.md')
  expect(line).toContain('mini')
  const refused = parseApplied(1, JSON.stringify({ code: 'board::config::board_too_old', message: 'old' }))
  expect(appliedLine(refused)).toContain('failed with board::config::board_too_old')
})

test("this machine's own notes are not shown as other machines' notes", () => {
  const own = { ...note(1), path: '/notes/2026-11-21-board-0.1.10-on-laptop.md', blob: 'own' }
  const read = parseUpgrade(0, report({ steps: [], notes: [own, note(2)], machine: 'laptop' }))
  expect(unshown(read, []).map(shown => shown.blob)).toEqual(['b2'])
})

test('the whole block keeps within its word cap and names how many notes it left out', () => {
  const many = Array.from({ length: 60 }, (_, index) => ({ ...note(1), path: `/notes/n-${index}.md`, blob: `m${index}` }))
  const read = parseUpgrade(0, report({ steps: STEPS, notes: many }))
  const text = upgradeText(read, unshown(read, [])) ?? ''
  expect(words(text)).toBeLessThanOrEqual(BLOCK_WORDS)
  expect(text).toMatch(/\d+ more notes? left out; `board upgrade check` lists them/)
})

test('when the hook ran apply, the block gives its line and leaves the apply step out', () => {
  const read = parseUpgrade(0, report({ steps: STEPS, notes: [], source: false }))
  const applied = parseApplied(0, JSON.stringify({ schema: 'board/upgrade-apply-report/v1', data: { raised: null, enabled: [], migrated: [], refused: [], note: '/notes/n.md', waiting: [] } }))
  const text = upgradeText(read, [], applied) ?? ''
  expect(text).toContain('`board upgrade apply` ran at session start')
  expect(text).not.toContain('- `board upgrade apply`:')
  expect(text).toContain('brew upgrade crumbkit/tap/board')
})

test('the notes the word cap left out are not among the notes the block shows', () => {
  const many = Array.from({ length: 60 }, (_, index) => ({ ...note(1), path: `/notes/n-${index}.md`, blob: `m${index}` }))
  const read = parseUpgrade(0, report({ steps: STEPS, notes: many }))
  const block = upgradeBlock(read, unshown(read, []))
  const lines = (block?.text ?? '').split('\n').filter(line => line.startsWith('- /notes/'))
  expect(block?.shown.map(shown => shown.path)).toEqual(lines.map(line => line.slice(2).split(':')[0]))
  expect(block?.shown.length).toBeLessThan(many.length)
  const few = parseUpgrade(0, report({ steps: [], notes: [note(1), note(2)] }))
  expect(upgradeBlock(few, unshown(few, []))?.shown.map(shown => shown.blob)).toEqual(['b1', 'b2'])
})

test('a notice for the person is shown as one, with no step to run, and a block with only a notice is not absent', () => {
  const notice = "agent-skill in ~/.claude/skills differs from this Board's skills, but the folders tdd there are not Board's"
  const read = parseUpgrade(0, report({ steps: [], notices: [notice], notes: [] }))
  const text = upgradeText(read, []) ?? ''
  expect(text).toContain(`Tell the person: ${notice}`)
  expect(text).not.toContain('Run each step below')
  const none = parseUpgrade(0, report({ steps: [], notices: [], notes: [] }))
  expect(upgradeText(none, [])).toBeNull()
})
