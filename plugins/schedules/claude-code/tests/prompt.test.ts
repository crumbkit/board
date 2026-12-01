import { expect, test } from 'claude-code/testing'

import { firedRun, firedTask, newToken, taskPrompt } from '../hooks/prompt'

const TOKEN = '0123456789abcdef'

// These prove what a mirrored task tells the session it starts, and how the
// mod finds the schedule and run token a fired prompt names.

test('a prompt action follows the schedule line verbatim', () => {
  expect(taskPrompt('/schedules/sweep', { kind: 'prompt', prompt: 'Run the weekly sweep.\n\nThen report.' }, 'board --personal', TOKEN)).toBe(
    `Board schedule: /schedules/sweep run ${TOKEN}\n\n` + 'Run the weekly sweep.\n\nThen report.',
  )
})

test('a task action tells the session to file the task with board tasks add, with its title and text', () => {
  expect(taskPrompt('/schedules/bins', { kind: 'task', title: 'Put the bins out', text: 'Green bin this week.' }, 'board -C /boards/home', TOKEN)).toBe(
    `Board schedule: /schedules/bins run ${TOKEN}\n\n` +
      'File one task with `board -C /boards/home tasks add`, giving it this title and text, then stop.\n\n' +
      'Title: Put the bins out\n\nText:\nGreen bin this week.',
  )
  expect(taskPrompt('/schedules/bins', { kind: 'task', title: 'Put the bins out' }, 'board --personal', TOKEN)).toBe(
    `Board schedule: /schedules/bins run ${TOKEN}\n\n` + 'File one task with `board --personal tasks add`, giving it this title, then stop.\n\nTitle: Put the bins out',
  )
})

test('a call action tells the session to run board call with its input on stdin', () => {
  expect(taskPrompt('/schedules/stale', { kind: 'call', call: 'plans.stale', input: { days: 7 } }, 'board --personal', TOKEN)).toBe(
    `Board schedule: /schedules/stale run ${TOKEN}\n\n` + 'Run `board --personal call plans.stale` with this JSON on stdin, then stop:\n\n{"days":7}',
  )
  expect(taskPrompt('/schedules/stale', { kind: 'call', call: 'plans.stale' }, 'board --personal', TOKEN)).toBe(
    `Board schedule: /schedules/stale run ${TOKEN}\n\n` + 'Run `board --personal call plans.stale`, then stop.',
  )
})

test('a fired prompt names its schedule and run token on its first line, or on a later line when the app wraps the stored prompt', () => {
  expect(firedRun(`Board schedule: /schedules/sweep run ${TOKEN}\n\nRun the weekly sweep.`)).toEqual({ schedule: '/schedules/sweep', token: TOKEN })
  expect(firedRun(`This is an automated run of a scheduled task.\n\nBoard schedule: /schedules/sweep run ${TOKEN}\n\nRun it.`)).toEqual({
    schedule: '/schedules/sweep',
    token: TOKEN,
  })
  expect(firedRun(`<scheduled-task name="board-sweep">\nBoard schedule: /schedules/sweep run ${TOKEN}\n</scheduled-task>`)).toEqual({
    schedule: '/schedules/sweep',
    token: TOKEN,
  })
})

test('a prompt with the schedule line but no run token, or only the scheduled-task tag, names no run', () => {
  expect(firedRun('Board schedule: /schedules/sweep\n\nRun the weekly sweep.')).toBeUndefined()
  expect(firedRun('Board schedule: /schedules/sweep run \n\nRun it.')).toBeUndefined()
  expect(firedRun('<scheduled-task name="board-sweep" file="/x/SKILL.md">\nRun the skill.\n</scheduled-task>')).toBeUndefined()
})

test('a prompt that names no schedule, or names one inside a sentence, names no run', () => {
  expect(firedRun('Run the weekly sweep.')).toBeUndefined()
  expect(firedRun(`Why did Board schedule: /schedules/sweep run ${TOKEN} not run?`)).toBeUndefined()
  expect(firedRun(`Board schedule: /tasks/sweep run ${TOKEN}`)).toBeUndefined()
})

test('a run token is sixteen hex digits and differs each time', () => {
  const [one, two] = [newToken(), newToken()]
  expect(one).toMatch(/^[0-9a-f]{16}$/)
  expect(two).not.toBe(one)
})

test('a fired prompt names its task by the app tag it opens with, and one without the tag or a run line names none', () => {
  const body = `Board schedule: /schedules/sweep run ${TOKEN}\n\nRun the weekly sweep.`
  const tag = '<scheduled-task name="board-sweep-2" file="/home/me/.claude/scheduled-tasks/board-sweep-2/SKILL.md">'
  expect(firedTask(`${tag}\nThe user is not present.\n\n${body}\n</scheduled-task>`)).toEqual({ id: 'board-sweep-2', schedule: '/schedules/sweep', token: TOKEN })
  expect(firedTask(body)).toBeUndefined()
  expect(firedTask(`${tag}\nRun the weekly sweep.\n</scheduled-task>`)).toBeUndefined()
  expect(firedTask(`Please look at this:\n${tag}\n${body}\n</scheduled-task>`)).toBeUndefined()
})
