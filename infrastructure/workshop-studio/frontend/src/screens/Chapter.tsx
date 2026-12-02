import { useEffect } from 'react'
import { LinkButton } from '../components/LinkButton'
import { SkeletonLines } from '../components/Skeleton'
import { BeatBlock } from '../components/StageMark'
import { RichText } from '../components/Term'
import { ArrowRightIcon, ChevronLeftIcon } from '../components/icons'
import { plainText } from '../lib/glossary'
import { afterChapter, chapterHref, chapterRows, chapters } from '../lib/story'
import { useStudio } from '../lib/studio'
import { TopicLinks } from '../components/TopicLinks'
import { VdpLine } from '../components/VdpBadge'
import { vdpNote } from '../lib/vdp'
import { CompareRowCard, Say } from './Intro'
import styles from './Intro.module.css'

/**
 * A chapter of the talk (`#/c/<group id>`): the moment in a project's growth, why it hurts, the rows of the
 * comparison that belong to it, and one topic per scenario with the quick ways into its question, its parts and its demo. This page shows everything, with the lines for the
 * presenter; the audience screen gets it one press at a time (screens/stage/ChapterFrame).
 */
export function Chapter({ id }: { id: string }) {
  const { catalog } = useStudio()
  const all = chapters(catalog)
  const chapter = all.find((c) => c.id === id) ?? null

  useEffect(() => {
    document.title = chapter ? `${plainText(chapter.title)} · Workshop Studio` : 'Workshop Studio'
    return () => {
      document.title = 'Workshop Studio'
    }
  }, [chapter])
  const ready = !!chapter
  useEffect(() => {
    if (!ready) return
    window.scrollTo?.({ top: 0 })
    document.getElementById('part-heading')?.focus({ preventScroll: true })
  }, [ready, id])

  const back = (
    <LinkButton variant="quiet" href="#/" icon={<ChevronLeftIcon />}>
      Terug naar alle scenario's
    </LinkButton>
  )
  if (!catalog) {
    return (
      <div className={styles.page}>
        <SkeletonLines lines={5} label="Hoofdstuk wordt geladen" />
      </div>
    )
  }
  if (!chapter) {
    return (
      <div className={styles.page}>
        <h1 className={styles.h1}>Dit hoofdstuk bestaat niet</h1>
        <p className={styles.lead}>De link is misschien oud. Kies er een uit de lijst.</p>
        <div>{back}</div>
      </div>
    )
  }

  const rows = chapterRows(catalog, id)
  const first = afterChapter(catalog, id)
  const previous = all[chapter.number - 2]
  return (
    <div className={styles.page}>
      <header className={styles.head}>
        <p className="kicker">
          Hoofdstuk {chapter.number} van {chapter.total}
        </p>
        <h1 className={styles.h1} id="part-heading" tabIndex={-1}>
          <RichText text={chapter.title} />
        </h1>
        {chapter.blurb && (
          <p className={styles.lead}>
            <RichText text={chapter.blurb} />
          </p>
        )}
      </header>

      {(chapter.growth || (chapter.why ?? []).length > 0) && (
        <section className={styles.section} aria-labelledby="chapter-why">
          <div className={styles.sectionHead}>
            <h2 id="chapter-why" className={styles.h2}>
              Waarom het dan pijn doet
            </h2>
          </div>
          <div className={styles.points}>
            {chapter.growth && (
              <BeatBlock block="growth" className={styles.point}>
                <p className={styles.pointText}>
                  <RichText text={chapter.growth} />
                </p>
              </BeatBlock>
            )}
            {(chapter.why ?? []).map((p, i) => (
              <BeatBlock key={i} block={`why:${i}`} className={styles.point}>
                <p className={styles.pointText}>
                  <RichText text={p.text} />
                </p>
                <Say text={p.say} />
              </BeatBlock>
            ))}
          </div>
        </section>
      )}

      {rows.length > 0 && (
        <section className={styles.section} aria-labelledby="chapter-rows">
          <div className={styles.sectionHead}>
            <h2 id="chapter-rows" className={styles.h2}>
              Dezelfde drie vragen
            </h2>
          </div>
          <div className={styles.rows}>
            {rows.map(({ row, columns }, n) => (
              <CompareRowCard key={n} columns={columns} row={row} block={`r:${n}`} />
            ))}
          </div>
        </section>
      )}

      <section className={styles.section} aria-labelledby="chapter-list">
        <div className={styles.sectionHead}>
          <h2 id="chapter-list" className={styles.h2}>
            Wat dit hoofdstuk toont
          </h2>
        </div>
        <BeatBlock block="list" className={styles.point}>
          <p className={styles.growth}>
            Elk onderwerp krijgt één dia in het verhaal: wat er misloopt, het idee en de tekening. De vraag, het scenario en de demo zijn zijsprongen.
          </p>
        </BeatBlock>
        <div className={styles.points}>
          {chapter.scenarios.map((s) => (
            <BeatBlock key={s.id} block={`t:${s.id}`} className={styles.point}>
              <h3 className={styles.topic}>{plainText(s.title)}</h3>
              {(s.pain || s.promise) && (
                <p className={styles.topicLine}>
                  <span className={styles.seeLabel}>Wat loopt er mis</span>
                  <RichText text={s.pain || s.promise} />
                </p>
              )}
              {s.idea?.headline && (
                <p className={styles.topicLine}>
                  <span className={styles.seeLabel}>Het idee</span>
                  <RichText text={s.idea.headline} />
                </p>
              )}
              <VdpLine mark={s.vdp} note={vdpNote(s)} size="sm" />
              <TopicLinks scenario={s} />
            </BeatBlock>
          ))}
        </div>
      </section>

      <div className={styles.actions}>
        {first && (
          <LinkButton variant="primary" size="lg" href={first.href} icon={<ArrowRightIcon />}>
            Verder: {first.label}
          </LinkButton>
        )}
        {previous && (
          <LinkButton href={chapterHref(previous.id)} icon={<ChevronLeftIcon />}>
            Hoofdstuk {previous.number}
          </LinkButton>
        )}
        {back}
      </div>
    </div>
  )
}
