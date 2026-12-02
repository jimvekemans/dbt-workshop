import { describe, expect, it } from 'vitest'
import { render } from '@testing-library/react'
import { TitleFrame } from './TitleFrame'
import { EvidencePair } from '../../components/EvidencePair'
import { pictureStart } from '../../lib/stage/beats'
import type { LiveEvidence, Visual } from '../../api/types'

const bars = { type: 'bars', title: 'Scans per dag', data: null } as unknown as LiveEvidence

describe('the audience screen uses the wall, not a poster', () => {
  it('draws a long title a size smaller, a chapter title of two words large', () => {
    const { container, rerender } = render(<TitleFrame title="Het team groeit" />)
    expect(container.querySelector('h1')).not.toHaveAttribute('data-long')
    rerender(<TitleFrame title="Nieuw scanformaat: overschakelen op een afgesproken dag" />)
    expect(container.querySelector('h1')).toHaveAttribute('data-long')
  })

  it('puts "Voor" and "Na" side by side on the audience screen, whatever the picture', () => {
    const { container, rerender } = render(<EvidencePair before={bars} after={<p>na</p>} side />)
    expect(container.querySelector('[data-layout]')).toHaveAttribute('data-layout', 'wide')
    // the page keeps its own choice: a chart is stacked there
    rerender(<EvidencePair before={bars} after={<p>na</p>} />)
    expect(container.querySelector('[data-layout]')).toHaveAttribute('data-layout', 'stack')
    // only the old picture: nothing to put beside it
    rerender(<EvidencePair before={bars} after={<p>na</p>} onlyBefore side />)
    expect(container.querySelector('[data-layout]')).toHaveAttribute('data-layout', 'stack')
  })

  it('lets a small picture grow well past its page size, a wide one less', () => {
    const flow = (n: number): Visual => ({ type: 'flow', nodes: Array.from({ length: n }, (_, i) => ({ id: `n${i}`, label: `N${i}`, state: 'ok' })), links: [] }) as unknown as Visual
    expect(pictureStart(flow(3))).toBeGreaterThan(2)
    expect(pictureStart(flow(6))).toBeLessThan(pictureStart(flow(3)))
    expect(pictureStart(flow(6))).toBeGreaterThanOrEqual(1.8)
  })
})
