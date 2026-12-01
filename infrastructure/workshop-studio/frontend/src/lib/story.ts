import type { Catalog, CatalogGroup, IntroRow } from '../api/types'
import { plainText } from './glossary'

/**
 * The story of the presentation: the groups of the catalog are its chapters, in the order a project grows. A chapter
 * opens with its moment of growth, why that hurts and the rows of the comparison that belong to it (`_intro.yaml`,
 * `chapter:`), and then gives each of its scenarios one slide. One "next" leads through that general talk:
 * introduction, chapter after chapter, the closing overview. A scenario with its question and its demo is a dive the
 * presenter takes from there when there is reason to, and comes back from.
 */
export interface Chapter extends CatalogGroup {
  /** 1-based place in the presentation. */
  number: number
  total: number
}

export function chapters(catalog: Catalog | null): Chapter[] {
  const groups = catalog?.groups ?? []
  return groups.map((g, i) => ({ ...g, number: i + 1, total: groups.length }))
}

export const chapterHref = (id: string): string => `#/c/${encodeURIComponent(id)}`

/** The rows of the comparison that this chapter tells, each with the column names of its section. */
export function chapterRows(catalog: Catalog | null, groupId: string): { row: IntroRow; columns: string[] }[] {
  return (catalog?.intro?.sections ?? []).flatMap((s) => (s.kind === 'compare' ? s.rows.filter((r) => r.chapter === groupId).map((row) => ({ row, columns: s.columns })) : []))
}

/** A chapter has an opening worth a page when somebody wrote one: a moment, a reason, or a row of the comparison. */
export function hasOpening(catalog: Catalog | null, group: CatalogGroup): boolean {
  return !!group.growth?.trim() || (group.why ?? []).length > 0 || chapterRows(catalog, group.id).length > 0
}

export interface Onward {
  href: string
  /** In the presenter's words: "Hoofdstuk 2: ..." or the title of a scenario. */
  label: string
  /** What kind of step it is, for the short form of a button. */
  kind: 'chapter' | 'scenario' | 'closing'
}

const toChapter = (c: Chapter): Onward => ({ href: chapterHref(c.id), label: `Hoofdstuk ${c.number}: ${plainText(c.title)}`, kind: 'chapter' })

/** How a chapter is entered: its opening page (the moment, the reasons, and one slide per scenario). */
const enter = (c: Chapter): Onward => toChapter(c)

/** The chapter a scenario belongs to. */
export function chapterOf(catalog: Catalog | null, scenarioId: string): Chapter | null {
  return chapters(catalog).find((c) => c.scenarios.some((s) => s.id === scenarioId)) ?? null
}

const closing = (catalog: Catalog | null): Onward | null => (catalog?.roadmap ? { href: '#/roadmap', label: plainText(catalog.roadmap.title), kind: 'closing' } : null)

/** Where the introduction leads: the first chapter. */
export function afterIntro(catalog: Catalog | null): Onward | null {
  const first = chapters(catalog)[0]
  return first ? enter(first) : null
}

/**
 * Where a chapter leads when its talk is over: the next chapter, or after the last one the closing overview. The
 * scenarios of a chapter are not on this thread: the talk gives each of them one slide, and the presenter dives into
 * the question, the four parts or the demo when there is reason to.
 */
export function afterChapter(catalog: Catalog | null, groupId: string): Onward | null {
  const all = chapters(catalog)
  const at = all.findIndex((c) => c.id === groupId)
  if (at < 0) return null
  const next = all[at + 1]
  return next ? enter(next) : closing(catalog)
}

/** Where a scenario leads when the dive is over: back to the talk, in the chapter it belongs to. */
export function afterScenario(catalog: Catalog | null, scenarioId: string): Onward | null {
  const chapter = chapterOf(catalog, scenarioId)
  return chapter ? { href: chapterHref(chapter.id), label: `Terug naar het verhaal: hoofdstuk ${chapter.number}`, kind: 'chapter' } : null
}

/**
 * The address of a scenario for a side trip from the talk: part 1 without its question first, the demo, or the code
 * as a technical deep-dive (the audience screen then also shows the real names).
 */
export function diveHref(scenarioId: string, part: 'problem' | 'demo' | 'tech' = 'problem'): string {
  const id = encodeURIComponent(scenarioId)
  if (part === 'demo') return `#/s/${id}/demo`
  if (part === 'tech') return `#/s/${id}/code?from=story&tech=1`
  return `#/s/${id}/problem?from=story`
}

// ------------------------------------------------------------------ the time the talk takes
/** Used when a file does not say: the introduction, a chapter's opening, one slide per scenario, the closing overview. */
export const TALK_MINUTES = { intro: 10, opening: 3, topic: 4, closing: 10 } as const

export function chapterMinutes(c: CatalogGroup): number {
  return typeof c.minutes === 'number' && c.minutes > 0 ? c.minutes : TALK_MINUTES.opening + c.scenarios.length * TALK_MINUTES.topic
}

export interface StoryPlan {
  intro: number
  chapters: { id: string; minutes: number; start: number }[]
  closing: number
  total: number
}

/** The plan of the general talk in minutes: introduction, every chapter, the closing overview. */
export function storyPlan(catalog: Catalog | null): StoryPlan {
  const intro = catalog?.intro ? (catalog.intro.minutes ?? TALK_MINUTES.intro) : 0
  let at = intro
  const list = chapters(catalog).map((c) => {
    const minutes = chapterMinutes(c)
    const entry = { id: c.id, minutes, start: at }
    at += minutes
    return entry
  })
  const end = catalog?.roadmap ? TALK_MINUTES.closing : 0
  return { intro, chapters: list, closing: end, total: at + end }
}

/**
 * Where the plan says the talk should be at this point, in minutes from the start: `where` is the introduction, a
 * chapter or the closing overview, `done` how far into it (0 to 1).
 */
export function plannedAt(plan: StoryPlan, where: { kind: 'intro' } | { kind: 'chapter'; id: string } | { kind: 'closing' }, done: number): number {
  const part = Math.min(1, Math.max(0, done))
  if (where.kind === 'intro') return Math.round(plan.intro * part)
  if (where.kind === 'closing') return Math.round(plan.total - plan.closing + plan.closing * part)
  const c = plan.chapters.find((x) => x.id === where.id)
  return c ? Math.round(c.start + c.minutes * part) : 0
}
