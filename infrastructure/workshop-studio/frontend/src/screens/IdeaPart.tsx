import type { Scenario } from '../api/types'
import { RichText } from '../components/Term'
import { StageMark } from '../components/StageMark'
import { VisualView } from '../components/VisualView'
import { partTitle } from '../lib/router'
import { useBeatBlock } from '../lib/stage/driver'
import styles from './parts.module.css'

/** One point of the idea; a component of its own because every point is a block of the audience screen. */
function Point({ index, text }: { index: number; text: string }) {
  const block = `point:${index}`
  const mark = useBeatBlock(block)
  return (
    <li {...mark}>
      <span>
        <RichText text={text} />
        <StageMark block={block} />
      </span>
    </li>
  )
}

export function IdeaPart({ scenario }: { scenario: Scenario }) {
  const p = scenario.idea
  const headline = useBeatBlock('headline')
  const visual = useBeatBlock('visual')
  return (
    <div className={styles.twoCol} data-part="idea">
      <div className={styles.areaHead} {...headline}>
        <p className="kicker">{partTitle('idea')}</p>
        <h2 className={styles.h2} id="part-heading" tabIndex={-1}>
          <RichText text={p.headline} />
        </h2>
        <StageMark block="headline" />
      </div>
      <ul className={`${styles.points} ${styles.areaText}`}>
        {p.points.map((t, i) => (
          <Point key={i} index={i} text={t} />
        ))}
      </ul>
      <div className={`${styles.visual} ${styles.areaVisual}`} {...visual}>
        <VisualView visual={p.visual} />
        <StageMark block="visual" />
      </div>
    </div>
  )
}
