import { beforeEach, describe, expect, it } from 'vitest'
import { act, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { App } from '../App'
import { Chapter } from './Chapter'
import { Home } from './Home'
import { Intro } from './Intro'
import { ChapterFrame } from './stage/ChapterFrame'
import { IntroFrame } from './stage/IntroFrame'
import { Stage } from './stage/Stage'
import { PlainTerms } from '../components/Term'
import { mount, baseServer } from '../test/harness'
import { CATALOG, SCENARIOS } from '../dev/mockContent'
import { MOCK_INTRO, withFlowAndRoadmap, withQuiz } from '../dev/mockFlow'
import { beatsFor, chapterBeats, introBeats, stageView } from '../lib/stage/beats'
import { aliveStore, positionStore, stageActions, tabId, writeAlive } from '../lib/stage/cursor'
import { TALK_MINUTES, afterChapter, afterIntro, afterScenario, chapterMinutes, chapterOf, chapterRows, chapters, diveHref, hasOpening, plannedAt, storyPlan } from '../lib/story'

const full = withQuiz(withFlowAndRoadmap(CATALOG, () => true))
const beats = introBeats(MOCK_INTRO, full)
const says = MOCK_INTRO.sections.flatMap((s) => [s.say, ...s.points.map((p) => p.say), ...s.rows.map((r) => r.say)]).filter((x): x is string => !!x)
const introAt = (id: string) => {
  const at = beats.findIndex((b) => b.id === id)
  expect(at, id).toBeGreaterThanOrEqual(0)
  return render(
    <PlainTerms>
      <IntroFrame intro={MOCK_INTRO} catalog={full} view={stageView(beats, at)} />
    </PlainTerms>,
  )
}
const opening = chapterBeats(full, 'sources')
const chapterAt = (id: string) => {
  const at = opening.findIndex((b) => b.id === id)
  expect(at, id).toBeGreaterThanOrEqual(0)
  return render(
    <PlainTerms>
      <ChapterFrame catalog={full} groupId="sources" view={stageView(opening, at)} />
    </PlainTerms>,
  )
}
/** What the room can see: pieces that only hold their place do not count. */
const seen = (container: HTMLElement) => {
  const copy = container.cloneNode(true) as HTMLElement
  copy.querySelectorAll('[class*="hidden"], [data-hidden]').forEach((e) => e.remove())
  return copy.textContent ?? ''
}

beforeEach(() => {
  localStorage.clear()
  positionStore.reset()
  aliveStore.reset()
  window.location.hash = ''
})

describe('the story: chapters and what comes next', () => {
  it('the groups are the chapters, in order; one has an opening when somebody wrote one', () => {
    const all = chapters(full)
    expect(all.map((c) => c.number)).toEqual(all.map((_, i) => i + 1))
    expect(all.find((c) => c.id === 'sources')).toMatchObject({ number: 1, total: all.length })
    expect(hasOpening(full, all.find((c) => c.id === 'sources')!)).toBe(true)
    expect(hasOpening(full, all.find((c) => c.id === 'changes')!)).toBe(false)
    expect(chapterRows(full, 'sources').map((r) => r.row.topic)).toEqual(['Feeds that misbehave'])
    expect(chapterRows(full, 'changes')).toEqual([])
  })
  it('the talk is one thread: introduction, chapter after chapter, the closing overview; a scenario is a dive that comes back', () => {
    const all = chapters(full)
    expect(afterIntro(full)).toMatchObject({ href: '#/c/sources', kind: 'chapter', label: `Hoofdstuk 1: ${all[0]!.title}` })
    expect(afterChapter(full, all[0]!.id)).toMatchObject({ href: `#/c/${all[1]!.id}`, kind: 'chapter' })
    expect(afterChapter(full, all[all.length - 1]!.id)).toMatchObject({ href: '#/roadmap', kind: 'closing' })
    expect(afterChapter({ ...full, roadmap: null }, all[all.length - 1]!.id)).toBeNull()
    expect(afterChapter(full, 'nope')).toBeNull()
    // a scenario is not on the thread: when the dive is over, back to its chapter
    const first = all[0]!.scenarios[0]!
    expect(chapterOf(full, first.id)?.id).toBe('sources')
    expect(afterScenario(full, first.id)).toMatchObject({ href: '#/c/sources', kind: 'chapter', label: 'Terug naar het verhaal: hoofdstuk 1' })
    expect(afterScenario(full, 'no-such-scenario')).toBeNull()
    expect(diveHref('a-b')).toBe('#/s/a-b/problem?from=story')
    expect(diveHref('a-b', 'demo')).toBe('#/s/a-b/demo')
  })
  it('the talk has a plan in minutes: what a file says, else an opening and one slide per scenario', () => {
    const all = chapters(full)
    const plan = storyPlan(full)
    expect(plan.intro).toBe(TALK_MINUTES.intro)
    expect(plan.chapters.map((c) => c.minutes)).toEqual(all.map((c) => TALK_MINUTES.opening + c.scenarios.length * TALK_MINUTES.topic))
    expect(plan.chapters[0]!.start).toBe(plan.intro)
    expect(plan.total).toBe(plan.intro + plan.chapters.reduce((n, c) => n + c.minutes, 0) + TALK_MINUTES.closing)
    expect(chapterMinutes({ ...all[0]!, minutes: 18 })).toBe(18)
    expect(storyPlan({ ...full, intro: { ...MOCK_INTRO, minutes: 7 } }).intro).toBe(7)
    // halfway the second chapter: its start plus half of its minutes
    const second = plan.chapters[1]!
    expect(plannedAt(plan, { kind: 'chapter', id: second.id }, 0.5)).toBe(Math.round(second.start + second.minutes / 2))
    expect(plannedAt(plan, { kind: 'intro' }, 1)).toBe(plan.intro)
    expect(plannedAt(plan, { kind: 'closing' }, 1)).toBe(plan.total)
  })
})

describe('the introduction: its beats', () => {
  it('a picture piece by piece, the path chapter by chapter, points one by one, and only the rows no chapter tells', () => {
    expect(new Set(beats.map((b) => b.id)).size).toBe(beats.length)
    expect(beats.filter((b) => b.frame === 'sec:picture').map((b) => b.id)).toEqual(['sec:picture', 'sec:picture:v:0', 'sec:picture:v:1', 'sec:picture:v:2', 'sec:picture:v:3', 'sec:picture:v:4', 'sec:picture:caption'])
    expect(beats.filter((b) => b.frame === 'sec:path').map((b) => b.id)).toEqual(['sec:path', ...chapters(full).map((c) => `sec:path:c:${c.id}`)])
    expect(beats.filter((b) => b.frame === 'sec:scope').map((b) => b.id)).toEqual(['sec:scope', 'sec:scope:p:0', 'sec:scope:p:1', 'sec:scope:p:2'])
    expect(beats.filter((b) => b.frame === 'sec:compare:r:0').map((b) => b.id)).toEqual(['sec:compare:r:0', 'sec:compare:r:0:1', 'sec:compare:r:0:2'])
    // row 1 belongs to the chapter "sources": it is told there, not here
    expect(beats.some((b) => b.id.startsWith('sec:compare:r:1'))).toBe(false)
    expect(beats.some((b) => b.id === 'sec:compare:r:2')).toBe(true)
    for (const b of beats) for (const say of says) expect(b.label).not.toContain(say)
    expect(beatsFor({ kind: 'intro' }, full, null)).toEqual(beats)
    expect(beatsFor({ kind: 'intro' }, { ...full, intro: null }, null)).toEqual([])
  })
  it('a chapter opens with its moment, why it hurts, its rows cell by cell, and what it shows', () => {
    const first = chapters(full)[0]!.scenarios[0]!
    expect(opening.slice(0, 7).map((b) => b.id)).toEqual(['growth', 'why:0', 'why:1', 'r:0', 'r:0:1', 'r:0:2', 'list'])
    // then one slide per scenario: what goes wrong, the idea, its picture piece by piece
    expect(opening.filter((b) => b.frame === `t:${first.id}`).map((b) => b.id).slice(0, 3)).toEqual([`t:${first.id}`, `t:${first.id}:idea`, `t:${first.id}:v:0`])
    expect(new Set(opening.filter((b) => b.id.startsWith('t:')).map((b) => b.frame))).toEqual(new Set(chapters(full)[0]!.scenarios.map((sc) => `t:${sc.id}`)))
    expect(new Set(opening.map((b) => b.id)).size).toBe(opening.length)
    expect(beatsFor({ kind: 'chapter', id: 'sources' }, full, null)).toEqual(opening)
    // a group nobody wrote an opening for still lists what it shows and gives every scenario its slide
    expect(chapterBeats(full, 'changes')[0]!.id).toBe('list')
    expect(chapterBeats(full, 'nope')).toEqual([])
  })
})

describe('the introduction on the audience screen', () => {
  it('never shows what the presenter tells, on any slide', () => {
    for (const b of beats) {
      const { container, unmount } = introAt(b.id)
      for (const say of says) expect(container.textContent, b.id).not.toContain(say)
      unmount()
    }
  })
  it('builds the picture piece by piece and the points one by one', () => {
    const a = introAt('sec:picture')
    expect(a.container.textContent).toContain('What a data project does')
    expect(seen(a.container)).not.toContain('Feeds from other teams')
    a.unmount()
    const b = introAt('sec:picture:v:1')
    expect(seen(b.container)).toContain('Feeds from other teams')
    expect(seen(b.container)).toContain('Tables are built')
    expect(seen(b.container)).not.toContain('Ready every morning')
    expect(seen(b.container)).not.toContain('As long as it is right')
    b.unmount()
    const c = introAt('sec:scope:p:1')
    expect(c.container.textContent).toContain('Everything runs on this laptop.')
    expect(c.container.textContent).not.toContain('No real data')
  })
  it('shows the path one chapter at a time, each with its moment of growth', () => {
    const all = chapters(full)
    const a = introAt(`sec:path:c:${all[0]!.id}`)
    expect(seen(a.container)).toContain(all[0]!.title)
    expect(seen(a.container)).toContain('The data comes from other teams')
    expect(seen(a.container)).not.toContain(all[1]!.title)
  })
  it('tells a row of the comparison one column at a time and leaves the rows of a chapter out', () => {
    const t = introAt('sec:compare')
    expect(t.container.textContent).toContain('In the paid version')
    expect(t.container.textContent).not.toContain('A place of their own per developer')
    t.unmount()
    const a = introAt('sec:compare:r:2')
    expect(seen(a.container)).toContain('Knowing that something went wrong')
    expect(seen(a.container)).toContain('A notification per job.')
    expect(seen(a.container)).not.toContain('An exit code and a log.')
    // the topics told here so far; never the one a chapter tells
    expect(seen(a.container)).toContain('A place of their own per developer')
    expect(a.container.textContent).not.toContain('Feeds that misbehave')
    a.unmount()
    const b = introAt('sec:compare:r:2:2')
    expect(seen(b.container)).toContain('One clear mail after a failed night.')
    expect(seen(b.container)).toContain('Vandaag al in gebruik')
  })
  it('the audience window starts with the name of the workshop and follows into the introduction', async () => {
    stageActions.show('intro', null)
    mount(<Stage />, baseServer, full)
    expect(await screen.findByRole('heading', { level: 1, name: MOCK_INTRO.title })).toBeInTheDocument()
    await act(async () => stageActions.go('sec:scope:p:0'))
    expect(document.querySelector('main')?.textContent).toContain('The open source tool and its adapter.')
    expect(document.querySelector('main')?.textContent).not.toContain('No licence and no account')
  })
})

describe('a chapter on the audience screen', () => {
  it('opens with the moment of growth, then why it hurts, never the presenter\'s line', () => {
    const a = chapterAt('growth')
    expect(a.container.textContent).toContain('Hoofdstuk 1 van')
    expect(a.container.textContent).toContain('The data comes from other teams, and they change without asking.')
    expect(a.container.textContent).not.toContain('A feed arrives late')
    a.unmount()
    const b = chapterAt('why:1')
    expect(b.container.textContent).toContain('A feed arrives late, broken or in a new format.')
    expect(b.container.textContent).toContain('One bad feed must not stop the other reports.')
    expect(b.container.textContent).not.toContain('Everybody has a story like this.')
  })
  it('tells its row of the comparison cell by cell, then lists what it shows', () => {
    const a = chapterAt('r:0:1')
    expect(seen(a.container)).toContain('Feeds that misbehave')
    expect(seen(a.container)).toContain('The same checks, and nobody is told.')
    expect(seen(a.container)).not.toContain('A late feed is reported, the rest still loads.')
    expect(a.container.textContent).not.toContain('Told when the chapter opens.')
    a.unmount()
    const b = chapterAt('list')
    for (const s of chapters(full)[0]!.scenarios) expect(b.container.textContent).toContain(s.title)
  })
  it('gives every scenario one slide: what goes wrong, then the idea, then its picture piece by piece', () => {
    const first = chapters(full)[0]!.scenarios.find((sc) => sc.idea)!
    const a = chapterAt(`t:${first.id}`)
    expect(seen(a.container)).toContain(first.title)
    expect(seen(a.container)).toContain('Wat loopt er mis')
    expect(seen(a.container)).not.toContain(first.idea!.headline)
    a.unmount()
    const b = chapterAt(`t:${first.id}:v:0`)
    expect(seen(b.container)).toContain(first.idea!.headline)
    // nothing of the scenario's own pages: no story, no buttons, no links
    expect(b.container.querySelector('a, button')).toBeNull()
  })
  it('the audience window opens a chapter with a neutral title', async () => {
    stageActions.show('c:sources', null)
    mount(<Stage />, baseServer, full)
    expect(await screen.findByRole('heading', { level: 1, name: chapters(full)[0]!.title })).toBeInTheDocument()
    expect(document.querySelector('main')?.textContent).toContain('Hoofdstuk 1 van')
    expect(document.querySelector('main')?.textContent).not.toContain('The data comes from other teams')
  })
})

describe('the presenter\'s side of the story', () => {
  it('the introduction shows everything, with the lines for the presenter; a row of a chapter says where it is told', async () => {
    mount(<Intro />, baseServer, full)
    expect(await screen.findByRole('heading', { level: 1, name: MOCK_INTRO.title })).toBeInTheDocument()
    for (const say of says) expect(screen.getByText(say)).toBeInTheDocument()
    expect(screen.getByText('One clear mail after a failed night.')).toBeInTheDocument()
    expect(screen.getByText('Feeds that misbehave')).toBeInTheDocument()
    expect(screen.getByRole('link', { name: /Verteld bij hoofdstuk 1/ })).toHaveAttribute('href', '#/c/sources')
    // its blocks are exactly the blocks of the beats
    const onPage = new Set([...document.querySelectorAll('[data-beat-block]')].map((e) => e.getAttribute('data-beat-block')))
    expect(onPage).toEqual(new Set(beats.map((b) => b.block)))
    expect(screen.getByRole('link', { name: /^Verder: Hoofdstuk 1/ })).toHaveAttribute('href', '#/c/sources')
  })
  it('says so when nobody wrote an introduction', async () => {
    mount(<Intro />, baseServer, { ...full, intro: null })
    expect(await screen.findByRole('heading', { level: 1, name: 'Er is nog geen inleiding' })).toBeInTheDocument()
  })
  it('a chapter page shows the moment, the reasons with their lines, its row and its scenarios', async () => {
    mount(<Chapter id="sources" />, baseServer, full)
    expect(await screen.findByRole('heading', { level: 1, name: chapters(full)[0]!.title })).toBeInTheDocument()
    expect(screen.getByText('Everybody has a story like this.')).toBeInTheDocument()
    expect(screen.getByText('A late feed is reported, the rest still loads.')).toBeInTheDocument()
    const onPage = new Set([...document.querySelectorAll('[data-beat-block]')].map((e) => e.getAttribute('data-beat-block')))
    expect(onPage).toEqual(new Set(opening.map((b) => b.block)))
    // every scenario is a topic with the quick ways in; the talk goes on to the next chapter
    const first = chapters(full)[0]!.scenarios[0]!
    const links = document.querySelector(`[data-beat-block="t:${first.id}"] [data-topic-links]`)!
    expect(links.querySelector('a[data-kind="scenario"]')).toHaveAttribute('href', `#/s/${first.id}/problem?from=story`)
    expect(links.querySelector('a[data-kind="demo"]')).toHaveAttribute('href', `#/s/${first.id}/demo`)
    expect(document.querySelector('[data-topic-links="late-delivery"] a[data-kind="question"]')).toHaveAttribute('href', '#/quiz/late-delivery')
    expect(screen.getByRole('link', { name: /^Verder: Hoofdstuk 2/ })).toHaveAttribute('href', `#/c/${chapters(full)[1]!.id}`)
  })
  it('an unknown chapter says so', async () => {
    mount(<Chapter id="nope" />, baseServer, full)
    expect(await screen.findByRole('heading', { level: 1, name: 'Dit hoofdstuk bestaat niet' })).toBeInTheDocument()
  })
  it('the home page carries the title of the workshop, the introduction card and the chapters with their moment', async () => {
    mount(<Home />, baseServer, full)
    expect(await screen.findByRole('heading', { level: 1, name: MOCK_INTRO.title })).toBeInTheDocument()
    expect(screen.getByRole('link', { name: 'Open de inleiding' })).toHaveAttribute('href', '#/intro')
    const chapter = document.querySelector('[data-chapter="sources"]')!
    expect(chapter.textContent).toContain('Hoofdstuk 1 van')
    expect(chapter.textContent).toContain('The data comes from other teams, and they change without asking.')
    expect(chapter.querySelector('a[href="#/c/sources"]')).not.toBeNull()
    expect(chapter.textContent).toContain('min in het verhaal')
    expect(document.querySelector('[data-chapter="changes"] a[href="#/c/changes"]')).not.toBeNull()
  })
  it('without an introduction and without chapters the home page is as before', async () => {
    const plain = { ...full, intro: null, groups: full.groups.map((g) => ({ ...g, growth: null, why: [] })) }
    mount(<Home />, baseServer, plain)
    expect(await screen.findByRole('heading', { level: 1, name: 'Rapporten correct houden terwijl alles errond verandert' })).toBeInTheDocument()
    expect(document.querySelector('[data-intro-card]')).toBeNull()
    expect(document.body.textContent).not.toContain('Hoofdstuk 1 van')
  })
  it('one clicker leads from the introduction through the chapters; a dive comes back to the slide it left', async () => {
    window.location.hash = '#/intro'
    stageActions.claim(tabId())
    writeAlive(0, true)
    mount(<App />, baseServer, full)
    await screen.findByText('Publieksscherm volgt')
    await waitFor(() => expect(positionStore.read().screen).toBe('intro'))
    fireEvent.keyDown(document.body, { key: 'PageDown' })
    expect(positionStore.read().beat).toBe('sec:picture')
    await act(async () => stageActions.go(beats[beats.length - 1]!.id))
    await waitFor(() => expect(document.querySelector('[data-stage-next]')?.textContent).toMatch(/^Verder naar: Hoofdstuk 1:/))
    fireEvent.keyDown(document.body, { key: 'PageDown' })
    expect(window.location.hash).toBe('#/c/sources')
    await waitFor(() => expect(positionStore.read()).toMatchObject({ screen: 'c:sources', beat: null }))

    // the rail follows the talk: on the slide of a scenario it offers that scenario's question, parts and demo
    const first = chapters(full)[0]!.scenarios[0]!
    await act(async () => stageActions.go(`t:${first.id}:idea`))
    await waitFor(() => expect(document.querySelector(`[data-story-rail] [data-story-focus="${first.id}"]`)).not.toBeNull())
    const demo = document.querySelector(`[data-story-rail] [data-story-focus="${first.id}"] a[data-kind="demo"]`) as HTMLAnchorElement
    expect(demo.getAttribute('href')).toBe(`#/s/${first.id}/demo`)

    // dive into the demo, and come back with the rail: the room is on the same slide again
    await act(async () => {
      window.location.hash = demo.getAttribute('href')!
    })
    await waitFor(() => expect(positionStore.read().screen).toBe(`s:${first.id}/demo`))
    const back = await waitFor(() => {
      const el = document.querySelector('[data-story-rail] [data-story-back]') as HTMLAnchorElement | null
      expect(el).not.toBeNull()
      return el!
    })
    expect(back.getAttribute('href')).toBe('#/c/sources')
    await act(async () => {
      window.location.hash = back.getAttribute('href')!
    })
    await waitFor(() => expect(positionStore.read()).toMatchObject({ screen: 'c:sources', beat: `t:${first.id}:idea` }))

    // at the end of the chapter: the next chapter
    await act(async () => stageActions.go(opening[opening.length - 1]!.id))
    await waitFor(() => expect(document.querySelector('[data-stage-next]')?.textContent).toMatch(/^Verder naar: Hoofdstuk 2:/))
  })

  it('the rail shows the plan against the clock, and is not there on the home page', async () => {
    window.location.hash = '#/c/sources'
    mount(<App />, baseServer, full)
    const rail = await waitFor(() => {
      const el = document.querySelector('[data-story-rail]')
      expect(el).not.toBeNull()
      return el as HTMLElement
    })
    expect(rail.textContent).toContain('Hoofdstuk 1 van')
    expect(rail.textContent).toContain('In dit hoofdstuk')
    expect(rail.querySelector('[data-story-pace]')?.textContent).toContain(`van ${storyPlan(full).total}`)
    fireEvent.click(screen.getByRole('button', { name: /Klok starten/ }))
    await waitFor(() => expect(rail.querySelector('[data-story-pace]')?.textContent).toContain('Bezig:'))
    // hidden with its button, and back with the tab
    fireEvent.click(rail.querySelector('button[aria-expanded="true"]')!)
    expect(document.querySelector('[data-story-rail]')).toBeNull()
    fireEvent.click(screen.getByRole('button', { name: /Het verhaal/ }))
    expect(document.querySelector('[data-story-rail]')).not.toBeNull()
    await act(async () => {
      window.location.hash = '#/'
    })
    await waitFor(() => expect(document.querySelector('[data-story-rail]')).toBeNull())
  })
})

describe('a side trip and the way back', () => {
  const drive = async (hash: string) => {
    window.location.hash = hash
    stageActions.claim(tabId())
    writeAlive(0, true)
    mount(<App />, baseServer, full)
    await screen.findByText('Publieksscherm volgt')
  }
  const first = chapters(full)[0]!.scenarios[0]!

  it('says on the audience screen that the talk pauses, and on the way back where it was', async () => {
    await drive('#/c/sources')
    await waitFor(() => expect(positionStore.read().screen).toBe('c:sources'))
    await act(async () => stageActions.go(`t:${first.id}:idea`))
    // into the demo of the topic: the room is told so, with what it is about
    await act(async () => {
      window.location.hash = diveHref(first.id, 'demo')
    })
    await waitFor(() => expect(positionStore.read()).toMatchObject({ screen: `s:${first.id}/demo`, bridge: 'leave', topic: first.id, tech: false }))
    expect(document.querySelector('[data-stage-now]')?.textContent).toBe('Zijsprong: waar die over gaat')
    // back to the talk: first the slide that says where we were, then (one press) the slide itself
    await act(async () => {
      window.location.hash = '#/c/sources'
    })
    await waitFor(() => expect(positionStore.read()).toMatchObject({ screen: 'c:sources', bridge: 'return', topic: first.id, beat: `t:${first.id}:idea` }))
    expect(document.querySelector('[data-stage-now]')?.textContent).toBe('Terug naar het verhaal: waar we waren')
    fireEvent.keyDown(document.body, { key: 'PageDown' })
    expect(positionStore.read()).toMatchObject({ bridge: null, beat: `t:${first.id}:idea` })
  })

  it('a technical deep-dive is the code of the topic, with the real names, opened from the rail', async () => {
    await drive('#/c/sources')
    await waitFor(() => expect(positionStore.read().screen).toBe('c:sources'))
    await act(async () => stageActions.go(`t:${first.id}`))
    const tech = await waitFor(() => {
      const el = document.querySelector(`[data-story-rail] [data-story-focus="${first.id}"] a[data-kind="tech"]`) as HTMLAnchorElement | null
      expect(el).not.toBeNull()
      return el!
    })
    expect(tech.getAttribute('href')).toBe(`#/s/${first.id}/code?from=story&tech=1`)
    await act(async () => {
      window.location.hash = tech.getAttribute('href')!
    })
    await waitFor(() => expect(positionStore.read()).toMatchObject({ screen: `s:${first.id}/code`, bridge: 'leave', topic: first.id, tech: true }))
  })

  it('the audience window draws both slides, and the real names only in a technical deep-dive', async () => {
    positionStore.write({ ...positionStore.read(), screen: `s:${first.id}/code`, beat: null, bridge: 'leave', topic: first.id, tech: true })
    mount(<Stage />, baseServer, full)
    const main = () => document.querySelector('main')!
    await waitFor(() => expect(main().getAttribute('data-stage-frame')).toBe('leave'))
    expect(main().textContent).toContain('Even dieper, voor wie het technisch wil')
    expect(main().textContent).toContain(first.title)
    expect(main().textContent).toContain('Waar het over gaat')
    // the first press: the code, with the name of the file
    const code = beatsFor({ kind: 'part', id: first.id, part: 'code', focus: null }, full, SCENARIOS[first.id]!)
    await act(async () => stageActions.go(code[0]!.id))
    await waitFor(() => expect(document.querySelector('[data-code-tech]')).not.toBeNull())
    expect(document.querySelector('[data-code-tech]')?.textContent).toContain(SCENARIOS[first.id]!.code[0]!.file)
    // the same code without the deep-dive: no file name on the wall
    await act(async () => positionStore.write({ ...positionStore.read(), tech: false, seq: positionStore.read().seq + 1 }))
    await waitFor(() => expect(document.querySelector('[data-code-tech]')).toBeNull())
    // and the way back
    await act(async () => positionStore.write({ ...positionStore.read(), screen: 'c:sources', beat: `t:${first.id}`, bridge: 'return', topic: first.id, tech: false, seq: positionStore.read().seq + 1 }))
    await waitFor(() => expect(main().getAttribute('data-stage-frame')).toBe('return'))
    expect(main().textContent).toContain('Terug naar het verhaal')
    expect(main().textContent).toContain('Waar we waren')
    expect(main().textContent).toContain(first.title)
  })
})

describe('the closing overview and a picture in one press', () => {
  it('the closing overview is one slide per chapter, with today beside the next steps', () => {
    const roadmap = beatsFor({ kind: 'roadmap' }, full, null)
    expect(roadmap[0]!.id).toBe('intro')
    const perChapter = roadmap.filter((b) => b.id.startsWith('g:'))
    expect(perChapter.length).toBeGreaterThan(0)
    expect(perChapter.length).toBeLessThanOrEqual(chapters(full).length)
    expect(new Set(roadmap.map((b) => b.id)).size).toBe(roadmap.length)
    // never one slide per status and group any more
    expect(roadmap.some((b) => /^(today|next):/.test(b.id))).toBe(false)
  })
  it('a picture with build: false is one press, caption included', () => {
    const intro = { ...MOCK_INTRO, sections: MOCK_INTRO.sections.map((sec) => (sec.id === 'picture' ? { ...sec, build: false } : sec)) }
    const list = introBeats(intro, full).filter((b) => b.frame === 'sec:picture').map((b) => b.id)
    // three boxes, then the notes of the two stages that have one: the last piece shows them all
    expect(list).toEqual(['sec:picture', 'sec:picture:v:4'])
    const { container } = render(
      <PlainTerms>
        <IntroFrame intro={intro} catalog={full} view={stageView(introBeats(intro, full), introBeats(intro, full).findIndex((b) => b.id === 'sec:picture:v:4'))} />
      </PlainTerms>,
    )
    expect(seen(container)).toContain('Ready every morning')
    expect(seen(container)).toContain('As long as it is right, nobody notices it exists.')
  })
})
