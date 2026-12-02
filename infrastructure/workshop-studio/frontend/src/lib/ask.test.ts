import { describe, expect, it } from 'vitest'
import type { Catalog } from '../api/types'
import { askItem, askItems } from './ask'

const quiz = { situation: 's', question: 'Wat doe je?', options: [], minutes: 2 }
const catalog = {
  glossary: {},
  roadmap: null,
  intro: null,
  groups: [
    {
      id: 'daily', title: 'Het moet elke nacht draaien', blurb: '', scenarios: [
        { id: 'skip', title: 'Eén [[feed]] overslaan', promise: 'p', minutes: 4, environment: 'dev', related: [], recorded: true, tech: ['dbt_daily_load_dbtignore'], quiz },
        {
          id: 'night', kind: 'flow', title: 'De nacht', promise: 'p', minutes: 20, environment: 'dev', related: [], recorded: true,
          steps: [{ id: 'leave_out', title: 'Stap', feature: 'Een tabel weglaten', status: 'today', tech: '--exclude', quiz }, { id: 'all', title: 'Alles aan' }],
        },
      ],
    },
  ],
} as unknown as Catalog

describe('the ask box: from ids to buttons', () => {
  it('gives a scenario its four ways in and marks the one that fits', () => {
    const it1 = askItem(catalog, { kind: 'scenario', id: 'skip', step: '', why: 'w', start: 'tech' })!
    expect(it1.title).toBe('Eén feed overslaan')
    expect(it1.context).toBe('Hoofdstuk 1: Het moet elke nacht draaien')
    expect(it1.links.map((l) => [l.label, l.href])).toEqual([
      ['Vraag', '#/quiz/skip'],
      ['Scenario', '#/s/skip/problem?from=story'],
      ['Demo', '#/s/skip/demo'],
      ['Techniek', '#/s/skip/code?from=story&tech=1'],
    ])
    expect(it1.links[it1.primary]!.label).toBe('Techniek')
    expect(it1.tech).toBe('dbt_daily_load_dbtignore')
  })

  it('opens a stage of a flow at that stage', () => {
    const st = askItem(catalog, { kind: 'stage', id: 'night', step: 'leave_out', why: 'w', start: 'demo' })!
    expect(st.title).toBe('Een tabel weglaten')
    expect(st.context).toBe('Stap van “De nacht”')
    expect(st.links.map((l) => l.href).slice(0, 2)).toEqual(['#/quiz/night/leave_out', '#/s/night/demo?step=leave_out'])
    expect(st.links[st.primary]!.label).toBe('Live')
    // a stage without a question: no question button, and "question" falls back to the first way in
    const plain = askItem(catalog, { kind: 'stage', id: 'night', step: 'all', why: 'w', start: 'question' })!
    expect(plain.links[0]!.label).toBe('Live')
    expect(plain.primary).toBe(0)
  })

  it('drops what the catalog does not have', () => {
    const reply = {
      source: 'claude' as const, answer: '', note: null,
      suggestions: [
        { kind: 'scenario' as const, id: 'ghost', step: '', why: '', start: 'demo' as const },
        { kind: 'intro' as const, id: '', step: '', why: '', start: 'scenario' as const },
        { kind: 'chapter' as const, id: 'daily', step: '', why: '', start: 'scenario' as const },
        { kind: 'quiz' as const, id: '', step: '', why: '', start: 'scenario' as const },
      ],
    }
    expect(askItems(catalog, reply).map((i) => i.links[0]!.href)).toEqual(['#/c/daily', '#/quiz'])
  })
})
