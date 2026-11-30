import { expect, test } from 'claude-code/testing'

import { contextText, parseCheck } from '../hooks/rules'
import { PER_ITEM_WORDS, words } from './context-budget'

// These prove how the context block lists a pattern rule that rules.check
// applied to its files: one line per rule, naming how many matches it found
// in how many files, within the per-item word budget however many it found.

const ROOT = '/work/crumbkit'
const report = (output: object) => JSON.stringify({ schema: 'board/call-report/v2', data: { plugin: 'rules', output } })
const finding = (line: number) => ({ file: '/work/crumbkit/docs/a.md', line, text: `main.rs:${line}` })
const CITATIONS = {
  rule: '/rules/imposed/trial/docs-no-line-citations',
  kind: 'standing',
  requirement: 'A doc cites code by its path, never by a line number.',
  files: 14,
  findings: Array.from({ length: 20 }, (_, i) => finding(i + 1)),
  omitted: 3,
  unreadable: [],
}
const CLEAN = { ...CITATIONS, rule: '/rules/example/clean', files: 1, findings: [], omitted: null }

const lines = (output: object) => {
  const checked = parseCheck(ROOT, 0, report({ measured: [], stated: [], ...output }), '')
  const text = checked === null ? '' : (contextText(checked) ?? '')
  return text.split('\n').filter(line => line.startsWith('- '))
}

test('a pattern rule with matches names how many it found in how many files', () => {
  expect(lines({ patterns: [CITATIONS] })).toEqual([
    '- /rules/imposed/trial/docs-no-line-citations: A doc cites code by its path, never by a line number. (now 23 matches in 14 files)',
  ])
})

test('a pattern rule with no match says so and names the files it read', () => {
  expect(lines({ patterns: [CLEAN] })).toEqual([
    '- /rules/example/clean: A doc cites code by its path, never by a line number. (now no match in 1 file)',
  ])
})

test('one match in one file is named in the singular', () => {
  expect(lines({ patterns: [{ ...CLEAN, findings: [finding(3)] }] })).toEqual([
    '- /rules/example/clean: A doc cites code by its path, never by a line number. (now 1 match in 1 file)',
  ])
})

test('a pattern rule that could not read a file counts it', () => {
  const unread = { ...CLEAN, unreadable: [{ file: '/work/crumbkit/docs/b.md', code: 'board::path::shadowed' }] }
  expect(lines({ patterns: [unread] })).toEqual([
    '- /rules/example/clean: A doc cites code by its path, never by a line number. (now no match in 1 file, 1 unreadable)',
  ])
})

test('an answer with no patterns list, from an older Board, lists the other rules as before', () => {
  expect(lines({})).toEqual([])
})

test('a pattern rule line stays within the per-item budget whatever it found', () => {
  for (const line of lines({ patterns: [CITATIONS, CLEAN] })) {
    expect(words(line) <= PER_ITEM_WORDS).toBe(true)
  }
})
