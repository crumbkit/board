import { expect, test } from 'claude-code/testing'

import { contextText } from '../hooks/pinned'
import type { Order } from '../types'
import { ITEMS, measure, overBudget, words } from './context-budget'

// These hold the pinned orders block to lint.toml's [mod_context] budget,
// measured on five orders as long as the ones an owner pins and one order
// left out.

const BOARD = 'the personal board'
const order = (name: string, text: string): Order => ({
  path: `/orders/${name}`,
  signer: 'owner',
  order: text,
  expires: '2027-01-31',
  context: `/orders/${name}.md`,
  context_text: 'Why the owner asked for it, which the block leaves out.',
})
const ORDERS = [
  order(
    'evals',
    'When you test something, such as whether to adopt a library or how well an agent performs, follow the evals ' +
      'skill before you start and again when you conclude.',
  ),
  order(
    'heavy-jobs',
    'When you run a build, test suite or other heavy job on one of the owner\'s machines, in any repository, start ' +
      'it with `deadband run --label <label> -- <command>` on the machine you are on. When deadband holds a job, ' +
      'wait for it, or push and let CI test.',
  ),
  order('rules', 'When you land work in a repository, delete the obligation it discharges or record the one it leaves owed.'),
  order(
    'plans',
    'When you plan work with the owner, record the plan in the personal board and rewrite the record each time ' +
      'the plan changes, so that a later session can carry on from the board alone.',
  ),
  order('reviews', 'Before you merge a change to how Board signs, have two reviewers who did not write it approve it.'),
]

// An order pinned orders left out, which the block names in its own section.
const LEFT_OUT = [
  { path: '/orders/old-reviews', code: 'attention::order::expired', message: 'the order expired on 2026-10-01' },
]

test('the block for five pinned orders keeps its fixed text and each order within the mod_context budget', () => {
  expect(ORDERS.length).toBe(ITEMS)
  const block = (items: number[]) =>
    contextText({ kind: 'read', board: BOARD, orders: items.flatMap(index => ORDERS[index] ?? []), leftOut: LEFT_OUT })
  expect(overBudget(measure(block))).toBeNull()
})

test('the block that says the read failed keeps within the fixed budget', () => {
  const failed = contextText({
    kind: 'failed',
    board: BOARD,
    code: 'attention::signers::missing',
    message: 'there is no allowed_signers file, so no order can be verified',
  })
  expect(overBudget({ fixed: words(failed), items: [] })).toBeNull()
})
