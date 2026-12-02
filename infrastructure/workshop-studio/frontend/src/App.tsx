import { useEffect, useMemo, useState } from 'react'
import { useRoute, PARTS, navigate } from './lib/router'
import { useStudio } from './lib/studio'
import { TermProvider } from './components/Term'
import { TopBar } from './components/TopBar'
import { NoticeBar } from './components/NoticeBar'
import { ConnectionBanner } from './components/ConnectionBanner'
import { Switcher } from './components/Switcher'
import { AskClaude } from './components/AskClaude'
import { ModeDialog } from './components/ModeDialog'
import { JobIndicator } from './components/JobIndicator'
import { Callout } from './components/Callout'
import { Button } from './components/Button'
import { UiContext } from './lib/ui'
import { StageDriverContext, useStageDriverState } from './lib/stage/driver'
import { StageDock } from './components/StageDock'
import { StoryRail } from './components/StoryRail'
import { Home } from './screens/Home'
import { ScenarioPage } from './screens/ScenarioPage'
import { Roadmap } from './screens/Roadmap'
import { Intro } from './screens/Intro'
import { Chapter } from './screens/Chapter'
import { QuizPage } from './screens/QuizPage'
import { Question } from './screens/Question'

function typingTarget(t: EventTarget | null): boolean {
  if (!(t instanceof HTMLElement)) return false
  return t.isContentEditable || ['INPUT', 'TEXTAREA', 'SELECT'].includes(t.tagName)
}
/** Space on one of these presses it; it must not also move the audience screen. */
function pressable(t: EventTarget | null): boolean {
  return t instanceof HTMLElement && !!t.closest('button, a, [role="switch"], [role="button"], summary')
}

export function App() {
  const route = useRoute()
  const { catalog } = useStudio()
  const [switcher, setSwitcher] = useState(false)
  const [modeOpen, setModeOpen] = useState(false)
  const [lostPage, setLostPage] = useState(false)
  const [ask, setAsk] = useState<{ open: boolean; question?: string }>({ open: false })
  const ui = useMemo(
    () => ({
      openMode: () => setModeOpen(true),
      openSwitcher: () => setSwitcher(true),
      openAsk: (question?: string) => {
        setSwitcher(false)
        setAsk({ open: true, question })
      },
    }),
    [],
  )
  const stage = useStageDriverState(route)

  // a link that is no page of this app: go to the start page and say so; a scenario link with a missing or wrong part: use part 1
  useEffect(() => {
    if (route.name === 'unknown') {
      setLostPage(true)
      window.location.replace('#/')
    } else if (route.name === 'scenario' && route.repair) window.location.replace(`#/s/${encodeURIComponent(route.id)}/problem`)
    else if (route.name === 'scenario') setLostPage(false)
  }, [route])

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.defaultPrevented) return
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'k') {
        e.preventDefault()
        setSwitcher((v) => !v)
        return
      }
      if (e.ctrlKey || e.metaKey || e.altKey) return
      if (document.querySelector('[role="dialog"][aria-modal="true"]')) return
      if (typingTarget(e.target)) return
      if (e.key === '/') {
        e.preventDefault()
        setSwitcher(true)
        return
      }
      if (e.key === '?') {
        e.preventDefault()
        setAsk({ open: true })
        return
      }
      // while this window drives the audience screen, the clicker keys and the arrows move the room one beat
      if (stage.on) {
        if (e.key === 'PageDown' || (e.key === 'ArrowRight' && !e.shiftKey) || (e.key === ' ' && !pressable(e.target))) {
          e.preventDefault()
          stage.next()
          return
        }
        if (e.key === 'PageUp' || (e.key === 'ArrowLeft' && !e.shiftKey)) {
          e.preventDefault()
          stage.prev()
          return
        }
        if (e.key === '.') {
          e.preventDefault()
          stage.toggleBlank()
          return
        }
      }
      // a whole part at once: the plain arrows, or Shift + arrow while the arrows move the audience screen
      if (route.name === 'scenario' && (e.key === 'ArrowRight' || e.key === 'ArrowLeft') && e.shiftKey === stage.on) {
        const i = PARTS.findIndex((p) => p.id === route.part)
        const target = PARTS[i + (e.key === 'ArrowRight' ? 1 : -1)]
        if (target) {
          e.preventDefault()
          navigate({ name: 'scenario', id: route.id, part: target.id })
        }
      }
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [route, stage])

  return (
    <StageDriverContext.Provider value={stage}>
    <UiContext.Provider value={ui}>
    <TermProvider glossary={catalog?.glossary ?? {}}>
      <a className="skip-link" href="#main">
        Ga naar de inhoud
      </a>
      <div className="chrome">
        <TopBar route={route} />
        <StageDock />
        <ConnectionBanner />
      </div>
      <main id="main" tabIndex={-1} className="page">
        <NoticeBar />
        {lostPage && route.name !== 'scenario' && (
          <div style={{ marginBottom: 'var(--space-5)' }}>
            <Callout tone="info" role="status" actions={<Button variant="quiet" onClick={() => setLostPage(false)}>Sluiten</Button>}>
              Die pagina bestaat niet, daarom zie je de startpagina.
            </Callout>
          </div>
        )}
        {route.name === 'scenario' ? (
          <ScenarioPage key={route.id} id={route.id} part={route.part} from={route.from} step={route.step} />
        ) : route.name === 'roadmap' ? (
          <Roadmap />
        ) : route.name === 'intro' ? (
          <Intro />
        ) : route.name === 'chapter' ? (
          <Chapter key={route.id} id={route.id} />
        ) : route.name === 'quiz' ? (
          <QuizPage />
        ) : route.name === 'question' ? (
          <Question key={`${route.id}/${route.step ?? ''}`} id={route.id} step={route.step} />
        ) : (
          <Home />
        )}
      </main>
      <StoryRail route={route} />
      <JobIndicator />
      <Switcher open={switcher} onClose={() => setSwitcher(false)} currentId={route.name === 'scenario' ? route.id : null} />
      <AskClaude
        open={ask.open}
        initial={ask.question}
        onClose={() => setAsk({ open: false })}
        here={route.name === 'scenario' || route.name === 'question' ? route.id : null}
      />
      <ModeDialog open={modeOpen} onClose={() => setModeOpen(false)} />
    </TermProvider>
    </UiContext.Provider>
    </StageDriverContext.Provider>
  )
}
