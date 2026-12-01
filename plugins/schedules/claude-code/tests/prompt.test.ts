import { expect, test } from 'claude-code/testing'

import { scheduleOf, taskPrompt } from '../hooks/prompt'

// These prove what a mirrored task tells the session it starts, and how the
// mod finds the schedule a fired prompt names.

test('a prompt action follows the schedule line verbatim', () => {
  expect(taskPrompt('/schedules/sweep', { kind: 'prompt', prompt: 'Run the weekly sweep.\n\nThen report.' }, 'board --personal')).toBe(
    'Board schedule: /schedules/sweep\n\nRun the weekly sweep.\n\nThen report.',
  )
})

test('a task action tells the session to file the task with board tasks add, with its title and text', () => {
  expect(taskPrompt('/schedules/bins', { kind: 'task', title: 'Put the bins out', text: 'Green bin this week.' }, 'board -C /boards/home')).toBe(
    'Board schedule: /schedules/bins\n\n' +
      'File one task with `board -C /boards/home tasks add`, giving it this title and text, then stop.\n\n' +
      'Title: Put the bins out\n\nText:\nGreen bin this week.',
  )
  expect(taskPrompt('/schedules/bins', { kind: 'task', title: 'Put the bins out' }, 'board --personal')).toBe(
    'Board schedule: /schedules/bins\n\nFile one task with `board --personal tasks add`, giving it this title, then stop.\n\nTitle: Put the bins out',
  )
})

test('a call action tells the session to run board call with its input on stdin', () => {
  expect(taskPrompt('/schedules/stale', { kind: 'call', call: 'plans.stale', input: { days: 7 } }, 'board --personal')).toBe(
    'Board schedule: /schedules/stale\n\nRun `board --personal call plans.stale` with this JSON on stdin, then stop:\n\n{"days":7}',
  )
  expect(taskPrompt('/schedules/stale', { kind: 'call', call: 'plans.stale' }, 'board --personal')).toBe(
    'Board schedule: /schedules/stale\n\nRun `board --personal call plans.stale`, then stop.',
  )
})

test('a fired prompt names its schedule on its first line, or on a later line when the app wraps the stored prompt', () => {
  expect(scheduleOf('Board schedule: /schedules/sweep\n\nRun the weekly sweep.')).toBe('/schedules/sweep')
  expect(scheduleOf('This is an automated run of a scheduled task.\n\nBoard schedule: /schedules/sweep\n\nRun it.')).toBe('/schedules/sweep')
})

test('a fired prompt that names a board- task in its scheduled-task tag names that schedule', () => {
  expect(scheduleOf('<scheduled-task name="board-sweep" file="/x/SKILL.md">\nRun the skill.\n</scheduled-task>')).toBe('/schedules/sweep')
})

test('a prompt that names no schedule, or names one inside a sentence, names none', () => {
  expect(scheduleOf('Run the weekly sweep.')).toBeUndefined()
  expect(scheduleOf('Why did Board schedule: /schedules/sweep not run?')).toBeUndefined()
  expect(scheduleOf('<scheduled-task name="daily-standup">')).toBeUndefined()
  expect(scheduleOf('Board schedule: /tasks/sweep')).toBeUndefined()
})
