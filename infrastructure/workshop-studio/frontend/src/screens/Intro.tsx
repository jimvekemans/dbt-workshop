import { useEffect } from 'react'
import type { ReactNode } from 'react'
import type { IntroRow } from '../api/types'
import { Button } from '../components/Button'
import { Callout } from '../components/Callout'
import { LinkButton } from '../components/LinkButton'
import { SkeletonLines } from '../components/Skeleton'
import { BeatBlock } from '../components/StageMark'
import { StatusBadge } from '../components/StatusBadge'
import { RichText } from '../components/Term'
import { VisualView } from '../components/VisualView'
import { ArrowRightIcon, ChevronLeftIcon } from '../components/icons'
import { plainText } from '../lib/glossary'
import { quizItems } from '../lib/quiz'
import { findCatalogScenario } from '../lib/store'
import { afterIntro, chapterHref, chapters } from '../lib/story'
import { useStudio } from '../lib/studio'
import styles from './Intro.module.css'

/** What the presenter tells with a point or a row: on this page only, never on the audience screen. */
export function Say({ text }: { text?: string | null }) {
  if (!text?.trim()) return null
  return (
    <p className={styles.say} data-intro-say="">
      <span className={styles.sayLabel}>Wat je erbij vertelt</span>
      <RichText text={text} />
    </p>
  )
}

/**
 * One row of the comparison as the presenter reads it: all three cells, what to tell with it and where it is shown.
 * `block` is its block on the audience screen; a row without one is told elsewhere (`told` says where).
 */
export function CompareRowCard({ columns, row, block, told }: { columns: string[]; row: IntroRow; block?: string; told?: ReactNode }) {
  const { catalog } = useStudio()
  const see = (row.see ?? []).flatMap((id) => {
    const s = findCatalogScenario(catalog, id)
    return s ? [s] : []
  })
  const body = (
    <>
      <h3 className={styles.topic}>
        <RichText text={row.topic} />
      </h3>
      {told && <p className={styles.told}>{told}</p>}
      <dl className={styles.cells}>
        {row.cells.map((cell, c) => (
          <div key={c} className={styles.cell} data-ours={c === row.cells.length - 1 ? '' : undefined}>
            <dt className={styles.column}>
              <RichText text={columns[c] ?? ''} />
            </dt>
            <dd className={styles.text}>
              <RichText text={cell} />
              {c === row.cells.length - 1 && row.status && <StatusBadge status={row.status} className={styles.badge} />}
            </dd>
          </div>
        ))}
      </dl>
      <Say text={row.say} />
      {see.length > 0 && (
        <p className={styles.see}>
          <span className={styles.seeLabel}>Te zien in</span>
          {see.map((s) => (
            <a key={s.id} href={`#/s/${encodeURIComponent(s.id)}/problem`}>
              {plainText(s.title)}
            </a>
          ))}
        </p>
      )}
    </>
  )
  return block ? (
    <BeatBlock block={block} className={styles.row}>
      {body}
    </BeatBlock>
  ) : (
    <div className={styles.row} data-told-elsewhere="">
      {body}
    </div>
  )
}

/**
 * The introduction (`#/intro`): what the presenter tells before the first scenario or question. This page shows
 * everything, with the lines for the presenter; the audience screen gets it one press at a time (screens/stage/IntroFrame).
 */
export function Intro() {
  const { catalog, catalogError, connected, actions } = useStudio()
  const intro = catalog?.intro ?? null

  useEffect(() => {
    document.title = intro ? `${plainText(intro.title)} · Workshop Studio` : 'Workshop Studio'
    return () => {
      document.title = 'Workshop Studio'
    }
  }, [intro])
  const ready = !!intro
  useEffect(() => {
    if (!ready) return
    window.scrollTo?.({ top: 0 })
    document.getElementById('part-heading')?.focus({ preventScroll: true })
  }, [ready])

  const back = (
    <LinkButton variant="quiet" href="#/" icon={<ChevronLeftIcon />}>
      Terug naar alle scenario's
    </LinkButton>
  )
  if (!catalog) {
    return (
      <div className={styles.page}>
        {catalogError && connected ? (
          <Callout tone="warn" title="De inleiding kon niet geladen worden" actions={<Button onClick={actions.retryCatalog}>Opnieuw proberen</Button>}>
            {catalogError}
          </Callout>
        ) : (
          <SkeletonLines lines={5} label="Inleiding wordt geladen" />
        )}
      </div>
    )
  }
  if (!intro) {
    return (
      <div className={styles.page}>
        <h1 className={styles.h1}>Er is nog geen inleiding</h1>
        <p className={styles.lead}>Niemand schreef er al een voor deze workshop.</p>
        <div>{back}</div>
      </div>
    )
  }

  const hasQuiz = quizItems(catalog).length > 0
  const all = chapters(catalog)
  const first = afterIntro(catalog)
  return (
    <div className={styles.page}>
      <header className={styles.head}>
        {intro.kicker && (
          <p className="kicker">
            <RichText text={intro.kicker} />
          </p>
        )}
        <h1 className={styles.h1} id="part-heading" tabIndex={-1}>
          <RichText text={intro.title} />
        </h1>
        {intro.lead && (
          <p className={styles.lead}>
            <RichText text={intro.lead} />
          </p>
        )}
      </header>

      {intro.sections.map((section) => (
        <section key={section.id} className={styles.section} aria-labelledby={`intro-${section.id}`}>
          <BeatBlock block={`sec:${section.id}`} className={styles.sectionHead}>
            <h2 id={`intro-${section.id}`} className={styles.h2}>
              <RichText text={section.title} />
            </h2>
            {section.kind === 'compare' && (
              <p className={styles.columns}>
                {section.columns.map((label, c) => (
                  <span key={c}>
                    <RichText text={label} />
                  </span>
                ))}
              </p>
            )}
          </BeatBlock>
          {section.kind === 'compare' ? (
            <div className={styles.rows}>
              {section.rows.map((row, i) => {
                const chapter = row.chapter ? all.find((c) => c.id === row.chapter) : undefined
                return (
                  <CompareRowCard
                    key={i}
                    columns={section.columns}
                    row={row}
                    block={chapter ? undefined : `sec:${section.id}:r:${i}`}
                    told={chapter ? <a href={chapterHref(chapter.id)}>Verteld bij hoofdstuk {chapter.number}: {plainText(chapter.title)}</a> : undefined}
                  />
                )
              })}
            </div>
          ) : section.kind === 'picture' && section.visual ? (
            <div className={styles.picture}>
              <VisualView visual={section.visual} />
              <Say text={section.say} />
            </div>
          ) : section.kind === 'path' ? (
            <div className={styles.points}>
              <Say text={section.say} />
              {all.map((c) => (
                <BeatBlock key={c.id} block={`sec:${section.id}:c:${c.id}`} className={styles.point}>
                  <p className={styles.pointText}>
                    <a href={chapterHref(c.id)}>
                      Hoofdstuk {c.number}: {plainText(c.title)}
                    </a>
                  </p>
                  {c.growth && (
                    <p className={styles.growth}>
                      <RichText text={c.growth} />
                    </p>
                  )}
                </BeatBlock>
              ))}
            </div>
          ) : (
            <div className={styles.points}>
              {section.points.map((p, i) => (
                <BeatBlock key={i} block={`sec:${section.id}:p:${i}`} className={styles.point}>
                  <p className={styles.pointText}>
                    <RichText text={p.text} />
                  </p>
                  <Say text={p.say} />
                </BeatBlock>
              ))}
            </div>
          )}
        </section>
      ))}

      <div className={styles.actions}>
        <LinkButton variant="primary" size="lg" href={first?.href ?? '#/'} icon={<ArrowRightIcon />}>
          {first ? `Verder: ${first.label}` : "Naar de scenario's"}
        </LinkButton>
        {hasQuiz && (
          <LinkButton size="lg" href="#/quiz" icon={<ArrowRightIcon />}>
            Open de quiz
          </LinkButton>
        )}
        {back}
      </div>
    </div>
  )
}
