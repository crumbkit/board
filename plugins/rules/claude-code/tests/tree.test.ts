import { expect, test } from 'claude-code/testing'

import { contextText, parseCheck } from '../hooks/rules'
import { PER_ITEM_WORDS, words } from './context-budget'

// These prove how the context block lists a tree or exists rule that
// rules.check applied: one line per rule, naming what it found in how many
// repositories, within the per-item word budget however much it found.

const ROOT = '/work/crumbkit'
const report = (output: object) => JSON.stringify({ schema: 'board/call-report/v2', data: { plugin: 'rules', output } })
const deep = (n: number) => ({ file: `/repos/board/docs/a/b/c/d/${n}.md`, level: 5 })
const TREE = {
  rule: '/rules/imposed/trial/docs-node-ceiling',
  kind: 'standing',
  requirement: 'Each doc holds at most its level’s budget.',
  check: 'tree',
  files: 487,
  repositories: 14,
  over_level: [{ file: '/repos/board/docs/a.md', level: 2, used: 900, max: 800 }],
  too_deep: Array.from({ length: 19 }, (_, i) => deep(i)),
  unreached: [],
  broken_links: [],
  missing: [],
  omitted: { over_level: 2, too_deep: 4, unreached: 7, broken_links: 0, missing: 0 },
  unreadable: [],
}
const CLEAN = {
  ...TREE,
  rule: '/rules/example/tree',
  repositories: 1,
  over_level: [],
  too_deep: [],
  omitted: null,
}
const EXISTS = {
  ...CLEAN,
  rule: '/rules/imposed/trial/docs-architecture',
  requirement: 'Each repository has docs/architecture.md.',
  check: 'exists',
  files: 12,
  repositories: 14,
  missing: ['/repos/crumbkit-hq', '/repos/service-contracts'],
}

const lines = (output: object) => {
  const checked = parseCheck(ROOT, 0, report({ measured: [], stated: [], ...output }), '')
  const text = checked === null ? '' : (contextText(checked) ?? '')
  return text.split('\n').filter(line => line.startsWith('- '))
}

test('a tree rule names its docs over budget, too deep and unreached in how many repositories', () => {
  expect(lines({ trees: [TREE] })).toEqual([
    '- /rules/imposed/trial/docs-node-ceiling: Each doc holds at most its level’s budget. (now 3 docs over budget, 23 too deep, 7 unreached in 14 repositories)',
  ])
})

test('a tree rule with broken links counts them, and a clean one names its one repository', () => {
  const broken = { ...CLEAN, broken_links: [{ file: '/DOCS.md', line: 3, target: 'docs/gone.md' }] }
  expect(lines({ trees: [broken, CLEAN] })).toEqual([
    '- /rules/example/tree: Each doc holds at most its level’s budget. (now 0 docs over budget, 0 too deep, 0 unreached, 1 broken link in 1 repository)',
    '- /rules/example/tree: Each doc holds at most its level’s budget. (now 0 docs over budget, 0 too deep, 0 unreached in 1 repository)',
  ])
})

test('an exists rule that finds every file says every required doc exists', () => {
  expect(lines({ trees: [{ ...EXISTS, missing: [] }] })).toEqual([
    '- /rules/imposed/trial/docs-architecture: Each repository has docs/architecture.md. (now every required doc exists)',
  ])
})

test('an exists rule with repositories missing the file counts them', () => {
  expect(lines({ trees: [EXISTS] })).toEqual([
    '- /rules/imposed/trial/docs-architecture: Each repository has docs/architecture.md. (now missing in 2 of 14 repositories)',
  ])
})

test('a tree rule that could not read a doc counts it', () => {
  const unread = { ...CLEAN, unreadable: [{ file: '/repos/board/docs/b.md', code: 'board::path::shadowed' }] }
  expect(lines({ trees: [unread] })).toEqual([
    '- /rules/example/tree: Each doc holds at most its level’s budget. (now 0 docs over budget, 0 too deep, 0 unreached in 1 repository, 1 unreadable)',
  ])
})

test('an answer with no trees list, from an older Board, lists the other rules as before', () => {
  const tone = { rule: '/rules/example/tone', requirement: 'Write plainly.', purpose: 'p', kind: 'standing', files: 0, paths: [], state: 'described' }
  expect(lines({ stated: [tone] })).toEqual(['- /rules/example/tone: Write plainly. (described)'])
})

test('a tree or exists rule line stays within the per-item budget whatever it found', () => {
  for (const line of lines({ trees: [TREE, CLEAN, EXISTS] })) {
    expect(words(line) <= PER_ITEM_WORDS).toBe(true)
  }
})
