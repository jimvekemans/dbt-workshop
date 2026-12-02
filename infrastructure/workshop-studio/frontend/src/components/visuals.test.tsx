import { describe, expect, it } from 'vitest'
import { render, screen } from '@testing-library/react'
import { FlowVisual } from './FlowVisual'
import { TimelineVisual } from './TimelineVisual'
import { CompareVisual } from './CompareVisual'
import { groupDays, visualTone } from '../lib/visual'
import type { FlowVisual as Flow, TimelineDay, TimelineVisual as Timeline, CompareVisual as Compare } from '../api/types'

const day = (label: string, state: TimelineDay['state'], note: string): TimelineDay => ({ label, state, note })
const days = [day('Mon', 'ok', '1,200 delivered'), day('Tue', 'ok', '1,100 delivered'), day('Wed', 'bad', '0 delivered'), day('Thu', 'bad', '0 delivered'), day('Fri', 'bad', '0 delivered'), day('Sat', 'warn', '0 delivered')]

describe('groupDays (phone: equal neighbouring days become one row)', () => {
  it('merges neighbours with the same state and note into "Wed tot Fri"', () => {
    const g = groupDays(days)
    expect(g.map((x) => x.label)).toEqual(['Mon', 'Tue', 'Wed tot Fri', 'Sat'])
    expect(g[2]).toMatchObject({ from: 2, to: 4, state: 'bad', note: '0 delivered' })
  })
  it('never merges across the marker', () => {
    expect(groupDays(days, 3).map((x) => x.label)).toEqual(['Mon', 'Tue', 'Wed tot Thu', 'Fri', 'Sat'])
  })
  it('treats an unknown state as idle', () => {
    expect(visualTone('weird')).toBe('idle')
    expect(visualTone('fix')).toBe('fix')
  })
})

describe('TimelineVisual', () => {
  const visual: Timeline = { type: 'timeline', days, marker: { after: 1, label: 'The format changes' }, caption: 'cap' }
  it('draws one column per day and one row per group, with the marker in both, and numbers per day', () => {
    const { container } = render(<TimelineVisual visual={visual} />)
    expect(container.querySelectorAll('ol')).toHaveLength(2)
    expect(container.querySelectorAll('ol')[0]!.querySelectorAll('li')).toHaveLength(6)
    expect(screen.getAllByText('The format changes')).toHaveLength(2)
    expect(container.querySelectorAll('[role="note"]')).toHaveLength(2)
    expect(screen.getAllByText('1,200 delivered')).toHaveLength(2)
    expect(screen.getByText('Wed tot Fri')).toBeInTheDocument()
  })
  it('says nothing for a fine day but names a problem', () => {
    render(<TimelineVisual visual={visual} />)
    expect(screen.queryByText('In orde')).toBeNull()
    expect(screen.getAllByText('Probleem').length).toBeGreaterThan(0)
  })
})

describe('FlowVisual', () => {
  const nodes = [
    { id: 'a', label: 'Source', state: 'ok' as const },
    { id: 'b', label: 'Check', state: 'fix' as const, note: 'Stops a bad file' },
    { id: 'c', label: 'Report', state: 'bad' as const },
    { id: 'd', label: 'Mystery', state: 'sparkly' as unknown as 'ok' },
  ]
  const visual: Flow = { type: 'flow', nodes, links: [['a', 'b'], ['b', 'c'], ['c', 'd']] }
  it('marks the fix with the words "De oplossing", a bad box with a status, and an ok box with nothing', () => {
    const { container } = render(<FlowVisual visual={visual} />)
    expect(screen.getByText('De oplossing')).toBeInTheDocument()
    expect(screen.getByText('Probleem')).toBeInTheDocument()
    expect(screen.queryByText('In orde')).toBeNull()
    const nodeEls = container.querySelectorAll('[data-state]')
    expect([...nodeEls].map((e) => e.getAttribute('data-state'))).toEqual(['ok', 'fix', 'bad', 'idle'])
  })
})

describe('CompareVisual', () => {
  const visual: Compare = {
    type: 'compare',
    left: { title: 'Nothing checks', items: ['a'], state: 'bad' },
    right: { title: 'A check runs', items: ['b'], state: 'ok' },
  }
  it('labels the sides "Zonder vangnet" and "Met vangnet"; the good side says Beter', () => {
    render(<CompareVisual visual={visual} />)
    expect(screen.getByText('Zonder vangnet')).toBeInTheDocument()
    expect(screen.getByText('Met vangnet')).toBeInTheDocument()
    expect(screen.getByText('Beter')).toBeInTheDocument()
    expect(screen.getByText('Probleem')).toBeInTheDocument()
    expect(screen.queryByText('In orde')).toBeNull()
  })
})

describe('partial reveal (audience screen)', () => {
  const flow: Flow = {
    type: 'flow',
    nodes: [{ id: 'a', label: 'One', state: 'ok' }, { id: 'b', label: 'Two', state: 'ok' }, { id: 'c', label: 'Three', state: 'ok' }],
    links: [['a', 'b'], ['b', 'c']],
    caption: 'cap',
  }
  const timeline: Timeline = { type: 'timeline', days, marker: { after: 1, label: 'The format changes' }, caption: 'cap' }
  const compare: Compare = { type: 'compare', left: { title: 'L', items: ['a'], state: 'bad' }, right: { title: 'R', items: ['b'], state: 'ok' }, caption: 'cap' }

  it('flow: later stages and the arrow into them are hidden but stay mounted; the newest is marked', () => {
    const { container } = render(<FlowVisual visual={flow} shown={2} showCaption={false} />)
    expect(screen.getByText('Three')).toBeInTheDocument()
    const nodes = container.querySelectorAll('ol > li > div')
    expect([...nodes].map((n) => n.hasAttribute('data-hidden'))).toEqual([false, false, true])
    // connector 0 (into stage 1) is shown, connector 1 (into stage 2) is not
    const links = container.querySelectorAll('ol > li > span[aria-hidden="true"]')
    expect([...links].map((l) => l.hasAttribute('data-hidden'))).toEqual([false, true])
    expect(container.querySelectorAll('[data-new]')).toHaveLength(2) // stage 1 and the arrow into it
    expect(container.querySelector('figcaption')!.hasAttribute('data-hidden')).toBe(true)
  })
  it('flow: a box holds only its header; its note stands under it and comes after every box, stage by stage', () => {
    const noted: Flow = { ...flow, nodes: flow.nodes.map((n, i) => (i === 1 ? n : { ...n, note: `Note ${n.label}` })) }
    const notes = (c: HTMLElement) => [...c.querySelectorAll('ol > li > div > div')].flatMap((item) => {
      const note = item.lastElementChild
      return note && note.textContent?.startsWith('Note') ? [{ hidden: note.hasAttribute('data-hidden'), fresh: note.hasAttribute('data-new') }] : []
    })
    // the note is not inside the box
    const { container, rerender } = render(<FlowVisual visual={noted} />)
    const box = [...container.querySelectorAll('[data-state]')].find((b) => b.textContent?.includes('One'))!
    expect(box.textContent).not.toContain('Note One')
    expect(notes(container)).toEqual([{ hidden: false, fresh: false }, { hidden: false, fresh: false }])
    // three boxes first: no note yet
    rerender(<FlowVisual visual={noted} shown={3} />)
    expect(notes(container)).toEqual([{ hidden: true, fresh: false }, { hidden: true, fresh: false }])
    // then the notes, in the order of the stages that have one
    rerender(<FlowVisual visual={noted} shown={4} />)
    expect(notes(container)).toEqual([{ hidden: false, fresh: true }, { hidden: true, fresh: false }])
    expect(container.querySelectorAll('ol > li > div[data-new]')).toHaveLength(0)
    rerender(<FlowVisual visual={noted} shown={5} />)
    expect(notes(container)).toEqual([{ hidden: false, fresh: false }, { hidden: false, fresh: true }])
  })
  it('timeline: both lists follow the groups, the marker appears with the group after it', () => {
    // groups: Mon | Tue | Wed tot Fri | Sat (the marker sits after Tue)
    const { container, rerender } = render(<TimelineVisual visual={timeline} shown={3} />)
    const state = () => ({
      cols: [...container.querySelectorAll('ol')[0]!.querySelectorAll('li > div[data-state]')].map((d) => d.hasAttribute('data-hidden')),
      rows: [...container.querySelectorAll('ol')[1]!.querySelectorAll('li > div[data-state]')].map((d) => d.hasAttribute('data-hidden')),
      markers: [...container.querySelectorAll('[role="note"]')].map((m) => m.hasAttribute('data-hidden')),
    })
    expect(state()).toEqual({ cols: [false, false, false, false, false, true], rows: [false, false, false, true], markers: [false, false] })
    rerender(<TimelineVisual visual={timeline} shown={2} />)
    expect(state()).toEqual({ cols: [false, false, true, true, true, true], rows: [false, false, true, true], markers: [true, true] })
    expect(screen.getAllByText('1,200 delivered')).toHaveLength(2)
  })
  it('compare: left first, then right', () => {
    const { container, rerender } = render(<CompareVisual visual={compare} shown={0} />)
    expect([...container.querySelectorAll('section')].map((x) => x.hasAttribute('data-hidden'))).toEqual([true, true])
    rerender(<CompareVisual visual={compare} shown={1} />)
    expect([...container.querySelectorAll('section')].map((x) => x.hasAttribute('data-hidden'))).toEqual([false, true])
    expect(container.querySelectorAll('[data-new]')).toHaveLength(1)
  })
  it('without the props nothing is hidden or marked', () => {
    for (const ui of [<FlowVisual key="f" visual={flow} />, <TimelineVisual key="t" visual={timeline} />, <CompareVisual key="c" visual={compare} />]) {
      const { container, unmount } = render(ui)
      expect(container.querySelectorAll('[data-hidden], [data-new]')).toHaveLength(0)
      unmount()
    }
  })
})
