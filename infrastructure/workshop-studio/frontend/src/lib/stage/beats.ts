import type { Catalog, Demo, Intro, IntroRow, Scenario, StepDef, StepStatus, Visual } from '../../api/types'
import { flowLayout } from '../../components/FlowVisual'
import { plainText } from '../glossary'
import { LETTERS, isWaiting, itemKey, quizItems } from '../quiz'
import type { QuizItem, QuizState } from '../quiz'
import { buildRoadmap } from '../roadmap'
import { chapterRows, chapters } from '../story'
import { isVdpMark, VDP_WORDS } from '../vdp'
import { groupDays } from '../visual'
import type { Screen } from './screen'
import { splitSentences } from './sentences'

/**
 * The audience screen shows a page one **beat** at a time: one press of the presenter, one new thing for the room.
 * The beats of one `frame` (one slide) build up; a new frame clears the screen. The list depends on the content only,
 * never on what happened: whether a beat may be shown yet is its `gates` (the answer was revealed, the step ran), and
 * both windows show the last beat at or before the position whose gates are open. So "Opnieuw vragen" or a demo that
 * starts again can never leave the room looking at something it should not see.
 */
export type Gate =
  /** The impacts of this question were shown. */
  | { kind: 'revealed'; key: string }
  /** This question was asked or skipped (or questions are switched off). */
  | { kind: 'asked'; key: string }
  /** This demo step was started, or has finished well. */
  | { kind: 'step'; scenario: string; step: string; need: 'started' | 'done' }

export interface Beat {
  /** Unique within its screen. */
  id: string
  frame: string
  /** The block of the presenter's page this beat belongs to (`data-beat-block`). */
  block: string
  /** For the presenter: what this beat puts on the audience screen. */
  label: string
  gates: Gate[]
}

export interface GateState {
  quiz: QuizState
  demo: Demo | null
}

// ------------------------------------------------------------------ pictures, piece by piece
/** The pieces a picture is built up from, in order: the stages of a flow, the groups of days of a timeline, the two sides of a comparison. */
export function visualPieces(visual: Visual): string[] {
  switch (visual.type) {
    case 'flow': {
      // first every box (its header), stage by stage; then what each says, under it, in the same order
      const stages = flowLayout(visual).stages
      const names = (nodes: typeof stages[number]) => nodes.map((n) => plainText(n.label)).join(' / ')
      return [...stages.map(names), ...stages.filter((nodes) => nodes.some((n) => n.note?.trim())).map((nodes) => `toelichting bij ${names(nodes)}`)]
    }
    case 'timeline':
      return groupDays(visual.days, visual.marker?.after).map((g) => g.label)
    case 'compare':
      return [plainText(visual.left.title), plainText(visual.right.title)]
  }
}

/**
 * The largest size a picture is tried at on the audience screen (see `Fit`): a picture of a few pieces may be drawn
 * much larger than on a page, but boxes side by side get narrower as they grow, and a label of three words must not
 * wrap into four lines.
 */
export function pictureStart(visual: Visual): number {
  // a flow grows with its stages; its notes come under the boxes and take no width of their own
  const pieces = visual.type === 'flow' ? flowLayout(visual).stages.length : visualPieces(visual).length
  if (visual.type === 'compare') return 1.8
  if (visual.type === 'timeline') return 1.8
  return pieces <= 3 ? 2.4 : pieces === 4 ? 2.2 : 1.9
}

function visualBeats(visual: Visual, frame: string): Beat[] {
  const out: Beat[] = visualPieces(visual).map((label, i) => ({ id: `visual:${i}`, frame, block: 'visual', label: `Tekening: ${label}`, gates: [] }))
  if (visual.caption?.trim()) out.push({ id: 'caption', frame, block: 'visual', label: 'Onderschrift van de tekening', gates: [] })
  return out
}

// ------------------------------------------------------------------ one list per screen
export function questionBeats(item: QuizItem): Beat[] {
  const revealed: Gate[] = [{ kind: 'revealed', key: item.key }]
  const out: Beat[] = []
  const sentences = splitSentences(item.quiz.situation)
  sentences.forEach((_, i) => out.push({ id: `sit:${i}`, frame: 'ask', block: 'situation', label: sentences.length > 1 ? `De situatie, zin ${i + 1} van ${sentences.length}` : 'De situatie', gates: [] }))
  out.push({ id: 'question', frame: 'ask', block: 'question', label: 'De vraag', gates: [] })
  item.quiz.options.forEach((_, i) => out.push({ id: `opt:${i}`, frame: 'ask', block: `opt:${i}`, label: `Keuze ${LETTERS[i] ?? i + 1}`, gates: [] }))
  item.quiz.options.forEach((_, i) => out.push({ id: `impact:${i}`, frame: 'impact', block: `opt:${i}`, label: `De impact van keuze ${LETTERS[i] ?? i + 1}`, gates: revealed }))
  const ours = item.quiz.options.findIndex((o) => o.platform)
  if (ours >= 0) out.push({ id: 'ours', frame: 'impact', block: `opt:${ours}`, label: 'De keuze van het platform', gates: revealed })
  if (item.reality?.trim()) out.push({ id: 'reality', frame: 'after', block: 'reality', label: 'Bij ons gebeurd', gates: revealed })
  out.push({ id: 'takeaway', frame: 'after', block: 'takeaway', label: item.quiz.takeaway ? 'Wat de zaal koos, en wat je onthoudt' : 'Wat de zaal koos', gates: revealed })
  return out
}

function problemBeats(s: Scenario): Beat[] {
  const out: Beat[] = [{ id: 'headline', frame: 'picture', block: 'headline', label: 'De kop', gates: [] }, ...visualBeats(s.problem.visual, 'picture')]
  out.push({ id: 'cost', frame: 'cost', block: 'cost', label: 'Wat het kost', gates: [] })
  if (s.reality?.trim()) out.push({ id: 'reality', frame: 'cost', block: 'reality', label: 'Bij ons gebeurd', gates: [] })
  return out
}

function ideaBeats(s: Scenario): Beat[] {
  return [
    { id: 'headline', frame: 'points', block: 'headline', label: 'De kop', gates: [] },
    ...s.idea.points.map((_, i) => ({ id: `point:${i}`, frame: 'points', block: `point:${i}`, label: `Punt ${i + 1} van ${s.idea.points.length}`, gates: [] })),
    ...visualBeats(s.idea.visual, 'picture'),
  ]
}

function codeBeats(s: Scenario): Beat[] {
  const out: Beat[] = []
  s.code.forEach((b, bi) => {
    const frame = `code:${bi}`
    out.push({ id: frame, frame, block: frame, label: s.code.length > 1 ? `Blok ${bi + 1} van ${s.code.length}: ${plainText(b.title)}` : `De code: ${plainText(b.title)}`, gates: [] })
    const notes = b.lines.filter((l) => l.note).length
    for (let k = 1; k <= notes; k += 1) out.push({ id: `${frame}:note:${k}`, frame, block: frame, label: `Opmerking ${k} van ${notes}`, gates: [] })
  })
  return out
}

export function stepBeats(scenarioId: string, def: StepDef, index: number): Beat[] {
  const frame = `step:${def.id}`
  const started: Gate = { kind: 'step', scenario: scenarioId, step: def.id, need: 'started' }
  const done: Gate = { kind: 'step', scenario: scenarioId, step: def.id, need: 'done' }
  const out: Beat[] = [
    { id: frame, frame, block: frame, label: `Stap ${index + 1}: ${plainText(def.title)}`, gates: [] },
    { id: `${frame}:run`, frame, block: frame, label: `Stap ${index + 1} loopt`, gates: [started] },
  ]
  def.show.forEach((ev, j) => {
    const id = `${frame}:ev:${j}`
    const title = plainText(ev.title || 'Het resultaat')
    // open as soon as the step runs: the presenter may show a card while it fills
    if (ev.before_of) out.push({ id: `${id}:before`, frame: id, block: frame, label: `Voor: ${title}`, gates: [started] })
    out.push({ id, frame: id, block: frame, label: ev.before_of ? `Na: ${title}` : title, gates: [started] })
  })
  if (def.outcome) out.push({ id: `${frame}:outcome`, frame: `${frame}:end`, block: frame, label: 'Wat er net gebeurde', gates: [done] })
  if (def.reality?.trim()) {
    out.push({ id: `${frame}:reality`, frame: `${frame}:end`, block: frame, label: 'Bij ons gebeurd', gates: def.quiz ? [done, { kind: 'asked', key: itemKey(scenarioId, def.id) }] : [done] })
  }
  return out
}

/** The areas of the roadmap's extra rows, in the order they first appear. */
export function roadmapAreas(catalog: Catalog): string[] {
  return [...new Set((catalog.roadmap?.extras ?? []).map((x) => x.area))]
}

/**
 * The closing overview: the intro, then one slide per chapter that has something to show (what is in place today
 * beside what is a next step), one per area of rows without a demo, and the closing line.
 */
function roadmapBeats(catalog: Catalog): Beat[] {
  if (!catalog.roadmap) return []
  const view = buildRoadmap(catalog)
  const out: Beat[] = [{ id: 'intro', frame: 'intro', block: 'intro', label: 'De inleiding', gates: [] }]
  for (const c of chapters(catalog)) {
    if (!view.sections.some((sec) => sec.groups.some((g) => g.id === c.id))) continue
    out.push({ id: `g:${c.id}`, frame: `g:${c.id}`, block: `g:${c.id}`, label: `Hoofdstuk ${c.number}: ${plainText(c.title)}`, gates: [] })
  }
  roadmapAreas(catalog).forEach((area, i) => out.push({ id: `a:${i}`, frame: `a:${i}`, block: `a:${i}`, label: plainText(area), gates: [] }))
  if (catalog.roadmap.closing?.trim()) out.push({ id: 'closing', frame: 'closing', block: 'closing', label: 'De slotzin', gates: [] })
  return out
}

/**
 * The introduction: one slide per section. Points come one by one; a picture is built piece by piece; the path shows
 * the chapters one by one, each with its moment of growth; a comparison gets a slide for its title and one per row
 * that no chapter tells, on which the three cells appear one press at a time.
 */
export function introBeats(intro: Intro, catalog: Catalog | null = null): Beat[] {
  const out: Beat[] = []
  for (const s of intro.sections) {
    const frame = `sec:${s.id}`
    out.push({ id: frame, frame, block: frame, label: `Titel: ${plainText(s.title)}`, gates: [] })
    if (s.kind === 'compare') {
      s.rows.forEach((row, i) => {
        if (row.chapter) return
        out.push(...rowBeats(`${frame}:r:${i}`, row, s.columns))
      })
    } else if (s.kind === 'picture') {
      if (!s.visual) continue
      // `build: false`: the whole picture in one press, for a picture the room knows at a glance
      const pieces = visualPieces(s.visual)
      if (s.build === false) out.push({ id: `${frame}:v:${pieces.length - 1}`, frame, block: frame, label: 'De tekening', gates: [] })
      else pieces.forEach((label, i) => out.push({ id: `${frame}:v:${i}`, frame, block: frame, label: `Tekening: ${label}`, gates: [] }))
      if (s.visual.caption?.trim() && s.build !== false) out.push({ id: `${frame}:caption`, frame, block: frame, label: 'Onderschrift van de tekening', gates: [] })
    } else if (s.kind === 'path') {
      chapters(catalog).forEach((c) => out.push({ id: `${frame}:c:${c.id}`, frame, block: `${frame}:c:${c.id}`, label: `Hoofdstuk ${c.number}: ${plainText(c.title)}`, gates: [] }))
    } else {
      s.points.forEach((p, i) => out.push({ id: `${frame}:p:${i}`, frame, block: `${frame}:p:${i}`, label: plainText(p.text), gates: [] }))
    }
  }
  return out
}

/** One row of a comparison: a slide of its own, one beat per cell (the first comes with the topic). */
function rowBeats(id: string, row: IntroRow, columns: string[]): Beat[] {
  return row.cells.map((_, c) => ({ id: c === 0 ? id : `${id}:${c}`, frame: id, block: id, label: `${plainText(row.topic)}: ${plainText(columns[c] ?? '')}`, gates: [] }))
}

/**
 * A chapter of the talk: the moment in a project's growth and why it hurts (one slide, built up), the rows of the
 * comparison that belong to it (a slide each, cell by cell), what the chapter shows, and then one slide per scenario.
 */
export function chapterBeats(catalog: Catalog, groupId: string): Beat[] {
  const chapter = chapters(catalog).find((c) => c.id === groupId)
  if (!chapter) return []
  const out: Beat[] = []
  if (chapter.growth?.trim()) out.push({ id: 'growth', frame: 'open', block: 'growth', label: 'Het moment: ' + plainText(chapter.growth), gates: [] })
  ;(chapter.why ?? []).forEach((p, i) => out.push({ id: `why:${i}`, frame: 'open', block: `why:${i}`, label: plainText(p.text), gates: [] }))
  chapterRows(catalog, groupId).forEach(({ row, columns }, n) => out.push(...rowBeats(`r:${n}`, row, columns)))
  out.push({ id: 'list', frame: 'list', block: 'list', label: 'Wat dit hoofdstuk toont', gates: [] })
  // one slide per scenario: what goes wrong, the idea, its picture. The scenario itself is a dive, not part of the talk.
  for (const sc of chapter.scenarios) {
    const frame = `t:${sc.id}`
    const title = plainText(sc.title)
    out.push({ id: frame, frame, block: frame, label: `Onderwerp: ${title}`, gates: [] })
    if (sc.idea?.headline) out.push({ id: `${frame}:idea`, frame, block: frame, label: `Het idee: ${plainText(sc.idea.headline)}`, gates: [] })
    if (sc.idea?.visual) visualPieces(sc.idea.visual).forEach((label, i) => out.push({ id: `${frame}:v:${i}`, frame, block: frame, label: `Tekening: ${label}`, gates: [] }))
    // the last press: is this in the client's real platform today, and what differs there
    if (isVdpMark(sc.vdp)) out.push({ id: `${frame}:vdp`, frame, block: frame, label: VDP_WORDS[sc.vdp], gates: [] })
  }
  return out
}

/** The beats of a screen. Empty while what it needs is still loading, and for a page that is only a title for the room. */
export function beatsFor(screen: Screen | null, catalog: Catalog | null, scenario: Scenario | null): Beat[] {
  if (!screen || !catalog) return []
  switch (screen.kind) {
    case 'question': {
      const item = quizItems(catalog).find((i) => i.key === itemKey(screen.id, screen.step)) ?? null
      return item ? questionBeats(item) : []
    }
    case 'part': {
      if (!scenario || scenario.id !== screen.id) return []
      if (screen.part === 'problem') return problemBeats(scenario)
      if (screen.part === 'idea') return ideaBeats(scenario)
      if (screen.part === 'code') return codeBeats(scenario)
      return scenario.demo.steps.flatMap((def, i) => stepBeats(scenario.id, def, i))
    }
    case 'roadmap':
      return roadmapBeats(catalog)
    case 'intro':
      return catalog.intro ? introBeats(catalog.intro, catalog) : []
    case 'chapter':
      return chapterBeats(catalog, screen.id)
    default:
      return []
  }
}

// ------------------------------------------------------------------ gates
const STARTED: readonly StepStatus[] = ['running', 'done', 'failed', 'stopped']

export function gateOpen(gate: Gate, state: GateState): boolean {
  switch (gate.kind) {
    case 'revealed':
      return state.quiz.answers[gate.key]?.revealed === true
    case 'asked':
      return !state.quiz.opening || !isWaiting(state.quiz, gate.key)
    case 'step': {
      if (!state.demo || state.demo.scenario !== gate.scenario) return false
      const status = state.demo.steps.find((s) => s.id === gate.step)?.status ?? 'todo'
      return gate.need === 'done' ? status === 'done' : STARTED.includes(status)
    }
  }
}

/** The first gate of a beat that is still closed, or null when the beat may be shown. */
export function closedGate(beat: Beat, state: GateState): Gate | null {
  return beat.gates.find((g) => !gateOpen(g, state)) ?? null
}

/**
 * Where the audience screen really is: the place of the beat `id` in the list, walked back to the last beat that may
 * be shown. -1 when no beat is chosen yet (the neutral title of the screen), or when nothing before it is open.
 */
export function locate(beats: Beat[], id: string | null, state: GateState): number {
  if (id === null) return -1
  let i = beats.findIndex((b) => b.id === id)
  while (i >= 0 && closedGate(beats[i]!, state)) i -= 1
  return i
}

/** The beat a press on "next" goes to from place `at`: the next one, past those that wait for a question nobody asked. */
export function nextBeat(beats: Beat[], at: number, state: GateState): Beat | null {
  for (let i = at + 1; i < beats.length; i += 1) {
    const b = beats[i]!
    if (closedGate(b, state)?.kind !== 'asked') return b
  }
  return null
}

export function previousBeat(beats: Beat[], at: number, state: GateState): Beat | null {
  for (let i = at - 1; i >= 0; i -= 1) {
    const b = beats[i]!
    if (!closedGate(b, state)) return b
  }
  return null
}

// ------------------------------------------------------------------ what a frame draws
export interface StageView {
  beats: Beat[]
  at: number
  current: Beat | null
  /** The slide on screen; null before the first beat (the neutral title). */
  frame: string | null
  /** This beat is on screen: it belongs to the current frame and its turn has come. */
  has: (id: string) => boolean
  /** This beat was reached at all (also on an earlier frame). */
  passed: (id: string) => boolean
  /** This is the newest thing on screen. */
  now: (id: string) => boolean
  /** How many beats whose id starts with `prefix` are on screen (the pieces of a picture, the sentences of a situation). */
  count: (prefix: string) => number
}

export function stageView(beats: Beat[], at: number): StageView {
  const current = at >= 0 ? (beats[at] ?? null) : null
  const frame = current?.frame ?? null
  const place = new Map(beats.map((b, i) => [b.id, i]))
  const passed = (id: string) => {
    const i = place.get(id)
    return i !== undefined && i <= at
  }
  const has = (id: string) => passed(id) && beats[place.get(id)!]!.frame === frame
  return {
    beats,
    at,
    current,
    frame,
    has,
    passed,
    now: (id) => current?.id === id,
    count: (prefix) => beats.reduce((n, b, i) => (i <= at && b.frame === frame && b.id.startsWith(prefix) ? n + 1 : n), 0),
  }
}
