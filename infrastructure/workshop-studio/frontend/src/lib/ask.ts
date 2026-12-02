import type { AskReply, AskSuggestion, Catalog } from '../api/types'
import { plainText } from './glossary'
import { chapterHref, chapterOf, chapters, diveHref } from './story'
import { findCatalogScenario } from './store'

/**
 * The ask box ("Vraag het aan Claude"): the backend answers with ids, this turns each of them into what the presenter
 * presses: a title, where it sits in the talk, and the ways in (the question for the room, the scenario, the demo,
 * the code), with the one that fits the question best marked.
 */
export type AskWay = 'question' | 'scenario' | 'demo' | 'tech' | 'page'

export interface AskLink {
  way: AskWay
  label: string
  href: string
  title?: string
}

export interface AskItem {
  key: string
  title: string
  /** Where it sits: "Hoofdstuk 3 · flow", "Stap van “...”". */
  context: string
  why: string
  /** The real names behind it, for the presenter. */
  tech: string | null
  minutes: number | null
  links: AskLink[]
  /** Index in `links` of the way in that fits the question best. */
  primary: number
}

export function askItem(catalog: Catalog | null, s: AskSuggestion): AskItem | null {
  const item = (title: string, context: string, links: AskLink[], extra: Partial<AskItem> = {}): AskItem => {
    const wanted = links.findIndex((l) => l.way === s.start)
    return { key: `${s.kind}/${s.id}/${s.step}`, title, context, why: s.why, tech: null, minutes: null, links, primary: Math.max(0, wanted), ...extra }
  }
  if (s.kind === 'intro') return catalog?.intro ? item(plainText(catalog.intro.title), 'De inleiding', [{ way: 'page', label: 'Open de inleiding', href: '#/intro' }]) : null
  if (s.kind === 'quiz') return item('De quiz', 'Alle vragen aan de zaal', [{ way: 'page', label: 'Open de quiz', href: '#/quiz' }])
  if (s.kind === 'roadmap') return catalog?.roadmap ? item(plainText(catalog.roadmap.title), 'Het slotoverzicht', [{ way: 'page', label: 'Open het slotoverzicht', href: '#/roadmap' }]) : null
  if (s.kind === 'chapter') {
    const c = chapters(catalog).find((x) => x.id === s.id)
    return c ? item(plainText(c.title), `Hoofdstuk ${c.number} van ${c.total}`, [{ way: 'page', label: 'Open het hoofdstuk', href: chapterHref(c.id) }]) : null
  }
  const sc = findCatalogScenario(catalog, s.id)
  if (!sc) return null
  const chapter = chapterOf(catalog, sc.id)
  const id = encodeURIComponent(sc.id)
  const where = chapter ? `Hoofdstuk ${chapter.number}: ${plainText(chapter.title)}` : ''
  if (s.kind === 'scenario') {
    const links: AskLink[] = [
      ...(sc.quiz ? [{ way: 'question' as const, label: 'Vraag', href: `#/quiz/${id}`, title: plainText(sc.quiz.question) }] : []),
      { way: 'scenario', label: 'Scenario', href: diveHref(sc.id) },
      { way: 'demo', label: 'Demo', href: diveHref(sc.id, 'demo') },
      { way: 'tech', label: 'Techniek', href: diveHref(sc.id, 'tech'), title: 'De echte regels, met hun namen' },
    ]
    const flow = sc.kind === 'flow' ? ` · flow van ${sc.steps?.length ?? 0} stappen` : ''
    return item(plainText(sc.title), `${where}${flow}`, links, { tech: sc.tech?.length ? sc.tech.join(' · ') : null, minutes: sc.minutes })
  }
  const st = (sc.steps ?? []).find((x) => x.id === s.step)
  if (!st) return null
  const step = encodeURIComponent(st.id)
  const links: AskLink[] = [
    ...(st.quiz ? [{ way: 'question' as const, label: 'Vraag', href: `#/quiz/${id}/${step}`, title: plainText(st.quiz.question) }] : []),
    { way: 'demo', label: 'Live', href: `#/s/${id}/demo?step=${step}`, title: 'De demo, bij deze stap' },
    { way: 'scenario', label: 'De hele flow', href: diveHref(sc.id) },
    { way: 'tech', label: 'Techniek', href: diveHref(sc.id, 'tech'), title: 'De echte regels, met hun namen' },
  ]
  return item(plainText(st.feature ?? st.title), `Stap van “${plainText(sc.title)}”`, links, { tech: st.tech ?? null })
}

export const askItems = (catalog: Catalog | null, reply: AskReply | null): AskItem[] =>
  (reply?.suggestions ?? []).flatMap((s) => askItem(catalog, s) ?? [])

// ------------------------------------------------------------------ the last question stays while the app is open
export interface AskMemory {
  question: string
  reply: AskReply | null
}
let memory: AskMemory = { question: '', reply: null }
export const recallAsk = (): AskMemory => memory
export const rememberAsk = (next: AskMemory): void => {
  memory = next
}
