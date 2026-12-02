import type { Catalog } from '../../api/types'
import { RichText } from '../../components/Term'
import { VdpLine } from '../../components/VdpBadge'
import { VisualView } from '../../components/VisualView'
import { cx } from '../../lib/cx'
import { plainText } from '../../lib/glossary'
import { pictureStart } from '../../lib/stage/beats'
import type { StageView } from '../../lib/stage/beats'
import { chapterRows, chapters } from '../../lib/story'
import { vdpNote } from '../../lib/vdp'
import { CompareRowFrame } from './CompareRowFrame'
import { Fit } from './Fit'
import f from './frames.module.css'
import s from './IntroFrame.module.css'

/**
 * A chapter of the talk on the audience screen: the moment in a project's growth and why it hurts (one slide, built
 * up), the rows of the comparison that belong to the chapter (a slide each, cell by cell), what the chapter shows (the
 * titles of its scenarios), and then one slide per scenario: what goes wrong, the idea, and its picture piece by piece.
 */
export function ChapterFrame({ catalog, groupId, view }: { catalog: Catalog; groupId: string; view: StageView }) {
  const chapter = chapters(catalog).find((c) => c.id === groupId)
  const frame = view.frame
  if (!chapter || !frame) return null
  const place = `Hoofdstuk ${chapter.number} van ${chapter.total}`

  if (frame.startsWith('r:')) {
    const rows = chapterRows(catalog, groupId)
    const n = Number(frame.slice(2))
    const found = rows[n]
    if (!found) return null
    return <CompareRowFrame id={frame} kicker={`${place} · ${plainText(chapter.title)}`} row={found.row} columns={found.columns} view={view} trail={rows.map((r) => r.row.topic)} at={n} />
  }

  if (frame.startsWith('t:')) {
    const sc = chapter.scenarios.find((x) => `t:${x.id}` === frame)
    if (!sc) return null
    const pieces = view.count(`${frame}:v:`)
    const idea = view.has(`${frame}:idea`)
    const atVdab = view.has(`${frame}:vdp`)
    return (
      <section className={cx(f.frame, f.top, s.topicFrame)} data-frame={frame}>
        <p className={f.kicker}>
          {place} · {plainText(sc.title)}
        </p>
        <div className={s.pain} data-small={idea ? '' : undefined}>
          <p className={s.painLabel}>Wat loopt er mis</p>
          <h1 className={s.painText}>
            <RichText text={sc.pain || sc.promise} />
          </h1>
        </div>
        {idea && sc.idea && (
          <div className={cx(s.idea, view.now(`${frame}:idea`) && f.enter)}>
            <p className={s.painLabel}>Het idee</p>
            <p className={s.ideaText}>
              <RichText text={sc.idea.headline} />
            </p>
          </div>
        )}
        {pieces > 0 && sc.idea?.visual ? (
          <Fit start={pictureStart(sc.idea.visual)} fitKey={frame}>
            <VisualView visual={sc.idea.visual} shown={pieces} />
          </Fit>
        ) : (
          <span />
        )}
        {atVdab ? <VdpLine mark={sc.vdp} note={vdpNote(sc)} size="stage" className={cx(view.now(`${frame}:vdp`) && f.enter)} /> : <span />}
      </section>
    )
  }

  if (frame === 'list') {
    return (
      <section className={cx(f.frame, f.top, s.listFrame)} data-frame="list">
        <p className={f.kicker}>{place}</p>
        <h1 className={f.headline} data-small="">
          <RichText text={chapter.title} />
        </h1>
        <Fit align="start" start={1.7} fitKey={`${groupId}:list`}>
          <ol className={s.scenarios}>
            {chapter.scenarios.map((sc) => (
              <li key={sc.id}>{plainText(sc.title)}</li>
            ))}
          </ol>
        </Fit>
      </section>
    )
  }

  return (
    <section className={cx(f.frame, s.points)} data-frame="open">
      <p className={f.kicker}>
        {place} · {plainText(chapter.title)}
      </p>
      {chapter.growth && view.has('growth') && (
        <h1 className={cx(s.growth, view.now('growth') && f.enter)} data-small={view.count('why:') > 0 ? '' : undefined}>
          <RichText text={chapter.growth} />
        </h1>
      )}
      <ol className={s.list}>
        {(chapter.why ?? []).map((p, i) =>
          view.has(`why:${i}`) ? (
            <li key={i} className={cx(view.now(`why:${i}`) && f.enter)}>
              <RichText text={p.text} />
            </li>
          ) : null,
        )}
      </ol>
    </section>
  )
}
