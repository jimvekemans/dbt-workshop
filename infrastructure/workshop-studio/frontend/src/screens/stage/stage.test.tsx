import { beforeEach, describe, expect, it } from 'vitest'
import { act, fireEvent, screen, waitFor } from '@testing-library/react'
import { App } from '../../App'
import { Stage } from './Stage'
import { mount, baseServer } from '../../test/harness'
import { CATALOG, SCENARIOS } from '../../dev/mockContent'
import type { Demo } from '../../api/types'
import { withFlowAndRoadmap, withQuiz } from '../../dev/mockFlow'
import { quizActions, readQuiz } from '../../lib/quiz'
import { ALIVE_KEY, aliveStore, intentStore, positionStore, stageActions, tabId, writeAlive } from '../../lib/stage/cursor'

const full = withQuiz(withFlowAndRoadmap(CATALOG, () => true))
const Q = 'skip-one-table'
const FEATURE_TONE = 'Loopt goed'

/** What the presenter's window would write: the audience window only follows. */
const go = (beat: string | null) => act(async () => stageActions.go(beat))
const stage = () => document.querySelector('main')!
const text = () => stage().textContent ?? ''
/** Drawn, and not kept out of sight to hold its place. */
const visible = (el: Element | null) => !!el && !el.closest('[class*="hidden"]')

beforeEach(() => {
  localStorage.clear()
  positionStore.reset()
  aliveStore.reset()
  intentStore.reset()
  window.location.hash = ''
})

describe('the audience screen: a question, one beat at a time', () => {
  it('starts with a neutral title and builds the situation sentence by sentence', async () => {
    stageActions.show(`q:${Q}`, null)
    mount(<Stage />, baseServer, full)
    expect(await screen.findByRole('heading', { level: 1, name: 'Vraag aan de zaal' })).toBeInTheDocument()
    expect(text()).not.toContain('Het is nacht.')

    await go('sit:0')
    expect(text()).toContain('Het is nacht.')
    expect(text()).not.toContain('Morgenvroeg opent het management')
    expect(text()).not.toContain('Wat doe je vannacht met de load?')

    await go('sit:2')
    expect(text()).toContain('Morgenvroeg opent het management zijn rapport.')
    expect(text()).not.toContain('Wat doe je vannacht met de load?')
  })

  it('shows the choices one by one, and nothing of the answer before the reveal', async () => {
    stageActions.show(`q:${Q}`, 'opt:0')
    mount(<Stage />, baseServer, full)
    await screen.findByRole('heading', { level: 1, name: 'Wat doe je vannacht met de load?' })
    expect(visible(screen.getByText('Alles laten wachten tot de feed hersteld is'))).toBe(true)
    // the later choices keep their place, out of sight
    expect(visible(screen.getByText('De check uitzetten en alles laten doorlopen'))).toBe(false)
    expect(text()).not.toContain('Geen enkel fout cijfer')
    expect(text()).not.toContain(FEATURE_TONE)
    expect(text()).not.toContain('Bij ons gebeurd')

    // the position may point past the reveal: while the answer is not revealed, the room stays at the last choice
    await go('takeaway')
    expect(stage().getAttribute('data-stage-beat')).toBe('opt:2')
    expect(visible(screen.getByText('De check uitzetten en alles laten doorlopen'))).toBe(true)
    expect(text()).not.toContain('Sla het kapotte deel over, niet de hele nacht.')
    expect(text()).not.toContain(FEATURE_TONE)
  })

  it('reveals the impacts one by one, then the choice of the platform, then what happened and the takeaway', async () => {
    stageActions.show(`q:${Q}`, 'impact:0')
    quizActions.vote(Q, 2, 1, 3)
    quizActions.reveal(Q)
    mount(<Stage />, baseServer, full)
    await screen.findByText(/Geen enkel fout cijfer/)
    expect(text()).not.toContain('Niemand weet nog welke cijfers')
    expect(text()).not.toContain(FEATURE_TONE)

    await go('impact:2')
    expect(text()).toContain('Niemand weet nog welke cijfers')
    expect(text()).toContain(FEATURE_TONE)
    // a term is a plain word for the room, never a button
    expect(text()).toContain('zonder nieuwe release.')
    expect(stage().querySelector('button')).toBeNull()
    expect(text()).not.toContain('Bij ons gebeurd')

    await go('reality')
    expect(text()).toContain('Bij ons gebeurd')
    expect(text()).not.toContain('Sla het kapotte deel over, niet de hele nacht.')
    await go('takeaway')
    expect(text()).toContain('Sla het kapotte deel over, niet de hele nacht.')
    expect(text()).toContain('De zaal koos')

    // "Opnieuw vragen" in the presenter's window: the impacts are gone for the room too
    await act(async () => quizActions.again(Q))
    expect(stage().getAttribute('data-stage-beat')).toBe('opt:2')
    expect(text()).not.toContain('Geen enkel fout cijfer')
  })

  it('never shows the presenter\'s chrome, and blanks on request', async () => {
    stageActions.show(`q:${Q}`, 'question')
    mount(<Stage />, baseServer, full)
    await screen.findByRole('heading', { level: 1, name: 'Wat doe je vannacht met de load?' })
    for (const words of ['Voor de presentator', 'Overslaan', 'Toon de impact', 'Alle vragen', 'Workshop Studio', 'Publieksscherm volgt']) expect(text()).not.toContain(words)
    expect(document.querySelector('[data-stage-blank]')).toBeNull()
    await act(async () => stageActions.blank(true))
    expect(document.querySelector('[data-stage-blank]')).not.toBeNull()
  })

  it('follows the other window, says it is there, and passes a key on instead of moving itself', async () => {
    mount(<Stage />, baseServer, full)
    await screen.findByRole('heading', { level: 1 })
    expect(JSON.parse(localStorage.getItem(ALIVE_KEY) ?? '{}')).toMatchObject({ connected: true })
    await act(async () => {
      localStorage.setItem(positionStore.key, JSON.stringify({ screen: `q:${Q}`, beat: 'sit:0', blank: false, seq: 5, writer: 'presenter' }))
      window.dispatchEvent(new StorageEvent('storage', { key: positionStore.key }))
    })
    expect(text()).toContain('Het is nacht.')
    await waitFor(() => expect(JSON.parse(localStorage.getItem(ALIVE_KEY) ?? '{}').seq).toBe(5))

    fireEvent.keyDown(window, { key: 'PageDown' })
    expect(intentStore.read()?.do).toBe('next')
    expect(positionStore.read().beat).toBe('sit:0')
  })

  it('part 1 never shows the story, and the title slide waits for the first press', async () => {
    stageActions.show('s:late-delivery/problem', null)
    mount(<Stage />, baseServer, full)
    await screen.findByText(/Wat loopt er mis/)
    expect(text()).not.toContain('Wat het kost')
    await go('cost')
    await waitFor(() => expect(text()).toContain('Wat het kost'))
  })
})

describe('the presenter\'s window while it drives the audience screen', () => {
  const open = async (hash: string) => {
    window.location.hash = hash
    stageActions.claim(tabId())
    writeAlive(0, true)
    const view = mount(<App />, baseServer, full)
    await screen.findByText('Publieksscherm volgt')
    return view
  }
  const key = (k: string, init: KeyboardEventInit = {}) => fireEvent.keyDown(document.body, { key: k, ...init })

  it('is as before while presenter mode is off: no dock, the arrows change the part', async () => {
    window.location.hash = '#/s/late-delivery/idea'
    mount(<App />, baseServer, full)
    await screen.findByRole('heading', { level: 1 })
    expect(document.querySelector('[data-stage-dock]')).toBeNull()
    expect(document.querySelector('[data-stage-mark]')).toBeNull()
    key('ArrowRight')
    expect(window.location.hash).toBe('#/s/late-delivery/code')
    key('PageDown')
    expect(positionStore.read().beat).toBeNull()
  })

  it('moves the room one beat per press, with the clicker keys, the arrows and Space', async () => {
    await open(`#/quiz/${Q}`)
    await waitFor(() => expect(positionStore.read().screen).toBe(`q:${Q}`))
    expect(document.querySelector('[data-stage-now]')?.textContent).toBe('De titel van deze pagina')
    key('PageDown')
    expect(positionStore.read().beat).toBe('sit:0')
    key('ArrowRight')
    expect(positionStore.read().beat).toBe('sit:1')
    key(' ')
    expect(positionStore.read().beat).toBe('sit:2')
    key('PageUp')
    expect(positionStore.read().beat).toBe('sit:1')
    key('ArrowLeft')
    expect(positionStore.read().beat).toBe('sit:0')
    await waitFor(() => expect(document.querySelector('[data-stage-now]')?.textContent).toBe('De situatie, zin 1 van 3'))
    expect(document.querySelector('[data-stage-next]')?.textContent).toBe('De situatie, zin 2 van 3')
    key('.')
    expect(positionStore.read().blank).toBe(true)
  })

  it('Space on a button presses the button and leaves the room where it is; the hands and Enter keep their keys', async () => {
    await open(`#/quiz/${Q}`)
    await waitFor(() => expect(positionStore.read().screen).toBe(`q:${Q}`))
    const choice = await screen.findByRole('button', { name: /Keuze A/ })
    fireEvent.keyDown(choice, { key: ' ' })
    expect(positionStore.read().beat).toBeNull()
    key('a')
    key('c')
    key('c')
    expect(readQuiz().answers[Q]?.votes).toEqual([1, 0, 2])
    expect(positionStore.read().beat).toBeNull()

    // Enter reveals on the page: the room gets the first impact, not all of them
    key('Enter')
    expect(readQuiz().answers[Q]?.revealed).toBe(true)
    await waitFor(() => expect(positionStore.read().beat).toBe('impact:0'))
  })

  it('next at the last choice reveals, and next at the end of the question goes on to the scenario', async () => {
    await open(`#/quiz/${Q}`)
    await waitFor(() => expect(positionStore.read().screen).toBe(`q:${Q}`))
    await act(async () => stageActions.go('opt:2'))
    key('PageDown')
    expect(readQuiz().answers[Q]?.revealed).toBe(true)
    expect(positionStore.read().beat).toBe('impact:0')
    await act(async () => stageActions.go('takeaway'))
    key('PageDown')
    expect(window.location.hash).toBe(`#/s/${Q}/problem`)
    await waitFor(() => expect(positionStore.read()).toMatchObject({ screen: `s:${Q}/problem`, beat: null }))
  })

  it('in a scenario the arrows move the room and Shift + arrow changes the part', async () => {
    await open('#/s/late-delivery/idea')
    await waitFor(() => expect(positionStore.read().screen).toBe('s:late-delivery/idea'))
    await screen.findByRole('heading', { level: 2 })
    key('ArrowRight')
    await waitFor(() => expect(positionStore.read().beat).toBe('headline'))
    expect(window.location.hash).toBe('#/s/late-delivery/idea')
    key('ArrowRight', { shiftKey: true })
    expect(window.location.hash).toBe('#/s/late-delivery/code')
  })

  it('a click on a block\'s tag puts that block on the audience screen; Stoppen hands the screen back', async () => {
    await open('#/s/late-delivery/problem?from=x')
    await waitFor(() => expect(positionStore.read().screen).toBe('s:late-delivery/problem'))
    const tag = await waitFor(() => {
      const el = document.querySelector('[data-beat-block="cost"] [data-stage-mark]')
      expect(el).not.toBeNull()
      return el as HTMLElement
    })
    expect(tag.textContent).toContain('Nog niet getoond')
    fireEvent.click(tag)
    expect(positionStore.read().beat).toBe('cost')
    await waitFor(() => expect(document.querySelector('[data-beat-block="cost"]')?.getAttribute('data-beat-state')).toBe('live'))
    fireEvent.click(screen.getByRole('button', { name: 'Stoppen' }))
    expect(positionStore.read().writer).toBeNull()
    await waitFor(() => expect(document.querySelector('[data-stage-dock]')).toBeNull())
  })

  it('in a demo, next sets the demo up, starts the step the room waits on, and only waits while something runs', async () => {
    const id = 'late-delivery'
    const steps = SCENARIOS[id]!.demo.steps
    const first = steps[0]!
    const demo = (status: Demo['steps'][number]['status']): Demo => ({ scenario: id, status: 'ready', steps: steps.map((s) => ({ id: s.id, status: s.id === first.id ? status : 'todo', actions: [], evidence: [] })) })
    const next = () => document.querySelector('[data-stage-next]')?.textContent
    const view = await open(`#/s/${id}/demo`)
    await waitFor(() => expect(positionStore.read().screen).toBe(`s:${id}/demo`))
    await act(async () => stageActions.go(`step:${first.id}`))

    // not set up yet: the press sets the demo up, the room keeps the step's title
    await waitFor(() => expect(next()).toBe('Demo klaarzetten'))
    expect(screen.getByRole('button', { name: 'Volgende' })).not.toHaveAttribute('aria-disabled', 'true')
    key('PageDown')
    expect(view.backend.prepare).toHaveBeenCalledWith(id)
    expect(positionStore.read().beat).toBe(`step:${first.id}`)
    await act(async () => undefined)   // the stub's reply to the press lands first
    await view.push({ ...baseServer, job: { kind: 'prepare', scenario: id, step: null, label: 'Klaarzetten', started: 1, cancellable: true } })
    await waitFor(() => expect(next()).toBe('De demo wordt klaargezet.'))
    key('PageDown')
    expect(view.backend.prepare).toHaveBeenCalledTimes(1)

    // set up: the press starts the step with the values on the page, exactly like its button
    await view.push({ ...baseServer, demo: demo('todo') })
    await waitFor(() => expect(next()).toMatch(/^Starten: /))
    key('PageDown')
    expect(view.backend.runStep).toHaveBeenCalledWith(id, first.id, expect.any(Object))
    await act(async () => undefined)

    // while it runs, next waits; the room is taken to the running step
    await view.push({ ...baseServer, job: { kind: 'step', scenario: id, step: first.id, label: first.title, started: 2, cancellable: true }, demo: demo('running') })
    await waitFor(() => expect(positionStore.read().beat).toBe(`step:${first.id}:run`))
    if (first.show.length === 0) await waitFor(() => expect(next()).toBe('Wacht tot de stap klaar is.'))
    expect(view.backend.runStep).toHaveBeenCalledTimes(1)
  })

  it('opens with the question of a scenario, never with its part 1', async () => {
    await open('#/s/late-delivery/problem')
    await waitFor(() => expect(window.location.hash).toBe('#/quiz/late-delivery'))
    expect(positionStore.read().screen).toBe('q:late-delivery')
  })
})
