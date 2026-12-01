import { beforeEach, describe, expect, it } from 'vitest'
import { CATALOG, SCENARIOS } from '../../dev/mockContent'
import { withFlowAndRoadmap, withQuiz } from '../../dev/mockFlow'
import type { Catalog, Demo, Scenario } from '../../api/types'
import { quizItems } from '../quiz'
import type { QuizState } from '../quiz'
import { beatsFor, closedGate, locate, nextBeat, previousBeat, questionBeats, stageView, visualPieces } from './beats'
import type { GateState } from './beats'
import { intentStore, onIntent, positionStore, sendIntent, stageActions } from './cursor'
import { openingQuestion, parseScreenKey, resolveScreen, screenKey } from './screen'
import { splitSentences } from './sentences'

const catalog: Catalog = withQuiz(withFlowAndRoadmap(structuredClone(CATALOG), () => true))
const QUIET: QuizState = { plan: [], answers: {}, opening: true, budget: 120, startedAt: null }
const gates = (quiz: QuizState = QUIET, demo: Demo | null = null): GateState => ({ quiz, demo })
const items = quizItems(catalog)
const ordinary = items.find((i) => i.stepId === null)!
const everyScenario = Object.values(SCENARIOS) as Scenario[]

describe('sentences', () => {
  it('splits a situation at its sentence ends and keeps a term whole', () => {
    expect(splitSentences('Elke avond stuurt de pakjesdienst de scans. Vandaag blijven ze uit. Er verschijnt geen fout.')).toEqual([
      'Elke avond stuurt de pakjesdienst de scans.',
      'Vandaag blijven ze uit.',
      'Er verschijnt geen fout.',
    ])
    expect(splitSentences('De [[nachtelijke load. Echt]] loopt. Daarna niets.')).toEqual(['De [[nachtelijke load. Echt]] loopt.', 'Daarna niets.'])
  })
  it('does not split at an abbreviation, an initial, a number or a small letter', () => {
    expect(splitSentences('Een tabel, bv. De orders, loopt vast.')).toEqual(['Een tabel, bv. De orders, loopt vast.'])
    expect(splitSentences('Versie 1.2 staat klaar. Dat is alles.')).toEqual(['Versie 1.2 staat klaar.', 'Dat is alles.'])
    expect(splitSentences('Wat nu? Niemand weet het!')).toEqual(['Wat nu?', 'Niemand weet het!'])
    expect(splitSentences('  ')).toEqual([])
    expect(splitSentences('Geen punt')).toEqual(['Geen punt'])
  })
  it('gives back every character of every situation of the catalog', () => {
    for (const i of items) {
      const parts = splitSentences(i.quiz.situation)
      expect(parts.length).toBeGreaterThan(0)
      expect(parts.join(' ')).toBe(i.quiz.situation.replace(/\s+/g, ' ').trim())
    }
  })
})

describe('screens', () => {
  it('a scenario that still has its question opens with that question, also for the audience screen', () => {
    const route = { name: 'scenario', id: ordinary.scenarioId, part: 'problem' } as const
    expect(openingQuestion(route, catalog, QUIET)?.key).toBe(ordinary.key)
    expect(resolveScreen(route, catalog, QUIET)).toEqual({ kind: 'question', id: ordinary.scenarioId, step: null })
    // not known yet without the catalog: part 1 must never flash ahead of its question
    expect(resolveScreen(route, null, QUIET)).toBeNull()
    const asked: QuizState = { ...QUIET, answers: { [ordinary.key]: { votes: [], revealed: true, skipped: false } } }
    expect(resolveScreen(route, catalog, asked)).toEqual({ kind: 'part', id: ordinary.scenarioId, part: 'problem', focus: null })
    expect(resolveScreen({ ...route, from: 'x' }, catalog, QUIET)).toEqual({ kind: 'part', id: ordinary.scenarioId, part: 'problem', focus: null })
    expect(resolveScreen(route, catalog, { ...QUIET, opening: false })?.kind).toBe('part')
  })
  it('two addresses of one page are one screen; the step of a link is only where to start', () => {
    const a = resolveScreen({ name: 'scenario', id: 'x', part: 'demo', step: 'two' }, catalog, QUIET)!
    const b = resolveScreen({ name: 'scenario', id: 'x', part: 'demo' }, catalog, QUIET)!
    expect(screenKey(a)).toBe(screenKey(b))
    expect(a).toMatchObject({ focus: 'two' })
    expect(resolveScreen({ name: 'unknown' }, catalog, QUIET)).toBeNull()
    expect(resolveScreen({ name: 'stage' }, catalog, QUIET)).toBeNull()
  })
  it('round-trips a screen through its key', () => {
    for (const s of [{ kind: 'home' }, { kind: 'quiz' }, { kind: 'roadmap' }, { kind: 'question', id: 'a', step: null }, { kind: 'question', id: 'a', step: 'b' }, { kind: 'part', id: 'a', part: 'code', focus: null }] as const) {
      expect(parseScreenKey(screenKey(s))).toEqual(s)
    }
    expect(parseScreenKey('')).toBeNull()
    expect(parseScreenKey('s:a/bogus')).toBeNull()
  })
})

describe('beats', () => {
  it('have unique ids on every screen of every scenario', () => {
    for (const s of everyScenario) {
      for (const part of ['problem', 'idea', 'code', 'demo'] as const) {
        const beats = beatsFor({ kind: 'part', id: s.id, part, focus: null }, catalog, s)
        expect(beats.length, `${s.id}/${part}`).toBeGreaterThan(0)
        expect(new Set(beats.map((b) => b.id)).size, `${s.id}/${part}`).toBe(beats.length)
        for (const b of beats) expect(b.label.trim(), `${s.id}/${part}/${b.id}`).not.toBe('')
      }
    }
    for (const i of items) {
      const beats = questionBeats(i)
      expect(new Set(beats.map((b) => b.id)).size).toBe(beats.length)
    }
    expect(beatsFor({ kind: 'home' }, catalog, null)).toEqual([])
    expect(beatsFor({ kind: 'roadmap' }, catalog, null).length).toBeGreaterThan(2)
  })
  it('never carry the text that is for the presenter only (story, demo intro, what a step says, technical names)', () => {
    for (const s of everyScenario) {
      const labels = (['problem', 'idea', 'code', 'demo'] as const).flatMap((part) => beatsFor({ kind: 'part', id: s.id, part, focus: null }, catalog, s)).map((b) => b.label).join('\n')
      // whole texts: a step's title may well open the same way as the intro, and the title is for the room
      expect(labels).not.toContain(s.problem.story.trim())
      expect(labels).not.toContain(s.demo.intro.trim())
      for (const st of s.demo.steps) if (st.say && st.say.trim() !== st.title.trim()) expect(labels).not.toContain(st.say.trim())
    }
  })
  it('a picture is built from as many pieces as the beats say', () => {
    for (const s of everyScenario) {
      for (const [part, visual] of [['problem', s.problem.visual], ['idea', s.idea.visual]] as const) {
        const beats = beatsFor({ kind: 'part', id: s.id, part, focus: null }, catalog, s)
        expect(beats.filter((b) => b.id.startsWith('visual:')).length).toBe(visualPieces(visual).length)
        expect(beats.some((b) => b.id === 'caption')).toBe(!!visual.caption?.trim())
      }
    }
  })
  it('the impacts, the feature and "Bij ons gebeurd" of a question stay closed until the reveal', () => {
    const beats = questionBeats(ordinary)
    const first = beats.findIndex((b) => b.id === 'impact:0')
    expect(beats.slice(0, first).every((b) => b.gates.length === 0)).toBe(true)
    expect(beats.slice(first).every((b) => closedGate(b, gates())?.kind === 'revealed')).toBe(true)
    // wherever the position is, the room sees nothing past the last choice
    expect(locate(beats, 'takeaway', gates())).toBe(first - 1)
    const revealed: QuizState = { ...QUIET, answers: { [ordinary.key]: { votes: [1, 2], revealed: true, skipped: false } } }
    expect(locate(beats, 'takeaway', gates(revealed))).toBe(beats.length - 1)
    // "Opnieuw vragen" forgets the answer: back to the choices
    expect(locate(beats, 'impact:1', gates())).toBe(first - 1)
    expect(locate(beats, null, gates())).toBe(-1)
    expect(locate(beats, 'no-such-beat', gates())).toBe(-1)
  })
  it('the evidence and the outcome of a demo step wait for the step', () => {
    const s = everyScenario.find((x) => x.demo.steps.some((st) => st.show.length > 0 && st.outcome))!
    const def = s.demo.steps.find((st) => st.show.length > 0 && st.outcome)!
    const beats = beatsFor({ kind: 'part', id: s.id, part: 'demo', focus: null }, catalog, s)
    const demo = (status: Demo['steps'][number]['status']): Demo => ({ scenario: s.id, status: 'ready', steps: s.demo.steps.map((st) => ({ id: st.id, status: st.id === def.id ? status : 'todo', actions: [], evidence: [] })) })
    const title = beats.findIndex((b) => b.id === `step:${def.id}`)
    expect(locate(beats, `step:${def.id}:outcome`, gates(QUIET, demo('todo')))).toBe(title)
    expect(beats[locate(beats, `step:${def.id}:outcome`, gates(QUIET, demo('running')))]!.id).toMatch(new RegExp(`^step:${def.id}:(ev|run)`))
    expect(beats[locate(beats, `step:${def.id}:outcome`, gates(QUIET, demo('done')))]!.id).toBe(`step:${def.id}:outcome`)
    // another scenario's demo opens nothing here
    expect(locate(beats, `step:${def.id}:outcome`, gates(QUIET, { ...demo('done'), scenario: 'other' }))).toBe(title)
    // "next" from the title waits for the step, it does not skip it
    const waiting = nextBeat(beats, title, gates(QUIET, demo('todo')))!
    expect(waiting.id).toBe(`step:${def.id}:run`)
    expect(closedGate(waiting, gates(QUIET, demo('todo')))?.kind).toBe('step')
  })
  it('next skips what waits for a question nobody asked; previous only lands on what may be shown', () => {
    const flow = catalog.groups.flatMap((g) => g.scenarios).find((x) => x.steps?.some((st) => st.quiz && st.reality))
    if (!flow) return
    const s = SCENARIOS[flow.id]!
    const beats = beatsFor({ kind: 'part', id: s.id, part: 'demo', focus: null }, catalog, s)
    const real = beats.find((b) => b.gates.some((g) => g.kind === 'asked'))
    if (!real) return
    const at = beats.indexOf(real) - 1
    const done: Demo = { scenario: s.id, status: 'ready', steps: s.demo.steps.map((st) => ({ id: st.id, status: 'done', actions: [], evidence: [] })) }
    expect(nextBeat(beats, at, gates(QUIET, done))?.id).not.toBe(real.id)
    expect(nextBeat(beats, at, gates({ ...QUIET, opening: false }, done))?.id).toBe(real.id)
    expect(previousBeat(beats, at + 2, gates(QUIET, done))?.id).not.toBe(real.id)
  })
  it('a view knows what is on the slide, what is newest and how far a picture is built', () => {
    const s = everyScenario[0]!
    const beats = beatsFor({ kind: 'part', id: s.id, part: 'problem', focus: null }, catalog, s)
    const second = beats.findIndex((b) => b.id === 'visual:1')
    const v = stageView(beats, second)
    expect(v.frame).toBe('picture')
    expect(v.has('headline')).toBe(true)
    expect(v.has('cost')).toBe(false)
    expect(v.now('visual:1')).toBe(true)
    expect(v.count('visual:')).toBe(2)
    // on the next slide the picture is behind us: passed, but not on screen
    const cost = stageView(beats, beats.findIndex((b) => b.id === 'cost'))
    expect(cost.has('headline')).toBe(false)
    expect(cost.passed('headline')).toBe(true)
    expect(stageView(beats, -1)).toMatchObject({ frame: null, current: null })
  })
})

describe('the shared position', () => {
  beforeEach(() => {
    localStorage.clear()
    positionStore.reset()
    intentStore.reset()
  })
  it('counts every change, so the audience window can say which one it drew', () => {
    stageActions.claim('me')
    const start = positionStore.read().seq
    stageActions.show('s:x/problem', null)
    stageActions.go('headline')
    stageActions.go('headline')
    expect(positionStore.read()).toMatchObject({ screen: 's:x/problem', beat: 'headline', writer: 'me', blank: false, seq: start + 2 })
    stageActions.blank(true)
    expect(positionStore.read().blank).toBe(true)
    stageActions.release()
    expect(positionStore.read().writer).toBeNull()
  })
  it('follows a change made in the other window', () => {
    let calls = 0
    const off = positionStore.subscribe(() => (calls += 1))
    localStorage.setItem(positionStore.key, JSON.stringify({ screen: 'quiz', beat: null, blank: false, seq: 9, writer: 'other' }))
    window.dispatchEvent(new StorageEvent('storage', { key: positionStore.key }))
    off()
    expect(calls).toBe(1)
    expect(positionStore.read()).toMatchObject({ screen: 'quiz', seq: 9, writer: 'other' })
  })
  it('survives nonsense in storage', () => {
    localStorage.setItem(positionStore.key, '{"screen": 5, "beat": [], "seq": "x"}')
    positionStore.reset()
    expect(positionStore.read()).toEqual({ screen: '', beat: null, blank: false, seq: 0, writer: null, bridge: null, topic: null, tech: false })
    localStorage.setItem(positionStore.key, 'not json')
    positionStore.reset()
    expect(positionStore.read().screen).toBe('')
  })
  it('passes a key pressed in the audience window to the window that drives, once', () => {
    const got: string[] = []
    const off = onIntent((w) => got.push(w))
    sendIntent('next')
    sendIntent('blank')
    // an old one (a window left open) is ignored
    sendIntent('prev', Date.now() - 60_000)
    off()
    sendIntent('next')
    expect(got).toEqual(['next', 'blank'])
  })
})
