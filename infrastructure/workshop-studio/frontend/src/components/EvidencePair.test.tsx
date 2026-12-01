import { describe, expect, it } from 'vitest'
import { render, screen } from '@testing-library/react'
import { EvidencePair } from './EvidencePair'
import type { LiveEvidence } from '../api/types'

const before = { type: 'number', title: 'Old', data: { value: 3, unit: 'days' } } as unknown as LiveEvidence

describe('EvidencePair', () => {
  it('draws "Voor" and "Na", the old picture inert, small pictures side by side', () => {
    const { container } = render(<EvidencePair before={before} after={<p>new picture</p>} />)
    expect(screen.getByRole('group', { name: 'Voor' })).toBeInTheDocument()
    expect(screen.getByRole('group', { name: 'Na' })).toHaveTextContent('new picture')
    expect(container.querySelector('[inert]')).not.toBeNull()
    expect(container.firstElementChild).toHaveAttribute('data-layout', 'side')
  })
  it('stacks big pictures', () => {
    const { container } = render(<EvidencePair before={{ ...before, type: 'bars' }} after={null} />)
    expect(container.firstElementChild).toHaveAttribute('data-layout', 'stack')
  })
  it('draws only "Voor" when asked', () => {
    render(<EvidencePair before={before} after={<p>new picture</p>} onlyBefore />)
    expect(screen.getByText('Voor')).toBeInTheDocument()
    expect(screen.queryByText('Na')).toBeNull()
    expect(screen.queryByText('new picture')).toBeNull()
  })
})
