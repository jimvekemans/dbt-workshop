import { afterEach, describe, expect, it } from 'vitest'
import { cleanup, screen, within } from '@testing-library/react'
import { DemoFrame } from './DemoFrame'
import { baseServer, mount } from '../../test/harness'
import { RECORDINGS, SCENARIOS } from '../../dev/mockContent'
import { inputsStore } from '../../lib/stage/cursor'
import { stageView, stepBeats } from '../../lib/stage/beats'
import type { Demo, DemoStep, EvidenceData, Scenario, ServerState } from '../../api/types'

const base = SCENARIOS['switchover-date']!
const [without, withDay] = base.demo.steps
const SAY = 'Say: this line is only for the presenter.'
const INTRO = 'Intro for the presenter only.'
const DETAILS = 'Traceback: secret technical details'

// three steps: one done (with its recorded picture), one running (a "Voor | Na" pair), one failed
const scenario: Scenario = {
  ...base,
  demo: {
    ...base.demo,
    intro: INTRO,
    steps: [
      { ...without!, say: SAY, status: 'today', feature: 'De feed', outcome: 'The last five days are still unreadable.', reality: 'Negen feeds hebben zo een dag.' },
      { ...withDay!, say: SAY, outcome: 'Everything is readable.' },
      { ...without!, id: 'third', title: 'The third step', say: SAY, show: [{ type: 'bars', title: 'Third' }], outcome: 'Never shown.' },
    ],
  },
}
const picture = RECORDINGS['switchover-date']!['without']!.frames.at(-1)!.evidence[0] as EvidenceData
const done: DemoStep = { id: 'without', status: 'done', actions: [{ label: 'Starting the nightly load', status: 'done', summary: 'It finished.', details: DETAILS }], evidence: [{ ...without!.show[0]!, data: picture }], outcome: 'The last five days are still unreadable.', outcome_kind: 'not_quite' }
const running: DemoStep = { id: 'with', status: 'running', actions: [{ label: 'Changing the run options', status: 'done', summary: 'Changed the run options in development.' }, { label: 'Starting the nightly load', status: 'running' }], evidence: [{ ...withDay!.show[0]!, data: picture }] }
const failed: DemoStep = { id: 'third', status: 'failed', summary: DETAILS, actions: [{ label: 'Starting the nightly load', status: 'failed', summary: DETAILS, details: DETAILS }], evidence: [] }
const demo = (steps: DemoStep[]): Demo => ({ scenario: scenario.id, status: 'running', steps })
const serverWith = (steps: DemoStep[]): ServerState => ({ ...baseServer, demo: demo(steps) })

const beats = scenario.demo.steps.flatMap((d, i) => stepBeats(scenario.id, d, i))
const showBeat = (id: string, steps: DemoStep[]) => {
  const at = beats.findIndex((b) => b.id === id)
  expect(at).toBeGreaterThanOrEqual(0)
  return mount(<DemoFrame scenario={scenario} view={stageView(beats, at)} server={serverWith(steps)} versionBaselines={{}} numberTrails={{}} />, null)
}
const pictures = (c: HTMLElement) => c.querySelectorAll('[data-frame="evidence"] section').length

afterEach(() => {
  cleanup()
  localStorage.clear()
})

describe('DemoFrame never shows what is for the presenter', () => {
  it('has no say, intro, details, buttons, inputs or "usually takes" on any beat', () => {
    for (const b of beats) {
      const { container, unmount } = showBeat(b.id, [done, running, failed])
      const text = container.textContent ?? ''
      expect(text, b.id).not.toContain('only for the presenter')
      expect(text, b.id).not.toContain(INTRO)
      expect(text, b.id).not.toContain('secret technical details')
      expect(text, b.id).not.toMatch(/Technische details|eestal ongeveer/)
      expect(container.querySelector('button, input, select, textarea'), b.id).toBeNull()
      unmount()
    }
  })
})

describe('DemoFrame step slide', () => {
  it('names the step and its feature before it runs', () => {
    showBeat('step:without', [])
    expect(screen.getByText('Stap 1 van 3')).toBeInTheDocument()
    expect(screen.getByRole('heading', { name: without!.title })).toBeInTheDocument()
    expect(screen.getByText('Vandaag al in gebruik')).toBeInTheDocument()
    expect(screen.getByText('De feed')).toBeInTheDocument()
    expect(screen.queryByText('Bezig')).toBeNull()
  })
  it('tells what is happening and the chosen values on the run beat, without the long summary of each action', () => {
    inputsStore.write({ key: 'switchover-date/with', values: { switch_day: '2026-11-11' } })
    showBeat('step:with:run', [done, running])
    expect(screen.getByText('Bezig')).toBeInTheDocument()
    expect(screen.getByText('Changing the run options')).toBeInTheDocument()
    // the room reads the name of each action; its summary stays on the presenter's page
    expect(screen.queryByText('Changed the run options in development.')).toBeNull()
    expect(screen.getByText(/woensdag 11 november 2026/)).toBeInTheDocument()
  })
  it('says "Klaar" for a finished step and leaves out values chosen for another step', () => {
    inputsStore.write({ key: 'switchover-date/other', values: { switch_day: '2026-11-11' } })
    showBeat('step:without:run', [done])
    expect(screen.getByText('Klaar')).toBeInTheDocument()
    expect(screen.queryByText(/november/)).toBeNull()
  })
})

describe('DemoFrame evidence slides', () => {
  it('draws exactly one picture for an item without before_of', () => {
    const { container } = showBeat('step:without:ev:0', [done])
    expect(pictures(container)).toBe(1)
    expect(screen.queryByText('Voor')).toBeNull()
  })
  it('draws only "Voor" on the before beat', () => {
    const { container } = showBeat('step:with:ev:0:before', [done, running])
    expect(pictures(container)).toBe(1)
    expect(screen.getByText('Voor')).toBeInTheDocument()
    expect(screen.queryByText('Na')).toBeNull()
  })
  it('draws the pair "Voor | Na" on the item beat', () => {
    const { container } = showBeat('step:with:ev:0', [done, running])
    expect(pictures(container)).toBe(2)
    const frame = container.querySelector<HTMLElement>('[data-frame="evidence"]')!
    expect(within(frame).getByText('Voor')).toBeInTheDocument()
    expect(within(frame).getByText('Na')).toBeInTheDocument()
  })
})

describe('DemoFrame end slide', () => {
  it('shows the outcome first, "Net niet" for a not-quite step, then what happened at the client', () => {
    showBeat('step:without:outcome', [done])
    expect(screen.getByText('Net niet')).toBeInTheDocument()
    expect(screen.getByText('The last five days are still unreadable.')).toBeInTheDocument()
    expect(screen.queryByText('Bij ons gebeurd')).toBeNull()
    cleanup()
    showBeat('step:without:reality', [done])
    expect(screen.getByRole('complementary', { name: 'Bij ons gebeurd' })).toHaveTextContent('Negen feeds')
  })
  it('a good outcome is "Wat er net gebeurde", and it is on no other slide', () => {
    showBeat('step:with:outcome', [done, { ...running, status: 'done', outcome: 'Everything is readable now.' }])
    expect(screen.getByText('Wat er net gebeurde')).toBeInTheDocument()
    cleanup()
    const { container } = showBeat('step:with:ev:0', [done, { ...running, status: 'done', outcome: 'Everything is readable now.' }])
    expect(container.textContent).not.toContain('Everything is readable')
  })
})

describe('DemoFrame when the step failed', () => {
  it('shows a calm sentence on every beat of the step, never the details', () => {
    for (const id of ['step:third', 'step:third:run', 'step:third:ev:0', 'step:third:outcome']) {
      const { container, unmount } = showBeat(id, [done, running, failed])
      expect(screen.getByText('Deze stap is mislukt'), id).toBeInTheDocument()
      expect(screen.getByRole('heading', { name: 'The third step' })).toBeInTheDocument()
      expect(container.textContent, id).not.toContain('secret technical details')
      expect(pictures(container), id).toBe(0)
      unmount()
    }
  })
  it('a stopped step says "Gestopt"', () => {
    showBeat('step:third:run', [done, running, { ...failed, status: 'stopped' }])
    expect(screen.getByText('Gestopt')).toBeInTheDocument()
  })
})

