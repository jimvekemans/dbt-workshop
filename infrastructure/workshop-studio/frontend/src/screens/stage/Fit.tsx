import { useLayoutEffect, useRef } from 'react'
import type { ReactNode } from 'react'
import { cx } from '../../lib/cx'
import styles from './Fit.module.css'

/** The sizes tried, largest first: the content is drawn at the first one at which it fits its box. */
const ZOOMS = [2.4, 2.2, 2, 1.8, 1.6, 1.45, 1.3, 1.15, 1, 0.92, 0.84, 0.76, 0.68, 0.6, 0.52, 0.45, 0.38] as const

/**
 * Draws what is inside as large as fits the box it is given, so a frame of the audience screen never scrolls and
 * never wastes the wall: a wide picture, a long table or a tall mail is drawn smaller, never cut; a small picture or
 * two lines of code are drawn larger. It uses CSS `zoom`, so smaller content gets more room to lay itself out, exactly
 * as on a larger screen. `start` is the largest size tried (1 = as written; a picture or a card that was designed for
 * a full page may start above 1). Give `fitKey` a value that changes when the content does, so the size is worked out
 * again from the largest.
 */
export function Fit({ children, className, start = 1, fitKey, align = 'center' }: { children: ReactNode; className?: string; start?: number; fitKey?: string | number; align?: 'center' | 'start' }) {
  const box = useRef<HTMLDivElement>(null)
  const inner = useRef<HTMLDivElement>(null)
  useLayoutEffect(() => {
    const b = box.current
    const el = inner.current
    if (!b || !el) return
    let raf = 0
    // The largest size still allowed. Content that only lays itself out differently in the width it was just given
    // (the timeline switches between columns and rows, a web font arrives) may make the drawing smaller, never larger
    // again: so two layouts cannot answer each other for ever, and the last word is always a size that fits. A new
    // box size or new content starts again from the largest.
    let ceiling: number = start
    let again = true
    const fit = () => {
      raf = 0
      const w = b.clientWidth
      const h = b.clientHeight
      if (!w || !h) return
      if (again) ceiling = start
      again = false
      for (const z of ZOOMS) {
        if (z > ceiling) continue
        el.style.zoom = String(z)
        el.style.width = `${w / z}px`
        ceiling = z
        if (el.scrollHeight * z <= h + 1 && el.scrollWidth * z <= w + 1) return
      }
    }
    // a timer, not an animation frame: a window that is not in front (a second screen behind another window) gets no
    // frames, and the drawing must still be the right size when it is looked at
    const ask = () => {
      if (!raf) raf = window.setTimeout(fit, 16)
    }
    const afresh = () => {
      again = true
      ask()
    }
    fit()
    if (typeof ResizeObserver === 'undefined') return
    const ro = new ResizeObserver((entries) => (entries.some((e) => e.target === b) ? afresh() : ask()))
    ro.observe(b)
    ro.observe(el)
    // data that arrives, a picture that gets another piece
    const mo = new MutationObserver(afresh)
    mo.observe(el, { childList: true, subtree: true, characterData: true })
    return () => {
      ro.disconnect()
      mo.disconnect()
      if (raf) window.clearTimeout(raf)
    }
  }, [start, fitKey])
  return (
    <div ref={box} className={cx(styles.box, className)} data-align={align} data-fit="">
      <div ref={inner} className={styles.inner}>
        {children}
      </div>
    </div>
  )
}
