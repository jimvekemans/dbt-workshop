import type { IntroRow } from '../../api/types'
import { StatusBadge } from '../../components/StatusBadge'
import { RichText } from '../../components/Term'
import { cx } from '../../lib/cx'
import type { StageView } from '../../lib/stage/beats'
import { Fit } from './Fit'
import f from './frames.module.css'
import s from './IntroFrame.module.css'

/**
 * One row of the comparison on the audience screen: the topic, and its three cells one press at a time (what the paid
 * version brings, what a plain project has, what was built), so the difference is told in that order. `id` is the
 * beat of the first cell; the others are `<id>:1` and `<id>:2`. Under it the topics told so far, as a list that grows.
 */
export function CompareRowFrame({ id, kicker, row, columns, view, trail, at = 0 }: { id: string; kicker: string; row: IntroRow; columns: string[]; view: StageView; trail?: string[]; at?: number }) {
  return (
    <section className={cx(f.frame, f.top, s.row)} data-frame={id}>
      <p className={f.kicker}>
        <RichText text={kicker} />
      </p>
      <h1 className={s.topic}>
        <RichText text={row.topic} />
      </h1>
      <Fit align="start" start={1.6} fitKey={id}>
        <ol className={s.cells}>
          {row.cells.map((cell, c) => {
            const beat = c === 0 ? id : `${id}:${c}`
            const last = c === row.cells.length - 1
            return (
              <li key={c} className={cx(s.cell, last && s.ours, !view.has(beat) && f.hidden, view.now(beat) && f.enter)} data-cell={view.has(beat) ? c : undefined}>
                <p className={s.column}>
                  <RichText text={columns[c] ?? ''} />
                </p>
                <p className={s.text}>
                  <RichText text={cell} />
                </p>
                {last && row.status && (
                  <p className={s.badge}>
                    <StatusBadge status={row.status} />
                  </p>
                )}
              </li>
            )
          })}
        </ol>
      </Fit>
      {trail && trail.length > 1 && (
        <ol className={s.trail} aria-label="De lijst tot nu toe">
          {trail.map((topic, i) => (
            <li key={i} className={cx(s.crumb, i > at && f.hidden)} data-now={i === at ? '' : undefined}>
              <RichText text={topic} />
            </li>
          ))}
        </ol>
      )}
    </section>
  )
}
