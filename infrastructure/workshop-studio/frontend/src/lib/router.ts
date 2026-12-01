import { useSyncExternalStore } from 'react'
import type { PartId } from '../api/types'

export const PARTS: { id: PartId; name: string }[] = [
  { id: 'problem', name: 'Wat loopt er mis' },
  { id: 'idea', name: 'Het idee' },
  { id: 'code', name: 'De code' },
  { id: 'demo', name: 'Live demo' },
]

/** The one way a part is written everywhere (stepper, page heading, Back / Next): "Deel 2 · Het idee". */
export function partTitle(id: PartId): string {
  const i = PARTS.findIndex((p) => p.id === id)
  return `Deel ${i + 1} · ${PARTS[i]?.name ?? ''}`
}

export type Route =
  | { name: 'home' }
  /** The introduction: what the presenter tells before the first scenario. */
  | { name: 'intro' }
  /** The opening of a chapter (a group of scenarios): the moment of growth, why it hurts, what was built for it. */
  | { name: 'chapter'; id: string }
  /** The closing overview: what is in place today and what comes next. */
  | { name: 'roadmap' }
  /** A hash that is no page of this app: the app shows the start page and says so. */
  | { name: 'unknown' }
  /** The quiz: every question for the room, the route the presenter picked and the time it takes. */
  | { name: 'quiz' }
  /** The audience screen: a second window that shows only what the presenter is talking about (see lib/stage). */
  | { name: 'stage' }
  /** One question for the room: of a scenario, or of one step of it. */
  | { name: 'question'; id: string; step?: string }
  /** `repair`: the part in the link was missing or wrong, so the address should be replaced by the part-1 address. `from`: the scenario the visitor came from (a related link). `step`: the demo step to scroll to (a link from a question). */
  | { name: 'scenario'; id: string; part: PartId; repair?: true; from?: string; step?: string; /** A technical deep-dive: the audience screen also shows the real names (file, macro, flag). */ tech?: true }

export function isPart(x: string | undefined): x is PartId {
  return x === 'problem' || x === 'idea' || x === 'code' || x === 'demo'
}

export function parseHash(hash: string): Route {
  const [path = '', query = ''] = hash.replace(/^#\/?/, '').split('?')
  const seg = path.split('/').filter(Boolean)
  if (seg.length === 0) return { name: 'home' }
  if (seg[0] === 'roadmap' && seg.length === 1) return { name: 'roadmap' }
  if (seg[0] === 'intro' && seg.length === 1) return { name: 'intro' }
  if (seg[0] === 'c' && seg[1] && seg.length === 2) return { name: 'chapter', id: decodeURIComponent(seg[1]) }
  if (seg[0] === 'quiz' && seg.length === 1) return { name: 'quiz' }
  if (seg[0] === 'stage' && seg.length === 1) return { name: 'stage' }
  if (seg[0] === 'quiz' && seg[1] && seg.length <= 3) {
    return { name: 'question', id: decodeURIComponent(seg[1]), ...(seg[2] ? { step: decodeURIComponent(seg[2]) } : {}) }
  }
  if (seg[0] === 's' && seg[1]) {
    const part = seg[2]
    const params = new URLSearchParams(query)
    const from = params.get('from')
    const step = params.get('step')
    return {
      name: 'scenario',
      id: decodeURIComponent(seg[1]),
      part: isPart(part) ? part : 'problem',
      ...(isPart(part) ? {} : { repair: true as const }),
      ...(from ? { from } : {}),
      ...(step ? { step } : {}),
      ...(params.get('tech') ? { tech: true as const } : {}),
    }
  }
  return { name: 'unknown' }
}

export function toHash(route: Route): string {
  if (route.name === 'roadmap') return '#/roadmap'
  if (route.name === 'intro') return '#/intro'
  if (route.name === 'chapter') return `#/c/${encodeURIComponent(route.id)}`
  if (route.name === 'quiz') return '#/quiz'
  if (route.name === 'stage') return '#/stage'
  if (route.name === 'question') return `#/quiz/${encodeURIComponent(route.id)}${route.step ? `/${encodeURIComponent(route.step)}` : ''}`
  if (route.name !== 'scenario') return '#/'
  return `#/s/${encodeURIComponent(route.id)}/${route.part}${route.step ? `?step=${encodeURIComponent(route.step)}` : ''}`
}

export function navigate(route: Route): void {
  const next = toHash(route)
  if (window.location.hash !== next) window.location.hash = next
}

export function partIndex(part: PartId): number {
  return PARTS.findIndex((p) => p.id === part)
}

function subscribe(cb: () => void): () => void {
  window.addEventListener('hashchange', cb)
  return () => window.removeEventListener('hashchange', cb)
}
const snapshot = () => window.location.hash

export function useRoute(): Route {
  const hash = useSyncExternalStore(subscribe, snapshot, () => '')
  return parseHash(hash)
}
