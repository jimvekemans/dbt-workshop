import { createContext, useCallback, useContext, useEffect, useMemo, useRef } from 'react'
import type { Route } from '../router'
import { PARTS, navigate, partTitle } from '../router'
import { useStudio } from '../studio'
import { itemKey, proofHref, quizActions, quizItems, useQuiz } from '../quiz'
import { beatsFor, closedGate, locate, nextBeat, previousBeat } from './beats'
import type { Beat, GateState } from './beats'
import { mirrorStore, onIntent, positionStore, stageActions, tabId, useStageAlive, useStagePosition } from './cursor'
import type { StageAlive } from './cursor'
import { resolveScreen, screenKey } from './screen'
import { afterChapter, afterIntro, afterScenario } from '../story'
import type { Onward } from '../story'
import type { Screen } from './screen'
import { demoControl } from './demoControl'
import { demoFor, demoIsOpen, findCatalogScenario, stepBlockedReason, stepState } from '../store'
import { plainText } from '../glossary'

/** What "next" does when the room waits on a demo step. */
type DemoMove = { kind: 'prepare'; scenario: string } | { kind: 'run'; scenario: string; step: string }

/** Where a block of the presenter's page stands for the room: on screen now, shown earlier, or still to come. */
export type BlockState = 'live' | 'shown' | 'later'

/**
 * The presenter's side of the audience screen: this window says which screen and which beat the room sees. Off (and
 * invisible) until the presenter opens the audience screen from the top bar; then one tab drives, the one that asked.
 */
export interface StageDriver {
  /** This window drives the audience screen. */
  on: boolean
  /** The audience window is open and following; null when it is not. */
  alive: StageAlive | null
  screen: Screen | null
  beats: Beat[]
  /** The place of the beat on screen; -1 for the neutral title of the page. */
  at: number
  current: Beat | null
  /** What a press on "next" shows, or null at the end of the page. */
  upcoming: Beat | null
  /** Why "next" waits (a demo step is still running, or cannot start yet), in the presenter's words. */
  waits: string | null
  /** What "next" starts when the room waits on a demo step: setting the demo up, or the step itself (in words). */
  starts: string | null
  /** Where "next" goes at the end of the page, in words; null when it goes nowhere. */
  onward: string | null
  blank: boolean
  /** The audience screen shows that the talk is left for a side trip, or taken up again. */
  bridge: 'leave' | 'return' | null
  next: () => void
  prev: () => void
  toggleBlank: () => void
  /** Open the audience window and drive it from this tab. */
  start: () => void
  stop: () => void
  blockState: (block: string) => BlockState | null
  /** Put a block of this page on the audience screen, as far as it may be shown. */
  showBlock: (block: string) => void
}

const noop = () => undefined
export const STAGE_OFF: StageDriver = {
  on: false, alive: null, screen: null, beats: [], at: -1, current: null, upcoming: null, waits: null, starts: null, onward: null, blank: false, bridge: null,
  next: noop, prev: noop, toggleBlank: noop, start: noop, stop: noop, blockState: () => null, showBlock: noop,
}

export const StageDriverContext = createContext<StageDriver>(STAGE_OFF)
export const useStageDriver = (): StageDriver => useContext(StageDriverContext)

/** The address of the audience window: this page with `#/stage` (the `?mock` of a dev build stays). */
export function stageUrl(): string {
  return `${window.location.pathname}${window.location.search}#/stage`
}

export function useStageDriverState(route: Route): StageDriver {
  const { catalog, server, scenarios, versionBaselines, numberTrails } = useStudio()
  const quiz = useQuiz()
  const pos = useStagePosition()
  const alive = useStageAlive()
  const me = tabId()
  const on = pos.writer === me

  const screen = useMemo(() => resolveScreen(route, catalog, quiz), [route, catalog, quiz])
  const key = screen ? screenKey(screen) : null
  const scenario = screen?.kind === 'part' ? (scenarios[screen.id] ?? null) : null
  // the key says everything about the screen that the beats depend on
  // eslint-disable-next-line react-hooks/exhaustive-deps
  const beats = useMemo(() => beatsFor(screen, catalog, scenario), [key, catalog, scenario])
  const gates: GateState = useMemo(() => ({ quiz, demo: server?.demo ?? null }), [quiz, server])
  const mine = on && key !== null && pos.screen === key
  const at = mine ? locate(beats, pos.beat, gates) : -1
  const current = at >= 0 ? (beats[at] ?? null) : null
  const upcoming = mine ? nextBeat(beats, at, gates) : null
  const item = screen?.kind === 'question' ? (quizItems(catalog).find((i) => i.key === itemKey(screen.id, screen.step)) ?? null) : null

  // the page the presenter opens is the page the room follows, from its neutral title (or from the step a link names)
  const focus = screen?.kind === 'part' ? screen.focus : null
  // ... and a page of the talk (the introduction, a chapter) is taken up where it was left: the presenter dives into a
  // question or a demo and comes back to the same slide
  const left = useRef<Record<string, string | null>>({})
  const talk = screen?.kind === 'chapter' || screen?.kind === 'intro'
  useEffect(() => {
    if (mine && key !== null && talk) left.current[key] = pos.beat
  }, [mine, key, talk, pos.beat])
  // A side trip: from a page of the talk into a question or a part of a scenario. The audience screen says that the
  // talk pauses and what the trip is about, and on the way back where the talk was: the room is never left behind.
  const trip = screen?.kind === 'question' || screen?.kind === 'part' ? screen.id : null
  const tech = screen?.kind === 'part' && screen.tech === true
  const came = useRef<{ talk: boolean; trip: string | null } | null>(null)
  useEffect(() => {
    if (!on || key === null) return
    const before = came.current
    came.current = { talk: !!talk, trip }
    const now = positionStore.read()
    if (now.screen === key) return
    const start = focus ? `step:${focus}` : (left.current[key] ?? null)
    if (trip && before && (before.talk || before.trip === trip)) {
      // leaving the talk, or moving on inside the same trip (question, then the demo)
      stageActions.show(key, start, { bridge: before.talk ? 'leave' : null, topic: trip, tech })
    } else if (talk && before?.trip) {
      stageActions.show(key, start, { bridge: 'return', topic: before.trip })
    } else {
      stageActions.show(key, start, { topic: trip, tech })
    }
    // the trip and the flag belong to the screen: the key says when it changes
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [on, key, focus])

  // "Toon de impact" on the page (or Enter) is a reveal for the room too: the first impact, not all of them
  const revealed = item ? quiz.answers[item.key]?.revealed === true : false
  const before = useRef({ key, revealed })
  useEffect(() => {
    const was = before.current
    before.current = { key, revealed }
    if (!mine || was.key !== key || was.revealed || !revealed) return
    const first = beats.findIndex((b) => b.gates.some((g) => g.kind === 'revealed'))
    if (first >= 0 && at < first) stageActions.go(beats[first]!.id)
  }, [mine, key, revealed, beats, at])

  // a demo step that starts is what the room should watch, the moment it starts
  const job = server?.job ?? null
  const running = job?.kind === 'step' && job.scenario && job.step ? `${job.scenario}/${job.step}/${job.started}` : null
  useEffect(() => {
    if (!mine || !running || !job || screen?.kind !== 'part' || screen.part !== 'demo' || screen.id !== job.scenario) return
    stageActions.go(`step:${job.step}:run`)
    // only when another run starts
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [mine, running])

  // what this window remembers of the demo (the version when a step started, the values a number showed)
  useEffect(() => {
    if (!on) return
    const next = { versionBaselines, numberTrails }
    if (JSON.stringify(mirrorStore.read()) !== JSON.stringify(next)) mirrorStore.write(next)
  }, [on, versionBaselines, numberTrails])

  useEffect(() => {
    document.documentElement.toggleAttribute('data-stage-on', on)
    return () => document.documentElement.removeAttribute('data-stage-on')
  }, [on])

  // the presenter's page follows the room: the block on screen is in view
  const block = current?.block ?? null
  useEffect(() => {
    if (!mine || !block) return
    for (const el of document.querySelectorAll<HTMLElement>('[data-beat-block]')) {
      if (el.dataset.beatBlock === block) {
        el.scrollIntoView?.({ block: 'nearest' })
        break
      }
    }
  }, [mine, block, key])

  const nextPart = screen?.kind === 'part' ? PARTS[PARTS.findIndex((p) => p.id === screen.part) + 1] : undefined
  // the thread of the presentation: introduction, chapter, its scenarios, the next chapter, the closing overview
  const story: Onward | null = !screen
    ? null
    : screen.kind === 'intro'
      ? (afterIntro(catalog) ?? { href: '#/', label: "De scenario's", kind: 'scenario' })
      : screen.kind === 'chapter'
        ? afterChapter(catalog, screen.id)
        : screen.kind === 'part' && !nextPart
          ? afterScenario(catalog, screen.id)
          : null
  const onward = !mine ? null : item ? (item.stepId ? 'Bekijk het live' : 'Bekijk het scenario') : nextPart ? partTitle(nextPart.id) : (story?.label ?? null)

  // The next beat waits on a demo step: "next" sets the demo up or starts the step itself (the page's own buttons do
  // the same), so the presenter keeps the clicker in the audience window. It only waits while something runs.
  const blocked = upcoming ? closedGate(upcoming, gates) : null
  const demoMove: { move: DemoMove | null; waits: string | null; starts: string | null } = (() => {
    if (blocked?.kind !== 'step') return { move: null, waits: null, starts: null }
    const job = server?.job ?? null
    const demo = demoFor(server, blocked.scenario)
    const status = stepState(demo, blocked.step)?.status ?? 'todo'
    const title = scenario?.demo.steps.find((s) => s.id === blocked.step)?.title
    if (job) {
      if (job.kind === 'prepare') return { move: null, waits: 'De demo wordt klaargezet.', starts: null }
      if (job.kind === 'step' && job.step === blocked.step) return { move: null, waits: 'Wacht tot de stap klaar is.', starts: null }
      return { move: null, waits: `Wacht tot dit klaar is: ${job.label}.`, starts: null }
    }
    const control = demoControl(blocked.scenario)
    if (!control) return { move: null, waits: 'Open de demo van dit scenario om de stap te starten.', starts: null }
    if (!demoIsOpen(demo)) return { move: { kind: 'prepare', scenario: blocked.scenario }, waits: null, starts: 'Demo klaarzetten' }
    if (status === 'running') return { move: null, waits: 'Wacht tot de stap klaar is.', starts: null }
    const index = scenario?.demo.steps.findIndex((s) => s.id === blocked.step) ?? -1
    const reason = !scenario || index < 0 ? 'Deze stap staat niet op deze pagina.' : stepBlockedReason(server, scenario, findCatalogScenario(catalog, scenario.id), index)
    if (reason) return { move: null, waits: reason, starts: null }
    const again = status === 'failed' || status === 'stopped' || status === 'done'
    return { move: { kind: 'run', scenario: blocked.scenario, step: blocked.step }, waits: null, starts: `${again ? 'Opnieuw starten' : 'Starten'}: ${plainText(title ?? 'de stap')}` }
  })()
  const { waits, starts } = demoMove
  const move = demoMove.move

  const next = useCallback(() => {
    if (!mine) return
    // just back from a side trip: the first press shows the slide the talk was left on
    if (positionStore.read().bridge === 'return') {
      stageActions.cross()
      return
    }
    if (!upcoming) {
      if (item) window.location.hash = proofHref(item)
      else if (screen?.kind === 'part' && nextPart) navigate({ name: 'scenario', id: screen.id, part: nextPart.id })
      else if (story) window.location.hash = story.href
      return
    }
    const closed = closedGate(upcoming, gates)
    if (closed?.kind === 'revealed') quizActions.reveal(closed.key)
    else if (closed?.kind === 'step') {
      // the room waits on a demo step: set the demo up or start the step; the step's slide follows once it runs
      if (move?.kind === 'prepare') demoControl(move.scenario)?.prepare()
      else if (move?.kind === 'run') demoControl(move.scenario)?.run(move.step)
      return
    } else if (closed) return
    stageActions.go(upcoming.id)
  }, [mine, upcoming, gates, item, screen, nextPart, story, move])

  const prev = useCallback(() => {
    if (!mine) return
    if (positionStore.read().bridge === 'return') {
      stageActions.cross()
      return
    }
    if (at < 0) return
    stageActions.go(previousBeat(beats, at, gates)?.id ?? null)
  }, [mine, at, beats, gates])

  const toggleBlank = useCallback(() => {
    if (on) stageActions.blank(!pos.blank)
  }, [on, pos.blank])

  const start = useCallback(() => {
    stageActions.claim(me)
    window.open(stageUrl(), 'studio-stage', 'popup=yes,width=1280,height=720')
  }, [me])
  const stop = useCallback(() => stageActions.release(), [])

  const blockState = useCallback(
    (name: string): BlockState | null => {
      if (!mine) return null
      if (current?.block === name) return 'live'
      return beats.some((b, i) => b.block === name && i <= at) ? 'shown' : 'later'
    },
    [mine, current, beats, at],
  )
  const showBlock = useCallback(
    (name: string) => {
      if (!mine) return
      // the whole block, as far as it may be shown: its last beat that is open
      const open = beats.filter((b) => b.block === name && !closedGate(b, gates))
      const target = open[open.length - 1]
      if (target) stageActions.go(target.id)
    },
    [mine, beats, gates],
  )

  // a key pressed while the audience window has the focus still moves the room
  const act = useRef({ next, prev, toggleBlank })
  act.current = { next, prev, toggleBlank }
  useEffect(() => {
    if (!on) return
    return onIntent((what) => (what === 'next' ? act.current.next() : what === 'prev' ? act.current.prev() : act.current.toggleBlank()))
  }, [on])

  return useMemo(
    () => ({ on, alive, screen, beats, at, current, upcoming, waits, starts, onward, blank: pos.blank, bridge: mine ? pos.bridge : null, next, prev, toggleBlank, start, stop, blockState, showBlock }),
    [on, alive, screen, beats, at, current, upcoming, waits, starts, onward, pos.blank, pos.bridge, mine, next, prev, toggleBlank, start, stop, blockState, showBlock],
  )
}

/** The attributes that mark a block of the presenter's page as something the audience screen shows. */
export function useBeatBlock(block: string): { 'data-beat-block': string; 'data-beat-state'?: BlockState } {
  const state = useStageDriver().blockState(block)
  return state ? { 'data-beat-block': block, 'data-beat-state': state } : { 'data-beat-block': block }
}
