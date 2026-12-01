import type { Catalog, PartId } from '../../api/types'
import type { Route } from '../router'
import { isPart } from '../router'
import { isWaiting, itemKey, quizItems } from '../quiz'
import type { QuizItem, QuizState } from '../quiz'

/**
 * What the presenter is looking at, as the audience screen needs to know it. Two addresses of the same page are the
 * same screen: `?from=` and `?step=` of a scenario address do not make another one (`focus` only says where to start).
 */
export type Screen =
  | { kind: 'home' }
  | { kind: 'quiz' }
  | { kind: 'roadmap' }
  | { kind: 'intro' }
  | { kind: 'chapter'; id: string }
  | { kind: 'question'; id: string; step: string | null }
  | { kind: 'part'; id: string; part: PartId; focus: string | null; /** opened as a technical deep-dive */ tech?: boolean }

/**
 * The question a scenario opens with instead of its part 1: it has one, it was not asked or skipped yet, the opening
 * switch is on and the visitor did not come through a related link. `ScenarioPage` redirects to it; the audience screen
 * must never show part 1 ahead of it.
 */
export function openingQuestion(route: Route, catalog: Catalog | null, quiz: QuizState): QuizItem | null {
  if (route.name !== 'scenario' || route.part !== 'problem' || route.from || !quiz.opening) return null
  const opener = quizItems(catalog).find((i) => i.key === itemKey(route.id)) ?? null
  return opener && isWaiting(quiz, opener.key) ? opener : null
}

/**
 * The screen an address stands for, or null when it cannot be said yet: the catalog is still loading (part 1 may turn
 * out to open with a question) or the address is no page that the room should follow.
 */
export function resolveScreen(route: Route, catalog: Catalog | null, quiz: QuizState): Screen | null {
  switch (route.name) {
    case 'home':
      return { kind: 'home' }
    case 'quiz':
      return { kind: 'quiz' }
    case 'roadmap':
      return { kind: 'roadmap' }
    case 'intro':
      return { kind: 'intro' }
    case 'chapter':
      return { kind: 'chapter', id: route.id }
    case 'question':
      return { kind: 'question', id: route.id, step: route.step ?? null }
    case 'scenario': {
      if (route.repair) return null
      if (route.part === 'problem' && !route.from) {
        if (!catalog) return null
        const opener = openingQuestion(route, catalog, quiz)
        if (opener) return { kind: 'question', id: opener.scenarioId, step: null }
      }
      return { kind: 'part', id: route.id, part: route.part, focus: route.part === 'demo' ? (route.step ?? null) : null, ...(route.tech ? { tech: true } : {}) }
    }
    default:
      return null
  }
}

/** One short string per screen: what is kept in the shared position. */
export function screenKey(s: Screen): string {
  switch (s.kind) {
    case 'question':
      return `q:${itemKey(s.id, s.step)}`
    case 'part':
      return `s:${s.id}/${s.part}`
    case 'chapter':
      return `c:${s.id}`
    default:
      return s.kind
  }
}

export function parseScreenKey(key: string): Screen | null {
  if (key === 'home' || key === 'quiz' || key === 'roadmap' || key === 'intro') return { kind: key }
  if (key.startsWith('q:')) {
    const [id, step] = key.slice(2).split('/')
    return id ? { kind: 'question', id, step: step || null } : null
  }
  if (key.startsWith('c:')) return key.length > 2 ? { kind: 'chapter', id: key.slice(2) } : null
  if (key.startsWith('s:')) {
    const [id, part] = key.slice(2).split('/')
    return id && isPart(part) ? { kind: 'part', id, part, focus: null } : null
  }
  return null
}
