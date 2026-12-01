import { RichText } from './Term'
import styles from './VisualCaption.module.css'

/** `hidden`: the audience screen has not reached the caption yet; it keeps its place so the picture does not move when it appears. */
export function VisualCaption({ text, hidden }: { text?: string | null; hidden?: boolean }) {
  if (!text) return null
  return (
    <figcaption className={styles.caption} data-hidden={hidden ? '' : undefined}>
      <RichText text={text} />
    </figcaption>
  )
}
