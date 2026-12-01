import type { Catalog, Intro } from '../../api/types'
import { RichText } from '../../components/Term'
import { VisualView } from '../../components/VisualView'
import { cx } from '../../lib/cx'
import { pictureStart } from '../../lib/stage/beats'
import type { StageView } from '../../lib/stage/beats'
import { chapters } from '../../lib/story'
import { CompareRowFrame } from './CompareRowFrame'
import { Fit } from './Fit'
import f from './frames.module.css'
import s from './IntroFrame.module.css'

/**
 * The introduction on the audience screen, one slide per section: points that come one by one, a picture that is
 * built piece by piece, the path of the chapters (each with its moment in a project's growth), and for a comparison
 * its three column names and then one slide per row that no chapter tells. What the presenter tells with it (`say`)
 * is never drawn here.
 */
export function IntroFrame({ intro, catalog, view }: { intro: Intro; catalog: Catalog; view: StageView }) {
  const frame = view.frame
  if (!frame) return null
  const [, sid, kind, n] = frame.split(':')
  const section = intro.sections.find((x) => x.id === sid)
  if (!section) return null
  const base = `sec:${section.id}`

  if (kind === 'r') {
    const row = section.rows[Number(n)]
    if (!row) return null
    const here = section.rows.flatMap((r, i) => (r.chapter ? [] : [{ topic: r.topic, i }]))
    return <CompareRowFrame id={frame} kicker={section.title} row={row} columns={section.columns} view={view} trail={here.map((x) => x.topic)} at={here.findIndex((x) => x.i === Number(n))} />
  }

  const kicker = intro.kicker ? (
    <p className={f.kicker}>
      <RichText text={intro.kicker} />
    </p>
  ) : null

  if (section.kind === 'picture' && section.visual) {
    // a picture that is shown whole has one beat, named after its last piece
    const whole = section.build === false && view.count(`${base}:v:`) > 0
    const pieces = whole ? Number.MAX_SAFE_INTEGER : view.count(`${base}:v:`)
    return (
      <section className={cx(f.frame, pieces > 0 && s.picture)} data-frame={frame}>
        {kicker}
        <h1 className={f.headline} data-small={pieces > 0 ? '' : undefined}>
          <RichText text={section.title} />
        </h1>
        {pieces > 0 && (
          <Fit start={pictureStart(section.visual)} fitKey={frame}>
            <VisualView visual={section.visual} shown={whole ? undefined : pieces} showCaption={whole || view.has(`${base}:caption`)} />
          </Fit>
        )}
      </section>
    )
  }

  return (
    <section className={cx(f.frame, section.kind === 'path' ? s.pathFrame : s.points)} data-frame={frame}>
      {kicker}
      <h1 className={f.headline} data-small={section.kind === 'path' ? '' : undefined}>
        <RichText text={section.title} />
      </h1>
      {section.kind === 'compare' && (
        <ol className={s.columns}>
          {section.columns.map((label, c) => (
            <li key={c} className={cx(s.columnCard, c === section.columns.length - 1 && s.ours)}>
              <RichText text={label} />
            </li>
          ))}
        </ol>
      )}
      {section.kind === 'path' && (
        <Fit align="start" start={1.15} fitKey={frame}>
          <ol className={s.path}>
            {chapters(catalog).map((c) => {
              const beat = `${base}:c:${c.id}`
              return (
                <li key={c.id} className={cx(s.chapter, !view.has(beat) && f.hidden, view.now(beat) && f.enter)} data-chapter={view.has(beat) ? c.id : undefined}>
                  <span className={s.number} aria-hidden="true">{c.number}</span>
                  <span className={s.chapterText}>
                    <b>
                      <RichText text={c.title} />
                    </b>
                    {c.growth && (
                      <span>
                        <RichText text={c.growth} />
                      </span>
                    )}
                  </span>
                </li>
              )
            })}
          </ol>
        </Fit>
      )}
      {section.kind === 'points' && (
        <ol className={s.list}>
          {section.points.map((p, i) => {
            const beat = `${base}:p:${i}`
            return view.has(beat) ? (
              <li key={i} className={cx(view.now(beat) && f.enter)}>
                <RichText text={p.text} />
              </li>
            ) : null
          })}
        </ol>
      )}
    </section>
  )
}
