import type { ReactNode } from 'react'
import { useBeatBlock, useStageDriver } from '../lib/stage/driver'
import styles from './StageMark.module.css'

const WORDS = { live: 'Op het publieksscherm', shown: 'Al getoond', later: 'Nog niet getoond' } as const

/**
 * The small tag on a block of the presenter's page while the audience screen is driven from this window: whether the
 * room sees the block now, saw it, or still has to. A click puts the block on the audience screen (for a question from
 * the room that needs an earlier picture). Nothing is drawn while presenter mode is off.
 */
export function StageMark({ block }: { block: string }) {
  const stage = useStageDriver()
  const state = stage.blockState(block)
  if (!state) return null
  return (
    <button
      type="button"
      className={styles.mark}
      data-state={state}
      data-stage-mark=""
      title={state === 'live' ? 'Dit staat nu op het publieksscherm' : 'Toon dit op het publieksscherm'}
      onClick={() => {
        stage.showBlock(block)
        // the next key press belongs to the page again, not to this button
        document.getElementById('main')?.focus({ preventScroll: true })
      }}
    >
      <span className={styles.dot} aria-hidden="true" />
      {WORDS[state]}
    </button>
  )
}

/**
 * A plain `div` that is a block of the audience screen, with its tag: for the blocks of a list, where the hook of
 * `useBeatBlock` cannot be called per item.
 */
export function BeatBlock({ block, className, children }: { block: string; className?: string; children: ReactNode }) {
  return (
    <div className={className} {...useBeatBlock(block)}>
      <StageMark block={block} />
      {children}
    </div>
  )
}
