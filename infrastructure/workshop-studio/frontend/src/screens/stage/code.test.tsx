import { describe, expect, it } from 'vitest'
import { render } from '@testing-library/react'
import { CodePart } from '../CodePart'
import { CodeFrame } from './CodeFrame'
import { PlainTerms, TermProvider } from '../../components/Term'
import { CATALOG, SCENARIOS } from '../../dev/mockContent'
import { plainText } from '../../lib/glossary'
import { beatsFor, stageView } from '../../lib/stage/beats'

const withCode = Object.entries(SCENARIOS).filter(([, s]) => s.code.length > 0)
const wrap = (node: React.ReactNode) => (
  <TermProvider glossary={CATALOG.glossary ?? {}}>
    <PlainTerms>{node}</PlainTerms>
  </TermProvider>
)

describe('part 3 on the audience screen', () => {
  it.each(withCode)('%s: one note at a time, no path, no GitLab, the lit line is the noted one', (id, scenario) => {
    const beats = beatsFor({ kind: 'part', id, part: 'code', focus: null }, CATALOG, scenario)
    expect(beats.length).toBeGreaterThan(0)
    beats.forEach((beat, at) => {
      const { container, unmount } = render(wrap(<CodeFrame scenario={scenario} view={stageView(beats, at)} />))
      const bi = Number(beat.frame.split(':')[1])
      const b = scenario.code[bi]!
      const noted = b.lines.filter((l) => l.note)
      const m = /:note:(\d+)$/.exec(beat.id)
      // the notes that only hold the room (out of sight, not read out) do not count
      const seen = container.cloneNode(true) as HTMLElement
      seen.querySelectorAll('[data-ghost]').forEach((e) => e.remove())
      const shown = noted.filter((l) => seen.textContent!.includes(plainText(l.note!)))
      const lit = container.querySelectorAll('[data-lit]')
      if (m) {
        const k = Number(m[1])
        expect(shown.map((l) => l.note)).toEqual([noted[k - 1]!.note])
        expect(lit).toHaveLength(1)
        expect(lit[0]!.getAttribute('data-note')).toBe(String(k))
        expect(lit[0]!.textContent).toContain(String(noted[k - 1]!.n))
      } else {
        expect(shown).toHaveLength(0)
        expect(lit).toHaveLength(0)
      }
      expect(container.textContent).not.toContain(b.file)
      expect(container.textContent).not.toContain('GitLab')
      unmount()
    })
  })

  it.each(withCode)('%s: the blocks marked on the presenter page are the blocks of the beats', (id, scenario) => {
    const beats = beatsFor({ kind: 'part', id, part: 'code', focus: null }, CATALOG, scenario)
    const { container } = render(wrap(<CodePart scenario={scenario} />))
    const marked = new Set([...container.querySelectorAll('[data-beat-block]')].map((e) => e.getAttribute('data-beat-block')))
    expect(marked).toEqual(new Set(beats.map((b) => b.block)))
  })
})
