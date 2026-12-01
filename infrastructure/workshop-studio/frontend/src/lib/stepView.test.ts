import { describe, expect, it } from 'vitest'
import { actionSummary, stepView } from './stepView'
import type { DemoStep, StepDef } from '../api/types'

const def: StepDef = { id: 's', title: 'T', button: 'Go', inputs: [], show: [{ type: 'bars' }], outcome: 'From the file.' }
const state = (over: Partial<DemoStep>): DemoStep => ({ id: 's', status: 'todo', actions: [], evidence: [], ...over })

describe('stepView', () => {
  it('a step that was not started is todo, shows the planned items and its own outcome', () => {
    const v = stepView(def, null)
    expect(v).toMatchObject({ status: 'todo', running: false, done: false, failed: false, stopped: false, notQuite: false, outcomeText: 'From the file.' })
    expect(v.evidence).toBe(def.show)
  })
  it('prefers the live items and the live outcome', () => {
    const live = [{ type: 'bars' as const, data: null }]
    const v = stepView(def, state({ status: 'done', evidence: live, outcome: 'Live.' }))
    expect(v.done).toBe(true)
    expect(v.evidence).toBe(live)
    expect(v.outcomeText).toBe('Live.')
  })
  it('only a finished step can be "not quite"', () => {
    expect(stepView(def, state({ status: 'done', outcome_kind: 'not_quite' })).notQuite).toBe(true)
    expect(stepView(def, state({ status: 'running', outcome_kind: 'not_quite' })).notQuite).toBe(false)
  })
  it('finds the action that failed', () => {
    const v = stepView(def, state({ status: 'failed', actions: [{ label: 'a', status: 'done' }, { label: 'b', status: 'failed' }] }))
    expect(v.failed).toBe(true)
    expect(v.failedAction?.label).toBe('b')
  })
  it('a summary that repeats the label is left out', () => {
    expect(actionSummary({ label: 'Load.', status: 'done', summary: 'Load' })).toBeNull()
    expect(actionSummary({ label: 'Load', status: 'done', summary: 'It finished.' })).toBe('It finished.')
    expect(actionSummary({ label: 'Load', status: 'done' })).toBeNull()
  })
})
