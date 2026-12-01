import { useEffect, useState } from 'react'
import type { NumberTrails, VersionTags } from '../../api/adapt'
import { sharedStore, useShared } from './shared'

/**
 * The position of the audience screen: which screen the presenter is on and which beat of it the room has reached.
 * Written by the one window that drives (`writer`), followed by the audience window. Kept in `localStorage`, like the
 * quiz answers: the backend knows nothing about it, and both windows must be on the same origin.
 */
export interface StagePosition {
  /** `screenKey()` of the presenter's page; '' before anything was shown. */
  screen: string
  /** The beat reached, or null: the neutral title of the screen. */
  beat: string | null
  /** The audience screen is blanked (the room looks at the presenter). */
  blank: boolean
  /** Goes up with every change, so the audience window can say which one it has drawn. */
  seq: number
  /** The tab that drives the audience screen; null when presenter mode is off. */
  writer: string | null
  /**
   * The presenter just left the talk for a side trip (`leave`) or just came back from one (`return`): the audience
   * screen says so, with the context the room needs, until the next press.
   */
  bridge: 'leave' | 'return' | null
  /** The scenario the side trip is (or was) about. */
  topic: string | null
  /** The side trip is a technical deep-dive: the audience screen also shows the real names. */
  tech: boolean
}

export const STAGE_KEY = 'studio-stage-v1'
export const ALIVE_KEY = 'studio-stage-alive'
export const INTENT_KEY = 'studio-stage-intent'
export const MIRROR_KEY = 'studio-stage-mirror'
export const PREFS_KEY = 'studio-stage-prefs'

const str = (v: unknown): string | null => (typeof v === 'string' ? v : null)
const num = (v: unknown, d = 0): number => (typeof v === 'number' && Number.isFinite(v) ? v : d)
const obj = (v: unknown): Record<string, unknown> => (v && typeof v === 'object' ? (v as Record<string, unknown>) : {})

export const positionStore = sharedStore<StagePosition>(STAGE_KEY, (raw) => {
  const r = obj(raw)
  return {
    screen: str(r.screen) ?? '', beat: str(r.beat), blank: r.blank === true, seq: num(r.seq), writer: str(r.writer),
    bridge: r.bridge === 'leave' || r.bridge === 'return' ? r.bridge : null, topic: str(r.topic), tech: r.tech === true,
  }
})

export function useStagePosition(): StagePosition {
  return useShared(positionStore)
}

const change = (patch: Partial<StagePosition>) => positionStore.update((p) => ({ ...p, ...patch, seq: p.seq + 1 }))

export const stageActions = {
  /** This tab drives the audience screen from now on. */
  claim(writer: string) {
    change({ writer })
  },
  /** Presenter mode off: the audience screen keeps what it shows, nobody drives it. */
  release() {
    change({ writer: null })
  },
  /** Another screen: start at `beat` (null: its neutral title). */
  /** `trip`: this screen is a side trip from the talk (or the return from one); without it, a plain page. */
  show(screen: string, beat: string | null, trip: { bridge?: StagePosition['bridge']; topic?: string | null; tech?: boolean } = {}) {
    const now = positionStore.read()
    const next = { screen, beat, bridge: trip.bridge ?? null, topic: trip.topic ?? null, tech: trip.tech === true }
    if (now.screen === screen && now.beat === beat && now.bridge === next.bridge && now.topic === next.topic && now.tech === next.tech) return
    change(next)
  },
  /** A beat of the current screen: what the bridge said is behind us. */
  go(beat: string | null) {
    const now = positionStore.read()
    if (now.beat !== beat || now.bridge) change({ beat, bridge: null })
  },
  /** The next press after coming back: the slide the talk was left on. */
  cross() {
    if (positionStore.read().bridge) change({ bridge: null })
  },
  blank(on: boolean) {
    if (positionStore.read().blank !== on) change({ blank: on })
  },
}

// ------------------------------------------------------------------ which tab am I
let tab: string | null = null
/** A name for this tab that survives a reload (`sessionStorage`), so only one window drives the audience screen. */
export function tabId(): string {
  if (tab) return tab
  try {
    tab = sessionStorage.getItem('studio-tab-id')
    if (!tab) {
      tab = Math.random().toString(36).slice(2, 10)
      sessionStorage.setItem('studio-tab-id', tab)
    }
  } catch {
    tab = Math.random().toString(36).slice(2, 10)
  }
  return tab
}

// ------------------------------------------------------------------ the audience window says it is there
export interface StageAlive {
  /** When the audience window last said so (ms). */
  at: number
  /** The change it has drawn. */
  seq: number
  /** It still hears the studio (its own event stream). */
  connected: boolean
}
export const aliveStore = sharedStore<StageAlive | null>(ALIVE_KEY, (raw) => {
  const r = obj(raw)
  return typeof r.at === 'number' ? { at: r.at, seq: num(r.seq), connected: r.connected !== false } : null
})
/** The audience window writes a sign of life this often; after `ALIVE_FOR` without one it counts as closed. */
export const BEAT_EVERY = 2000
export const ALIVE_FOR = 7000

export function writeAlive(seq: number, connected: boolean, now: number = Date.now()) {
  aliveStore.write({ at: now, seq, connected })
}
export function clearAlive() {
  try {
    localStorage.removeItem(ALIVE_KEY)
  } catch {
    /* nothing to clear */
  }
  aliveStore.reset()
}

/** Is an audience window open and following? Checked again every two seconds, because a closed window says nothing. */
export function useStageAlive(): StageAlive | null {
  const alive = useShared(aliveStore)
  const [now, setNow] = useState(() => Date.now())
  useEffect(() => {
    const t = setInterval(() => setNow(Date.now()), BEAT_EVERY)
    return () => clearInterval(t)
  }, [])
  // a sign of life that arrives between two ticks counts at once
  const fresh = alive && Math.max(now, alive.at) - alive.at < ALIVE_FOR
  return fresh ? alive : null
}

// ------------------------------------------------------------------ a key pressed in the audience window
export type StageIntent = 'next' | 'prev' | 'blank'
interface IntentRecord {
  n: number
  do: StageIntent
  at: number
}
export const intentStore = sharedStore<IntentRecord | null>(INTENT_KEY, (raw) => {
  const r = obj(raw)
  return (r.do === 'next' || r.do === 'prev' || r.do === 'blank') && typeof r.n === 'number' ? { n: r.n, do: r.do, at: num(r.at) } : null
})
/** Ask the window that drives to do this (the audience window never moves the position itself). */
export function sendIntent(what: StageIntent, now: number = Date.now()) {
  intentStore.write({ n: (intentStore.read()?.n ?? 0) + 1, do: what, at: now })
}
/** Calls `on` for every new intent; one that is older than two seconds (a window left open) is ignored. */
export function onIntent(on: (what: StageIntent) => void): () => void {
  let seen = intentStore.read()?.n ?? 0
  return intentStore.subscribe(() => {
    const i = intentStore.read()
    if (!i || i.n === seen) return
    seen = i.n
    if (Date.now() - i.at < 2000) on(i.do)
  })
}

// ------------------------------------------------------------------ what the presenter's window remembers of a demo
/**
 * "The version when the step started" and "the values a number showed" are remembered per window, from the states it
 * saw. The window that drives shares them, so an audience window opened or reloaded in the middle of a demo shows the
 * same "Gewijzigd" and the same trail as the presenter.
 */
export interface StageMirror {
  versionBaselines: Record<string, VersionTags>
  numberTrails: NumberTrails
}
export const mirrorStore = sharedStore<StageMirror>(MIRROR_KEY, (raw) => {
  const r = obj(raw)
  return { versionBaselines: obj(r.versionBaselines) as Record<string, VersionTags>, numberTrails: obj(r.numberTrails) as NumberTrails }
})

// ------------------------------------------------------------------ what the presenter chose for a demo step
/**
 * The values of a step's inputs live in the presenter's page until the step runs. They are shared at that moment, so
 * the audience screen can say what was chosen ("Vanaf: woensdag 25 november").
 */
export interface StageInputs {
  /** `<scenario id>/<step id>` of the run the values belong to. */
  key: string
  values: Record<string, string | number | boolean>
}
export const INPUTS_KEY = 'studio-stage-inputs'
export const inputsStore = sharedStore<StageInputs | null>(INPUTS_KEY, (raw) => {
  const r = obj(raw)
  return typeof r.key === 'string' ? { key: r.key, values: obj(r.values) as StageInputs['values'] } : null
})

// ------------------------------------------------------------------ how the audience screen looks
export const STAGE_SCALES = [0.8, 0.9, 1, 1.1, 1.2] as const
export interface StagePrefs {
  /** Multiplies the text size of the audience screen, which itself follows the size of that window. */
  scale: number
}
export const prefsStore = sharedStore<StagePrefs>(PREFS_KEY, (raw) => {
  const s = num(obj(raw).scale, 1)
  return { scale: STAGE_SCALES.includes(s as (typeof STAGE_SCALES)[number]) ? s : 1 }
})
export function stepScale(by: 1 | -1) {
  prefsStore.update((p) => {
    const i = STAGE_SCALES.indexOf(p.scale as (typeof STAGE_SCALES)[number])
    return { scale: STAGE_SCALES[Math.min(STAGE_SCALES.length - 1, Math.max(0, (i < 0 ? 2 : i) + by))] ?? 1 }
  })
}
