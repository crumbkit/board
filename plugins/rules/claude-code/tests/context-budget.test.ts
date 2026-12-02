import { expect, test } from 'claude-code/testing'

import { contextText, parseCheck } from '../hooks/rules'
import { ITEMS, MAX_WORDS, PER_ITEM_WORDS, measure, overBudget, words } from './context-budget'

// These hold the rules block to lint.toml's [mod_context] budget, measured
// on five rules of each kind the block lists, as long as a repository's own
// rules, with a budget that could not read a file, a version rule with a pin
// behind, a rule with more path patterns than its line shows, an obligation
// and a described rule that give no patterns and so keep their requirement,
// and a warning. They also prove how tests/context-budget.ts measures a block, which
// every mod that adds one keeps an identical copy of.

const ROOT = '/work/crumbkit'
const report = (output: object) => JSON.stringify({ schema: 'board/call-report/v2', data: { plugin: 'rules', output } })
const LEAVES = {
  rule: '/rules/crumbkit/plan-leaves',
  requirement:
    'Each milestone leaf in plan/ holds at most 1,300 words. PLAN.md links each leaf once, links no missing leaf, ' +
    'and plan/ holds no subdirectory; a milestone too big for one leaf is split into two milestones.',
  budget: 'words',
  used: 1221,
  max: 1300,
  files: ['/work/crumbkit/plan/runs.md', '/work/crumbkit/plan/map.md'],
  unreadable: [{ file: '/work/crumbkit/plan/rules.md', code: 'board::path::shadowed' }],
}
const RUST = { rule: '/rules/toolchains/rust', requirement: 'Pin the latest stable Rust in rust-toolchain.toml.', at_least: '1.99.1', files: ['/work/crumbkit/rust-toolchain.toml'], behind: [{ file: '/work/crumbkit/rust-toolchain.toml', line: 2, found: '1.98.0' }] }
const SMALL = {
  rule: '/rules/crumbkit/stay-small',
  kind: 'standing',
  requirement:
    'A change adds the least code that does the job. Before adding a module, a dependency or a flag, look for one ' +
    'that already does the job, and delete code that a change leaves unused.',
  files: 12,
  // More patterns than the block shows, so its line carries five and counts the rest.
  paths: ['crates/*/src/**/*.rs', 'crates/*/Cargo.toml', 'plugins/*/claude-code/hooks/**', 'scripts/**', 'xtask/src/**', 'Cargo.toml', 'docs/**/*.md'],
  purpose: 'p',
}
const OWED = {
  rule: '/rules/crumbkit/docs-owed-9',
  kind: 'obligation',
  requirement: 'The merge of #9 owes a sweep of docs/commands for the flags it renamed.',
  files: 1,
  paths: [],
  purpose: 'p',
  close:
    'Once the work this obligation names is committed, delete it with ' +
    "`board rm /rules/crumbkit/docs-owed-9 -m '<message naming the work>'`; merging the work does not clear it.",
}
const TONE = { rule: '/rules/crumbkit/tone', kind: 'standing', requirement: 'Write plain declarative sentences.', files: 0, paths: [], purpose: 'p', state: 'described' }
// A warning rules.check gives beside the rules, which the block prints once.
const WARNINGS = [
  { code: 'board::ref::unreadable', detail: '/rules/crumbkit/stay-small names /projects/crumbkit/notes.md, which the index cannot read yet' },
]
const RULES = [
  { measured: [LEAVES] },
  { versions: [RUST] },
  { stated: [SMALL] },
  { stated: [OWED] },
  { stated: [TONE] },
]

/** The block for the rules at `items`, as remembered from an earlier check. */
function block(items: number[]): string | null {
  const output = { measured: [] as object[], versions: [] as object[], stated: [] as object[], warnings: WARNINGS }
  for (const rule of items.flatMap(index => RULES[index] ?? [])) {
    for (const [key, list] of Object.entries(rule)) output[key as 'measured' | 'versions' | 'stated'].push(...list)
  }
  const checked = parseCheck(ROOT, 0, report(output), '')
  if (checked === null || checked.kind !== 'read') return checked === null ? null : contextText(checked)
  return contextText({ ...checked, at: Date.UTC(2026, 10, 29, 1, 56) })
}

test('the block for five rules keeps its fixed text and each rule within the mod_context budget', () => {
  expect(RULES.length).toBe(ITEMS)
  expect(overBudget(measure(block))).toBeNull()
})

test('the budget fixture measures a line with path patterns and lines that keep their requirement', () => {
  const text = block([2, 3, 4]) ?? ''
  expect(text).toContain(`- ${SMALL.rule} on ${SMALL.paths.slice(0, 5).join(', ')} and 2 more`)
  expect(text).not.toContain(SMALL.requirement)
  expect(text).toContain(`- ${OWED.rule}: ${OWED.requirement}\n  ${OWED.close}`)
  expect(text).toContain(`- ${TONE.rule}: ${TONE.requirement} (described)`)
})

test('the blocks for a check still running and a check that failed keep within the fixed budget', () => {
  const pending = contextText({ kind: 'pending', root: ROOT })
  const failed = contextText({ kind: 'failed', root: ROOT, code: 'board::index::busy', message: 'the index is busy; run it again' })
  expect(overBudget({ fixed: words(pending), items: [] })).toBeNull()
  expect(overBudget({ fixed: words(failed), items: [] })).toBeNull()
})

/** A block of `fixed` words that lists each item it is given in `item` words. */
const synthetic = (fixed: number, item: number) => (items: number[]) =>
  Array.from({ length: fixed + items.length * item }, () => 'word').join(' ')

test('measure gives the fixed text and the words each item adds', () => {
  expect(measure(synthetic(7, 3))).toEqual({ fixed: 7, items: [3, 3, 3, 3, 3] })
  const growing = (items: number[]) => ['intro', ...items.map(index => 'item '.repeat(index + 1))].join(' ')
  expect(measure(growing)).toEqual({ fixed: 1, items: [1, 2, 3, 4, 5] })
})

test('a block at the budget passes, and its twin one word over in its fixed text or an item fails and says by how much', () => {
  expect(overBudget(measure(synthetic(MAX_WORDS, PER_ITEM_WORDS)))).toBeNull()
  expect(overBudget(measure(synthetic(MAX_WORDS + 1, PER_ITEM_WORDS)))).toContain(
    `the fixed text holds ${MAX_WORDS + 1} words, over mod_context.max_words = ${MAX_WORDS}`,
  )
  expect(overBudget(measure(synthetic(MAX_WORDS, PER_ITEM_WORDS + 1)))).toContain(
    `item 5 adds ${PER_ITEM_WORDS + 1} words, over mod_context.per_item_words = ${PER_ITEM_WORDS}`,
  )
})

test('words counts whitespace-separated words, as cargo xtask lint does, and no block as none', () => {
  expect(words('one  two\nthree\tfour\n')).toBe(4)
  expect(words('')).toBe(0)
  expect(words(null)).toBe(0)
})
