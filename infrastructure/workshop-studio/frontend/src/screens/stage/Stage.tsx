import { useEffect, useLayoutEffect, useMemo } from 'react'
import { PlainTerms, TermProvider } from '../../components/Term'
import { plainText } from '../../lib/glossary'
import { itemKey, quizItems, useQuiz } from '../../lib/quiz'
import { partTitle } from '../../lib/router'
import { demoFor, demoIsPreparing, findCatalogScenario } from '../../lib/store'
import { useStudio } from '../../lib/studio'
import { beatsFor, locate, stageView } from '../../lib/stage/beats'
import { BEAT_EVERY, clearAlive, mirrorStore, prefsStore, sendIntent, useStagePosition, writeAlive } from '../../lib/stage/cursor'
import { parseScreenKey } from '../../lib/stage/screen'
import { useShared } from '../../lib/stage/shared'
import { chapters } from '../../lib/story'
import { WORKSHOP_KICKER, WORKSHOP_TITLE } from '../../lib/workshop'
import { BridgeFrame } from './BridgeFrame'
import { ChapterFrame } from './ChapterFrame'
import { CodeFrame } from './CodeFrame'
import { DemoFrame } from './DemoFrame'
import { IdeaFrame } from './IdeaFrame'
import { IntroFrame } from './IntroFrame'
import { ProblemFrame } from './ProblemFrame'
import { QuestionFrame } from './QuestionFrame'
import { RoadmapFrame } from './RoadmapFrame'
import { TitleFrame } from './TitleFrame'
import styles from './Stage.module.css'

function storedTheme(): string | null {
  try {
    const v = localStorage.getItem('studio-theme')
    return v === 'light' || v === 'dark' ? v : null
  } catch {
    return null
  }
}

/**
 * The audience screen (`#/stage`): a window for the projector that shows only what the presenter is talking about, one
 * beat at a time. It follows the shared position (lib/stage/cursor.ts) and reads everything else itself: the catalog,
 * the scenario, the live state of the demo and the hands of the quiz. It never moves the position: a key pressed here
 * is passed to the window that drives. No top bar, no buttons, no technical names, no text for the presenter.
 */
export function Stage() {
  const { catalog, server, connected, scenarios, scenarioErrors, versionBaselines, numberTrails, actions } = useStudio()
  const quiz = useQuiz()
  const pos = useStagePosition()
  const prefs = useShared(prefsStore)
  const mirror = useShared(mirrorStore)
  const screen = useMemo(() => parseScreenKey(pos.screen), [pos.screen])
  const partOf = screen?.kind === 'part' ? screen.id : null
  const scenario = partOf ? (scenarios[partOf] ?? null) : null
  const failed = partOf ? scenarioErrors[partOf] : undefined
  useEffect(() => {
    if (partOf && !scenario && !failed) actions.loadScenario(partOf)
  }, [partOf, scenario, failed, actions])

  const beats = useMemo(() => beatsFor(screen, catalog, scenario), [screen, catalog, scenario])
  const demo = server?.demo ?? null
  const at = locate(beats, pos.beat, { quiz, demo })
  const view = useMemo(() => stageView(beats, at), [beats, at])

  // this window is the audience screen: its own text size, and a sign of life for the window that drives
  useLayoutEffect(() => {
    const html = document.documentElement
    html.setAttribute('data-stage', '')
    document.title = 'Publieksscherm · Workshop Studio'
    return () => html.removeAttribute('data-stage')
  }, [])
  useLayoutEffect(() => {
    document.documentElement.style.setProperty('--stage-scale', String(prefs.scale))
  }, [prefs.scale])
  useEffect(() => {
    const apply = () => {
      const t = storedTheme()
      if (t) document.documentElement.dataset.theme = t
      else delete document.documentElement.dataset.theme
    }
    apply()
    const on = (e: StorageEvent) => (e.key === 'studio-theme' || e.key === null) && apply()
    window.addEventListener('storage', on)
    return () => window.removeEventListener('storage', on)
  }, [])
  useEffect(() => {
    writeAlive(pos.seq, connected)
    const t = setInterval(() => writeAlive(pos.seq, connected), BEAT_EVERY)
    return () => clearInterval(t)
  }, [pos.seq, connected])
  useEffect(() => {
    window.addEventListener('pagehide', clearAlive)
    return () => {
      window.removeEventListener('pagehide', clearAlive)
      clearAlive()
    }
  }, [])

  // a clicker or a key while this window has the focus: ask the window that drives
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.ctrlKey || e.metaKey || e.altKey) return
      if (e.key === 'PageDown' || e.key === 'ArrowRight' || e.key === ' ') sendIntent('next')
      else if (e.key === 'PageUp' || e.key === 'ArrowLeft') sendIntent('prev')
      else if (e.key === '.') sendIntent('blank')
      else if (e.key.toLowerCase() === 'f') {
        if (document.fullscreenElement) void document.exitFullscreen?.()
        else void document.documentElement.requestFullscreen?.()
      } else return
      e.preventDefault()
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [])

  const body = (() => {
    if (!catalog) return null
    // the name of the workshop: the title of its introduction when there is one
    const workshop = <TitleFrame kicker={catalog.intro ? catalog.intro.kicker : WORKSHOP_KICKER} title={catalog.intro?.title ?? WORKSHOP_TITLE} poster />
    // between the talk and a side trip: the room is told where it goes, and on the way back where it was
    if (pos.bridge === 'return' && pos.topic) return <BridgeFrame kind="return" catalog={catalog} topic={pos.topic} scenario={null} tech={false} />
    if (pos.bridge === 'leave' && pos.topic && at < 0) return <BridgeFrame kind="leave" catalog={catalog} topic={pos.topic} scenario={scenario} tech={pos.tech} />
    if (screen?.kind === 'question') {
      const item = quizItems(catalog).find((i) => i.key === itemKey(screen.id, screen.step)) ?? null
      if (!item) return workshop
      if (at < 0) return <TitleFrame kicker={item.groupTitle} title="Vraag aan de zaal" />
      return <QuestionFrame item={item} view={view} quiz={quiz} />
    }
    if (screen?.kind === 'part') {
      const entry = findCatalogScenario(catalog, screen.id)
      if (!scenario || !entry) return entry ? <TitleFrame kicker={entry.groupTitle} title={plainText(entry.title)} /> : workshop
      if (at < 0) {
        const preparing = screen.part === 'demo' && demoIsPreparing(demoFor(server, screen.id), server)
        return <TitleFrame kicker={`${entry.groupTitle} · ${partTitle(screen.part)}`} title={scenario.title} note={preparing ? 'De demo wordt klaargezet.' : undefined} />
      }
      if (screen.part === 'problem') return <ProblemFrame scenario={scenario} view={view} />
      if (screen.part === 'idea') return <IdeaFrame scenario={scenario} view={view} />
      if (screen.part === 'code') return <CodeFrame scenario={scenario} view={view} tech={pos.tech} />
      return (
        <DemoFrame
          scenario={scenario}
          view={view}
          server={server}
          versionBaselines={{ ...versionBaselines, ...mirror.versionBaselines }}
          numberTrails={{ ...numberTrails, ...mirror.numberTrails }}
        />
      )
    }
    if (screen?.kind === 'roadmap' && catalog.roadmap) {
      if (at < 0) return <TitleFrame kicker="Het einde van de workshop" title={catalog.roadmap.title} />
      return <RoadmapFrame catalog={catalog} view={view} />
    }
    if (screen?.kind === 'intro' && catalog.intro && at >= 0) return <IntroFrame intro={catalog.intro} catalog={catalog} view={view} />
    if (screen?.kind === 'chapter') {
      const chapter = chapters(catalog).find((c) => c.id === screen.id)
      if (!chapter) return workshop
      if (at < 0) return <TitleFrame kicker={`Hoofdstuk ${chapter.number} van ${chapter.total}`} title={chapter.title} />
      return <ChapterFrame catalog={catalog} groupId={screen.id} view={view} />
    }
    return workshop
  })()

  const replay = server?.mode === 'replay' && screen?.kind === 'part' && screen.part === 'demo'
  return (
    <TermProvider glossary={catalog?.glossary ?? {}}>
      <PlainTerms>
        <main className={styles.stage} data-stage-screen={pos.screen || 'none'} data-stage-beat={view.current?.id ?? ''} data-stage-frame={pos.bridge === 'return' ? 'return' : pos.bridge === 'leave' && at < 0 ? 'leave' : (view.frame ?? 'title')}>
          {body}
          {replay && <span className={styles.chip}>Opname</span>}
          {!connected && <span className={styles.dot} title="Geen verbinding met de Studio" />}
          {pos.blank && <div className={styles.cover} data-stage-blank="" />}
        </main>
      </PlainTerms>
    </TermProvider>
  )
}
