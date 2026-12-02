import { useEffect, useState } from 'react'
import type { CatalogScenario } from '../api/types'
import { plainText } from '../lib/glossary'
import { quizActions, useQuiz } from '../lib/quiz'
import type { Route } from '../lib/router'
import { useStageDriver } from '../lib/stage/driver'
import { chapterHref, chapterMinutes, chapterOf, chapterRows, chapters, plannedAt, storyPlan } from '../lib/story'
import type { Chapter } from '../lib/story'
import { useStudio } from '../lib/studio'
import { useNow } from '../lib/useNow'
import { ChevronLeftIcon, ChevronRightIcon, ClockIcon } from './icons'
import { TopicLinks } from './TopicLinks'
import { VdpBadge, VdpLine } from './VdpBadge'
import { vdpNote } from '../lib/vdp'
import styles from './StoryRail.module.css'

const KEY = 'studio-story-rail'
function stored(): boolean {
  try {
    return localStorage.getItem(KEY) !== 'closed'
  } catch {
    return true
  }
}

/** What the presenter is talking about right now, as far as the page and the audience screen say. */
interface Context {
  where: 'intro' | 'chapter' | 'dive'
  chapter: Chapter | null
  /** The scenarios the current point is about; empty: the chapter as a whole. */
  focus: string[]
}

function contextOf(route: Route, catalog: ReturnType<typeof useStudio>['catalog'], block: string | null): Context | null {
  if (route.name === 'chapter') {
    const chapter = chapters(catalog).find((c) => c.id === route.id) ?? null
    if (!chapter) return null
    let focus: string[] = []
    if (block?.startsWith('t:')) focus = [block.slice(2)]
    else if (block?.startsWith('r:')) focus = chapterRows(catalog, chapter.id)[Number(block.slice(2))]?.row.see ?? []
    return { where: 'chapter', chapter, focus }
  }
  if (route.name === 'scenario' || route.name === 'question') return { where: 'dive', chapter: chapterOf(catalog, route.id), focus: [route.id] }
  if (route.name === 'intro') {
    const [, sid, kind, ref] = (block ?? '').split(':')
    const section = catalog?.intro?.sections.find((s) => s.id === sid)
    if (section && kind === 'r') return { where: 'intro', chapter: null, focus: section.rows[Number(ref)]?.see ?? [] }
    if (section && kind === 'c') return { where: 'intro', chapter: chapters(catalog).find((c) => c.id === ref) ?? null, focus: [] }
    return { where: 'intro', chapter: null, focus: [] }
  }
  return null
}

/**
 * The story rail: beside the page, the scenarios and questions that belong to what the presenter is talking about, each
 * with the quick ways into its question, its parts and its demo, and the way back to the talk. It also says where the
 * plan of the talk is against the clock. Only in the presenter's window; the audience screen never shows it.
 */
export function StoryRail({ route }: { route: Route }) {
  const { catalog } = useStudio()
  const stage = useStageDriver()
  const quiz = useQuiz()
  const [open, setOpen] = useState(stored)
  const now = useNow(quiz.startedAt !== null, 20000)
  const ctx = catalog ? contextOf(route, catalog, stage.on ? (stage.current?.block ?? null) : null) : null
  const shown = !!ctx

  useEffect(() => {
    const html = document.documentElement
    if (shown && open) html.setAttribute('data-rail', '')
    else html.removeAttribute('data-rail')
    return () => html.removeAttribute('data-rail')
  }, [shown, open])

  if (!ctx || !catalog) return null
  const toggle = () => {
    setOpen((v) => {
      try {
        localStorage.setItem(KEY, v ? 'closed' : 'open')
      } catch {
        /* private window: the choice is not remembered */
      }
      return !v
    })
  }
  if (!open) {
    return (
      <button type="button" className={styles.tab} onClick={toggle} aria-expanded="false" title="Toont de scenario's en vragen bij dit onderwerp">
        <ChevronLeftIcon size="1em" /> Het verhaal
      </button>
    )
  }

  const all = chapters(catalog)
  const plan = storyPlan(catalog)
  const { chapter } = ctx
  const byId = new Map(all.flatMap((c) => c.scenarios).map((s) => [s.id, s]))
  const focus = ctx.focus.flatMap((id) => (byId.has(id) ? [byId.get(id) as CatalogScenario] : []))
  const others = chapter ? chapter.scenarios.filter((s) => !ctx.focus.includes(s.id)) : []

  // where the plan says the talk should be: how far into the introduction or the chapter the audience screen is
  const done = stage.on && stage.beats.length > 0 ? (stage.at + 1) / stage.beats.length : 0
  const here =
    ctx.where === 'intro'
      ? plannedAt(plan, { kind: 'intro' }, done)
      : chapter
        ? ctx.where === 'dive'
          ? plannedAt(plan, { kind: 'chapter', id: chapter.id }, (chapter.scenarios.findIndex((s) => s.id === ctx.focus[0]) + 1) / (chapter.scenarios.length + 1))
          : plannedAt(plan, { kind: 'chapter', id: chapter.id }, done)
        : 0
  const elapsed = quiz.startedAt === null ? null : Math.max(0, Math.floor((now - quiz.startedAt) / 60000))
  const behind = elapsed === null ? 0 : elapsed - here

  return (
    <aside className={styles.rail} aria-label="Het verhaal" data-story-rail="">
      <header className={styles.head}>
        <p className={styles.title}>Het verhaal</p>
        <button type="button" className={styles.close} onClick={toggle} aria-expanded="true" title="Verberg deze kolom">
          <ChevronRightIcon size="1em" />
          <span className="sr-only">Verberg het verhaal</span>
        </button>
      </header>

      <div className={styles.pace} data-story-pace="">
        <p>
          Volgens plan: minuut <b>{here}</b> van {plan.total}
        </p>
        {elapsed === null ? (
          <button type="button" className={styles.clock} onClick={() => quizActions.startClock()}>
            <ClockIcon size="1em" /> Klok starten
          </button>
        ) : (
          <p className={styles.elapsed} data-late={behind > 2 ? '' : undefined}>
            Bezig: <b>{elapsed} min</b> · {Math.abs(behind) <= 2 ? 'op schema' : behind > 0 ? `${behind} min achter` : `${-behind} min voor`}
          </p>
        )}
      </div>

      {ctx.where === 'dive' && chapter && (
        <a className={styles.back} href={chapterHref(chapter.id)} data-story-back="">
          <ChevronLeftIcon size="1em" /> Terug naar het verhaal
        </a>
      )}

      {chapter && (
        <div className={styles.chapter}>
          <p className={styles.kicker}>
            Hoofdstuk {chapter.number} van {chapter.total} · {chapterMinutes(chapter)} min
          </p>
          <p className={styles.chapterTitle}>
            {ctx.where === 'chapter' ? plainText(chapter.title) : <a href={chapterHref(chapter.id)}>{plainText(chapter.title)}</a>}
          </p>
        </div>
      )}

      {focus.length > 0 && (
        <section className={styles.section} aria-label="Bij dit onderwerp">
          <p className={styles.label}>Bij dit onderwerp</p>
          <ul className={styles.list}>
            {focus.map((s) => (
              <li key={s.id} className={styles.now} data-story-focus={s.id}>
                <p className={styles.name}>{plainText(s.title)}</p>
                <VdpLine mark={s.vdp} note={vdpNote(s)} size="sm" />
                <TopicLinks scenario={s} compact />
              </li>
            ))}
          </ul>
        </section>
      )}

      {others.length > 0 && (
        <section className={styles.section} aria-label={focus.length > 0 ? 'Ook in dit hoofdstuk' : 'In dit hoofdstuk'}>
          <p className={styles.label}>{focus.length > 0 ? 'Ook in dit hoofdstuk' : 'In dit hoofdstuk'}</p>
          <ul className={styles.list}>
            {others.map((s) => (
              <li key={s.id} className={styles.item}>
                <p className={styles.name}>{plainText(s.title)}</p>
                <VdpBadge mark={s.vdp} title={vdpNote(s)} />
                <TopicLinks scenario={s} compact />
              </li>
            ))}
          </ul>
        </section>
      )}

      {!chapter && (
        <section className={styles.section} aria-label="De hoofdstukken">
          <p className={styles.label}>De hoofdstukken</p>
          <ol className={styles.map}>
            {all.map((c) => (
              <li key={c.id}>
                <a href={chapterHref(c.id)}>
                  <span className={styles.num}>{c.number}</span>
                  <span>{plainText(c.title)}</span>
                </a>
                <small>{chapterMinutes(c)} min</small>
              </li>
            ))}
          </ol>
        </section>
      )}
    </aside>
  )
}
