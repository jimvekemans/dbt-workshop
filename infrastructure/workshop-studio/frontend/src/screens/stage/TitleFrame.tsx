import type { ReactNode } from 'react'
import { RichText } from '../../components/Term'
import f from './frames.module.css'

/** The neutral slide a screen starts with: nothing on it gives away what comes next. */
export function TitleFrame({ kicker, title, note }: { kicker?: string | null; title: string; note?: ReactNode }) {
  return (
    <section className={f.frame} data-frame="title">
      {kicker && (
        <p className={f.kicker}>
          <RichText text={kicker} />
        </p>
      )}
      <h1 className={f.title}>
        <RichText text={title} />
      </h1>
      {note && <p className={f.note}>{note}</p>}
    </section>
  )
}
