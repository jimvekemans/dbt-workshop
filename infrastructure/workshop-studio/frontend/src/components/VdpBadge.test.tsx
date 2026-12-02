import { describe, expect, it } from 'vitest'
import { render, screen } from '@testing-library/react'
import { VdpBadge, VdpLine } from './VdpBadge'
import { ScenarioCard } from './ScenarioCard'
import { stagesLine, vdpNote } from '../lib/vdp'
import { chapterBeats } from '../lib/stage/beats'
import { buildRoadmap } from '../lib/roadmap'
import { CATALOG, withIdeas } from '../dev/mockContent'
import { withFlowAndRoadmap, withVdp } from '../dev/mockFlow'
import type { Catalog, CatalogScenario } from '../api/types'

const plain: Catalog = withIdeas(withFlowAndRoadmap(CATALOG, () => true))
const marked: Catalog = withVdp(plain)
const entry = (c: Catalog, id: string): CatalogScenario => c.groups.flatMap((g) => g.scenarios).find((s) => s.id === id)!

describe('the mark at the client ("Bij VDAB")', () => {
  it('says each of the three marks in words, with its own shape', () => {
    render(
      <>
        <VdpBadge mark="as_is" />
        <VdpBadge mark="partial" />
        <VdpBadge mark="missing" />
      </>,
    )
    expect(screen.getByText('Bij VDAB: zo in gebruik').closest('[data-vdp]')).toHaveAttribute('data-vdp', 'as_is')
    expect(screen.getByText('Bij VDAB: deels').closest('[data-vdp]')).toHaveAttribute('data-vdp', 'partial')
    expect(screen.getByText('Bij VDAB: nog niet').closest('[data-vdp]')).toHaveAttribute('data-vdp', 'missing')
  })

  it('draws nothing without a known mark', () => {
    const { container } = render(
      <>
        <VdpBadge mark={null} />
        <VdpBadge mark="somewhat" />
        <VdpLine mark={undefined} note="A note without a mark." />
      </>,
    )
    expect(container.innerHTML).toBe('')
  })

  it('puts the note next to the badge, and the note in the tooltip of a lone badge', () => {
    render(<VdpLine mark="partial" note="Enkel op de laptop van de developer." />)
    expect(screen.getByText('Enkel op de laptop van de developer.')).toBeInTheDocument()
    render(<VdpBadge mark="partial" title="Zonder data." />)
    expect(screen.getAllByText('Bij VDAB: deels')[1]!.closest('[data-vdp]')).toHaveAttribute('title', 'Zonder data.')
  })

  it('counts the stages of a flow by their mark', () => {
    expect(stagesLine([{ vdp: 'as_is' }, { vdp: 'partial' }, { vdp: null }, { vdp: 'as_is' }, { vdp: 'missing' }]))
      .toBe('2 van 4 stappen zo in gebruik, 1 deels, 1 nog niet.')
    expect(stagesLine([{ vdp: 'missing' }])).toBe('1 van 1 stap nog niet.')
    expect(stagesLine([{ vdp: 'partial' }, { vdp: 'missing' }])).toBe('1 van 2 stappen deels, 1 nog niet.')
    expect(stagesLine([{}, { vdp: null }])).toBeNull()
    expect(vdpNote({ kind: 'flow', steps: [{ vdp: 'as_is' }, { vdp: 'as_is' }] })).toBe('2 van 2 stappen zo in gebruik.')
    expect(vdpNote({ kind: 'scenario', vdp_note: 'Eigen notitie.', steps: [{ vdp: 'as_is' }] })).toBe('Eigen notitie.')
  })

  it('takes the place of the status badge on a home tile', () => {
    const before = render(<ul><ScenarioCard s={entry(plain, 'switchover-date')} number={1} /></ul>)
    expect(before.container.querySelector('[data-status]')).not.toBeNull()
    expect(before.container.querySelector('[data-vdp]')).toBeNull()
    before.unmount()
    const { container } = render(<ul><ScenarioCard s={entry(marked, 'switchover-date')} number={1} /></ul>)
    expect(container.querySelector('[data-status]')).toBeNull()
    expect(container.querySelector('[data-vdp]')).toHaveAttribute('data-vdp', 'partial')
    expect(container.querySelector('[data-vdp]')!.getAttribute('title')).toContain('omschakeldag')
  })

  it('is the last press of a topic slide, and only when the scenario has a mark', () => {
    const group = marked.groups.find((g) => g.scenarios.some((s) => s.id === 'switchover-date'))!
    const ids = chapterBeats(marked, group.id).map((b) => b.id)
    const own = ids.filter((id) => id.startsWith('t:switchover-date'))
    expect(own[own.length - 1]).toBe('t:switchover-date:vdp')
    expect(chapterBeats(plain, group.id).some((b) => b.id.endsWith(':vdp'))).toBe(false)
  })

  it('marks a row of the closing overview that is only partly there', () => {
    const rows = buildRoadmap(marked).sections.flatMap((s) => s.groups.flatMap((g) => g.blocks.flatMap((b) => b.rows)))
    expect(rows.find((r) => r.scenarioId === 'switchover-date')).toMatchObject({ vdp: 'partial', vdpNote: expect.stringContaining('omschakeldag') })
    expect(rows.find((r) => r.scenarioId === 'right-keys-only')?.vdp).toBe('missing')
  })
})
