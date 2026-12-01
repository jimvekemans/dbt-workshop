import { describe, expect, it } from 'vitest'
import { render } from '@testing-library/react'
import { TermProvider } from '../../components/Term'
import { CATALOG, SCENARIOS } from '../../dev/mockContent'
import { beatsFor, stageView } from '../../lib/stage/beats'
import type { Beat } from '../../lib/stage/beats'
import { plainText } from '../../lib/glossary'
import type { Scenario } from '../../api/types'
import { IdeaPart } from '../IdeaPart'
import { ProblemPart } from '../ProblemPart'
import { IdeaFrame } from './IdeaFrame'
import { ProblemFrame } from './ProblemFrame'

const ids = Object.keys(SCENARIOS)
const beatsOf = (sc: Scenario, part: 'problem' | 'idea'): Beat[] => beatsFor({ kind: 'part', id: sc.id, part, focus: null }, CATALOG, sc)

/** The text of everything that is not hidden in place (`data-hidden` keeps its place on screen but is not visible). */
const visibleText = (root: HTMLElement) => {
  const clone = root.cloneNode(true) as HTMLElement
  clone.querySelectorAll('[data-hidden]').forEach((n) => n.remove())
  return clone.textContent ?? ''
}
const within = (text: string, needle: string) => plainText(needle).trim() !== '' && text.includes(plainText(needle).trim())

function renderFrame(sc: Scenario, part: 'problem' | 'idea', beats: Beat[], at: number) {
  const view = stageView(beats, at)
  const ui = part === 'problem' ? <ProblemFrame scenario={sc} view={view} /> : <IdeaFrame scenario={sc} view={view} />
  return render(<TermProvider glossary={CATALOG.glossary}>{ui}</TermProvider>)
}

describe.each(ids)('%s on the audience screen', (id) => {
  const sc = SCENARIOS[id]!

  it('problem: the story never shows, and nothing of a later beat is visible', () => {
    const beats = beatsOf(sc, 'problem')
    expect(beats.length).toBeGreaterThan(1)
    for (let at = 0; at < beats.length; at += 1) {
      const { container, unmount } = renderFrame(sc, 'problem', beats, at)
      const text = visibleText(container)
      const frame = beats[at]!.frame
      expect(text, `story at beat ${at}`).not.toContain(plainText(sc.problem.story).slice(0, 60))
      if (frame === 'picture') {
        expect(container.querySelector('[data-reality]')).toBeNull()
        expect(text).not.toContain('Wat het kost')
        const pieces = beats.slice(0, at + 1).filter((b) => b.id.startsWith('visual:')).length
        if (pieces === 0) expect(container.querySelector('figure')).toBeNull()
        if (!beats.slice(0, at + 1).some((b) => b.id === 'caption') && sc.problem.visual.caption) expect(within(text, sc.problem.visual.caption)).toBe(false)
      } else {
        expect(text).toContain('Wat het kost')
        const real = sc.reality?.trim()
        if (real && beats[at]!.id !== 'reality') expect(container.querySelector('[data-reality]')).toBeNull()
        if (beats[at]!.id === 'reality') expect(container.querySelector('[data-reality]')).not.toBeNull()
      }
      unmount()
    }
  })

  it('idea: later points and later pieces of the picture are not visible', () => {
    const beats = beatsOf(sc, 'idea')
    for (let at = 0; at < beats.length; at += 1) {
      const { container, unmount } = renderFrame(sc, 'idea', beats, at)
      const text = visibleText(container)
      const b = beats[at]!
      if (b.frame === 'points') {
        const reached = beats.slice(0, at + 1).filter((x) => x.id.startsWith('point:')).length
        expect(container.querySelectorAll('li')).toHaveLength(reached)
        sc.idea.points.forEach((p, i) => {
          if (i >= reached) expect(within(text, p) && !sc.idea.points.slice(0, reached).some((q) => q.includes(p))).toBe(false)
        })
        expect(container.querySelector('figure')).toBeNull()
      } else {
        expect(container.querySelector('figure')).not.toBeNull()
        if (!beats.slice(0, at + 1).some((x) => x.id === 'caption') && sc.idea.visual.caption) expect(within(text, sc.idea.visual.caption)).toBe(false)
      }
      unmount()
    }
  })

  it.each(['problem', 'idea'] as const)('%s page: the blocks it marks are the blocks of the beats, both ways', (part) => {
    const beats = beatsOf(sc, part)
    const ui = part === 'problem' ? <ProblemPart scenario={sc} /> : <IdeaPart scenario={sc} />
    const { container } = render(<TermProvider glossary={CATALOG.glossary}>{ui}</TermProvider>)
    const marked = [...container.querySelectorAll('[data-beat-block]')].map((e) => e.getAttribute('data-beat-block')!)
    expect(new Set(marked)).toEqual(new Set(beats.map((b) => b.block)))
    expect(marked).toHaveLength(new Set(marked).size)
  })
})
