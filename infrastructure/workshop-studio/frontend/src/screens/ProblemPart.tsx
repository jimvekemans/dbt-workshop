import type { Scenario } from '../api/types'
import { Prose, RichText } from '../components/Term'
import { Callout } from '../components/Callout'
import { Reality } from '../components/Reality'
import { StageMark } from '../components/StageMark'
import { VisualView } from '../components/VisualView'
import { partTitle } from '../lib/router'
import { useBeatBlock } from '../lib/stage/driver'
import styles from './parts.module.css'

export function ProblemPart({ scenario }: { scenario: Scenario }) {
  const p = scenario.problem
  const headline = useBeatBlock('headline')
  const visual = useBeatBlock('visual')
  const cost = useBeatBlock('cost')
  const reality = useBeatBlock('reality')
  return (
    <div className={styles.twoCol} data-part="problem">
      <div className={styles.areaHead} {...headline}>
        <p className="kicker">{partTitle('problem')}</p>
        <h2 className={styles.h2} id="part-heading" tabIndex={-1}>
          <RichText text={p.headline} />
        </h2>
        <StageMark block="headline" />
      </div>
      <Prose text={p.story} className={`${styles.story} ${styles.areaText}`} />
      <div className={styles.areaCost}>
        <div {...cost}>
          <Callout tone="bad" title="Wat het kost">
            <RichText text={p.cost} />
          </Callout>
          <StageMark block="cost" />
        </div>
        {scenario.reality?.trim() && (
          <div {...reality}>
            <Reality text={scenario.reality} />
            <StageMark block="reality" />
          </div>
        )}
      </div>
      <div className={`${styles.visual} ${styles.areaVisual}`} {...visual}>
        <VisualView visual={p.visual} />
        <StageMark block="visual" />
      </div>
    </div>
  )
}
