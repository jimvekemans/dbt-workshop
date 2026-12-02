import type { ReactNode } from 'react'
import { RichText } from '../../components/Term'
import { plainText } from '../../lib/glossary'
import f from './frames.module.css'

/** Longer than this, a title is drawn a size smaller (a scenario's title, not a chapter's two words). */
const LONG_TITLE = 32

/** The neutral slide a screen starts with: nothing on it gives away what comes next. `poster`: the workshop's own title, always large. */
export function TitleFrame({ kicker, title, note, poster = false }: { kicker?: string | null; title: string; note?: ReactNode; poster?: boolean }) {
  return (
    <section className={f.frame} data-frame="title">
      {kicker && (
        <p className={f.kicker}>
          <RichText text={kicker} />
        </p>
      )}
      <h1 className={f.title} data-long={(!poster && plainText(title).length > LONG_TITLE) || undefined}>
        <RichText text={title} />
      </h1>
      {note && <p className={f.note}>{note}</p>}
    </section>
  )
}
