import type { VdpMark } from '../api/types'
import { cx } from '../lib/cx'
import { isVdpMark, VDP_WORDS } from '../lib/vdp'
import { StatusMark } from './Status'
import { RichText } from './Term'
import styles from './VdpBadge.module.css'

/** The shape of each mark, so it survives greyscale: a tick, a half-filled circle, an empty dashed circle. */
function Shape({ mark }: { mark: VdpMark }) {
  if (mark === 'as_is') return <StatusMark state="ok" size="1em" />
  if (mark === 'missing') return <StatusMark state="idle" size="1em" />
  return (
    <svg width="1em" height="1em" viewBox="0 0 20 20" aria-hidden="true" focusable="false">
      <circle cx="10" cy="10" r="8" fill="none" stroke="currentColor" strokeWidth="2.2" />
      <path d="M10 2a8 8 0 010 16z" fill="currentColor" />
    </svg>
  )
}

/**
 * "Bij VDAB: zo in gebruik" (green, a tick), "Bij VDAB: deels" (amber, half a circle) or "Bij VDAB: nog niet" (grey, an
 * empty circle): is this in the client's real platform today. `title` becomes the tooltip (the note). Without a known
 * mark nothing is drawn.
 */
export function VdpBadge({ mark, title, className }: { mark?: VdpMark | string | null; title?: string | null; className?: string }) {
  if (!isVdpMark(mark)) return null
  return (
    <span className={cx(styles.badge, styles[mark], className)} data-vdp={mark} title={title ?? undefined}>
      <Shape mark={mark} />
      <span>{VDP_WORDS[mark]}</span>
    </span>
  )
}

/** The badge with its note next to (or under) it: what is different at the client. `stage` at the foot of a slide. */
export function VdpLine({ mark, note, size = 'md', className }: { mark?: VdpMark | string | null; note?: string | null; size?: 'sm' | 'md' | 'lg' | 'stage'; className?: string }) {
  if (!isVdpMark(mark)) return null
  return (
    <p className={cx(styles.line, styles[size], className)} data-vdp-line={mark}>
      <VdpBadge mark={mark} />
      {note && note.trim() && (
        <span className={styles.note}>
          <RichText text={note} />
        </span>
      )}
    </p>
  )
}
