import { expect, test } from 'claude-code/testing'

import { contextText, parseCheck } from '../hooks/rules'
import { PER_ITEM_WORDS, words } from './context-budget'

// These prove how the context block lists a contains rule that rules.check
// applied to its files: one line per rule, naming how many expressions its
// files lack, or the repositories where it reached no file, within the
// per-item word budget.

const ROOT = '/work/crumbkit'
const report = (output: object) => JSON.stringify({ schema: 'board/call-report/v2', data: { plugin: 'rules', output } })
const GATE = {
  rule: '/rules/deadband/one-signaller',
  kind: 'standing',
  requirement: 'Only the throttle module sends a signal.',
  each: false,
  files: 3,
  lacking: [],
  omitted: null,
  missing: [],
  unreadable: [],
}

const lines = (output: object) => {
  const checked = parseCheck(ROOT, 0, report({ measured: [], stated: [], ...output }), '')
  const text = checked === null ? '' : (contextText(checked) ?? '')
  return text.split('\n').filter(line => line.startsWith('- '))
}

test('a contains rule whose files hold every expression says so and names the files it read', () => {
  expect(lines({ contains: [GATE] })).toEqual([
    '- /rules/deadband/one-signaller: Only the throttle module sends a signal. (now every expression found in 3 files)',
  ])
})

test('a contains rule names how many expressions its files lack, those left out included', () => {
  const lacking = { ...GATE, lacking: [{ line: 1, files: [], repositories: [], omitted: null }], omitted: 2 }
  expect(lines({ contains: [lacking] })).toEqual([
    '- /rules/deadband/one-signaller: Only the throttle module sends a signal. (now 3 expressions lacking in 3 files)',
  ])
})

test('a contains rule that reached no file in a repository names how many repositories', () => {
  const missing = { ...GATE, files: 0, missing: ['/repos/deadband'] }
  expect(lines({ contains: [missing] })).toEqual([
    '- /rules/deadband/one-signaller: Only the throttle module sends a signal. (now missing in 1 repository)',
  ])
})

test('a contains rule that could not read a file counts it', () => {
  const unread = { ...GATE, unreadable: [{ file: '/work/crumbkit/a.rs', code: 'board::path::shadowed' }] }
  expect(lines({ contains: [unread] })).toEqual([
    '- /rules/deadband/one-signaller: Only the throttle module sends a signal. (now every expression found in 3 files, 1 unreadable)',
  ])
})

test('a contains rule line stays within the per-item budget whatever it found', () => {
  const lacking = { ...GATE, lacking: Array.from({ length: 20 }, (_, i) => ({ line: i + 1, files: [], repositories: [], omitted: null })), omitted: 4 }
  for (const line of lines({ contains: [GATE, lacking] })) {
    expect(words(line) <= PER_ITEM_WORDS).toBe(true)
  }
})
