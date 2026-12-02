import { describe, expect, it, vi } from 'vitest'
import { act, fireEvent, screen, waitFor } from '@testing-library/react'
import type { AskReply, Catalog } from '../api/types'
import { CATALOG } from '../dev/mockContent'
import { mount } from '../test/harness'
import { rememberAsk } from '../lib/ask'
import { AskClaude } from './AskClaude'

const first = CATALOG.groups[0]!.scenarios[0]!
const reply: AskReply = {
  source: 'claude',
  answer: 'Dat zit op één plaats.',
  note: null,
  suggestions: [{ kind: 'scenario', id: first.id, step: '', why: 'Hier wordt het getoond.', start: 'demo' }],
}
const withClaude: Catalog = { ...CATALOG, ask: { claude: true, model: 'claude-opus-5-5' } }

describe('AskClaude', () => {
  it('asks, lists where to go, marks the best way in and closes on a press', async () => {
    rememberAsk({ question: '', reply: null })
    const onClose = vi.fn()
    const view = mount(<AskClaude open onClose={onClose} here="some-scenario" />, undefined, withClaude)
    vi.mocked(view.backend.ask).mockResolvedValue(reply)
    await screen.findByText(/Claude kent elk scenario/)
    const input = screen.getByLabelText('Je vraag')
    fireEvent.change(input, { target: { value: 'excludes in de nacht' } })
    await act(async () => {
      fireEvent.submit(input.closest('form')!)
    })
    expect(view.backend.ask).toHaveBeenCalledWith('excludes in de nacht', 'some-scenario')
    expect(await screen.findByText('Dat zit op één plaats.')).toBeTruthy()
    expect(screen.getByText('Hier wordt het getoond.')).toBeTruthy()
    const demo = screen.getByRole('link', { name: 'Demo' })
    expect(demo.getAttribute('href')).toBe(`#/s/${first.id}/demo`)
    expect(demo.hasAttribute('data-primary')).toBe(true)
    expect(screen.getByRole('link', { name: 'Scenario' }).hasAttribute('data-primary')).toBe(false)
    fireEvent.click(demo)
    expect(onClose).toHaveBeenCalled()
  })

  it('brings the last answer back, and asks a question handed over at once', async () => {
    rememberAsk({ question: 'vorige vraag', reply })
    const view = mount(<AskClaude open onClose={() => undefined} here={null} />, undefined, withClaude)
    expect(await screen.findByText('Dat zit op één plaats.')).toBeTruthy()
    expect((screen.getByLabelText('Je vraag') as HTMLInputElement).value).toBe('vorige vraag')
    expect(view.backend.ask).not.toHaveBeenCalled()
    view.unmount()

    const next = mount(<AskClaude open onClose={() => undefined} here={null} initial="dbtignore" />)
    await waitFor(() => expect(next.backend.ask).toHaveBeenCalledWith('dbtignore', null))
    // without Claude the box says what it does instead, and an empty answer says how to search
    expect(await screen.findByText(/zoekt op trefwoord/)).toBeTruthy()
    expect(await screen.findByText(/Niets gevonden voor “dbtignore”/)).toBeTruthy()
  })

  it('says so when the studio cannot be reached', async () => {
    rememberAsk({ question: '', reply: null })
    const again = mount(<AskClaude open onClose={() => undefined} here={null} />)
    vi.mocked(again.backend.ask).mockRejectedValue(new Error('De Studio is nu niet bereikbaar.'))
    fireEvent.change(screen.getByLabelText('Je vraag'), { target: { value: 'iets' } })
    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: 'Vraag' }))
    })
    expect((await screen.findByRole('alert')).textContent).toContain('niet bereikbaar')
  })
})
