import { useShared } from '../lib/stage/shared'
import { STAGE_SCALES, prefsStore, stepScale } from '../lib/stage/cursor'
import { useStageDriver } from '../lib/stage/driver'
import { Button } from './Button'
import { IconButton } from './IconButton'
import { ChevronLeftIcon, ChevronRightIcon } from './icons'
import styles from './StageDock.module.css'

/** After a click on the dock the keys belong to the page again (Space would otherwise press the same button). */
const back = () => document.getElementById('main')?.focus({ preventScroll: true })

/**
 * The presenter's strip while this window drives the audience screen: what the room sees now, what the next press
 * shows, and the few controls. It is a row of the sticky chrome, so nothing at the bottom of the page moves.
 */
export function StageDock() {
  const stage = useStageDriver()
  const prefs = useShared(prefsStore)
  if (!stage.on) return null
  const total = stage.beats.length
  const now = stage.blank
    ? 'Zwart scherm'
    : stage.bridge === 'return'
      ? 'Terug naar het verhaal: waar we waren'
      : stage.bridge === 'leave' && stage.at < 0
        ? 'Zijsprong: waar die over gaat'
        : (stage.current?.label ?? 'De titel van deze pagina')
  const then = stage.bridge === 'return' ? (stage.current?.label ?? 'De titel van deze pagina') : stage.waits ?? stage.starts ?? stage.upcoming?.label ?? (stage.onward ? (stage.onward.startsWith('Terug') ? stage.onward : `Verder naar: ${stage.onward}`) : 'Niets meer op deze pagina')
  const scale = STAGE_SCALES.indexOf(prefs.scale as (typeof STAGE_SCALES)[number])
  const run = (fn: () => void) => () => {
    fn()
    back()
  }
  return (
    <section className={styles.dock} aria-label="Publieksscherm" data-stage-dock="">
      <div className={styles.inner}>
        <p className={styles.state} data-alive={stage.alive ? '' : undefined}>
          <span className={styles.lamp} aria-hidden="true" />
          {stage.alive ? (stage.alive.connected ? 'Publieksscherm volgt' : 'Publieksscherm heeft geen verbinding') : 'Publieksscherm is niet open'}
          {!stage.alive && (
            <button type="button" className={styles.link} onClick={run(stage.start)}>
              Openen
            </button>
          )}
        </p>
        <p className={styles.line} aria-live="polite">
          <span className={styles.k}>Op het scherm</span>
          <b className={styles.v} data-stage-now="">{now}</b>
        </p>
        <p className={styles.line}>
          <span className={styles.k}>Hierna</span>
          <span className={styles.v} data-waits={stage.waits ? '' : undefined} data-stage-next="">{then}</span>
        </p>
        <div className={styles.controls}>
          {total > 0 && (
            <span className={styles.count}>
              {Math.max(0, stage.at + 1)} van {total}
            </span>
          )}
          <Button className={styles.btn} icon={<ChevronLeftIcon />} disabled={stage.at < 0 && stage.bridge !== 'return'} disabledReason="Dit is het begin van de pagina" onClick={run(stage.prev)} aria-keyshortcuts="PageUp ArrowLeft">
            Vorige
          </Button>
          <Button className={styles.btn} variant="primary" icon={<ChevronRightIcon />} disabled={!!stage.waits || (!stage.upcoming && !stage.onward)} disabledReason={stage.waits ?? 'Niets meer op deze pagina'} onClick={run(stage.next)} aria-keyshortcuts="PageDown ArrowRight Space">
            Volgende
          </Button>
          <Button className={styles.btn} aria-pressed={stage.blank} onClick={run(stage.toggleBlank)} aria-keyshortcuts="." title="Maakt het publieksscherm zwart, of toont het opnieuw (toets .)">
            {stage.blank ? 'Scherm tonen' : 'Scherm zwart'}
          </Button>
          <div className={styles.size} role="group" aria-label="Tekstgrootte van het publieksscherm">
            <IconButton label="Kleinere tekst op het publieksscherm" disabled={scale <= 0} disabledReason="Dit is de kleinste tekstgrootte" onClick={run(() => stepScale(-1))}>
              <span className={styles.small} aria-hidden="true">A</span>
            </IconButton>
            <IconButton label="Grotere tekst op het publieksscherm" disabled={scale >= STAGE_SCALES.length - 1} disabledReason="Dit is de grootste tekstgrootte" onClick={run(() => stepScale(1))}>
              <span className={styles.large} aria-hidden="true">A</span>
            </IconButton>
          </div>
          <Button className={styles.btn} variant="quiet" onClick={run(stage.stop)} title="Dit venster stuurt het publieksscherm niet meer">
            Stoppen
          </Button>
        </div>
      </div>
    </section>
  )
}
