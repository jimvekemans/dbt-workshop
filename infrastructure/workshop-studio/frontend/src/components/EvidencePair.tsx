import type { ReactNode } from 'react'
import type { LiveEvidence } from '../api/types'
import { cx } from '../lib/cx'
import { EvidenceView } from './EvidenceView'
import styles from './EvidencePair.module.css'

/** Small pictures stand side by side as "Before | After"; big ones (charts, tables, lists) are stacked, each complete. */
const PAIRED = new Set(['versions', 'number', 'result', 'pipeline', 'freshness'])

interface Props {
  /** The final evidence of the earlier step: drawn complete and inert. */
  before: LiveEvidence
  /** The new picture, drawn by the caller (it knows the step's state). */
  after: ReactNode
  /** Draw only the "Voor" side: the audience sees the old picture before the new one comes. */
  onlyBefore?: boolean
  /** Always "Voor | Na" side by side, whatever the type (the audience screen: a wall is wider than it is high). */
  side?: boolean
  className?: string
}

/** "Voor | Na" for an evidence item that has a `before_of`. The caller is (or sits in) a size container. */
export function EvidencePair({ before, after, onlyBefore = false, side = false, className }: Props) {
  const layout = onlyBefore ? 'stack' : side ? 'wide' : PAIRED.has(before.type) ? 'side' : 'stack'
  return (
    <div className={cx(styles.pair, className)} data-layout={layout}>
      <div className={styles.beforeSide} role="group" aria-label="Voor">
        <p className={styles.sideLabel}>Voor</p>
        <div className={styles.old} inert>
          <EvidenceView item={before} stepStatus="done" />
        </div>
      </div>
      {!onlyBefore && (
        <div className={styles.afterSide} role="group" aria-label="Na">
          <p className={cx(styles.sideLabel, styles.afterLabel)}>Na</p>
          {after}
        </div>
      )}
    </div>
  )
}
