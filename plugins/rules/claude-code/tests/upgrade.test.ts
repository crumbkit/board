import { expect, test } from 'claude-code/testing'

import { parseUpgrade, unshown, upgradeText } from '../hooks/upgrade'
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
  expect(read).toEqual({ kind: 'read', steps: STEPS, notes: [note(1)] })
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
