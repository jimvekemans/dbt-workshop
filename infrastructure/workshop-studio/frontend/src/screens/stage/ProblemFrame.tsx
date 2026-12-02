import type { Scenario } from '../../api/types'
import { Callout } from '../../components/Callout'
import { Reality } from '../../components/Reality'
import { RichText } from '../../components/Term'
import { VisualView } from '../../components/VisualView'
import { cx } from '../../lib/cx'
import { partTitle } from '../../lib/router'
import type { StageView } from '../../lib/stage/beats'
import { pictureStart } from '../../lib/stage/beats'
import { Fit } from './Fit'
import f from './frames.module.css'
import s from './PartFrames.module.css'

/**
 * Part 1 on the audience screen, in two slides: the headline and the picture, piece by piece; what it costs and what
 * really happened. The story is for the presenter and is never drawn here.
 */
export function ProblemFrame({ scenario, view }: { scenario: Scenario; view: StageView }) {
  const p = scenario.problem
  const headline = (small: boolean) => (
    <h1 className={cx(f.headline, view.now('headline') && f.enter)} data-small={small || undefined}>
      <RichText text={p.headline} />
    </h1>
  )

  if (view.frame === 'cost') {
    return (
      <section className={cx(f.frame, s.cost)} data-frame="cost">
        <p className={f.kicker}>{partTitle('problem')}</p>
        {headline(true)}
        {/* a long cost with a long "Bij ons gebeurd" under it is drawn smaller, never cut */}
        <Fit align="start" start={1.2} fitKey={`${scenario.id}:cost`}>
          <div className={s.costBody}>
            <div className={cx(s.costBox, view.now('cost') && f.enter)}>
              <Callout tone="bad" title="Wat het kost">
                <RichText text={p.cost} />
              </Callout>
            </div>
            {view.has('reality') && <Reality size="lg" text={scenario.reality} className={cx(s.reality, view.now('reality') && f.enter)} />}
          </div>
        </Fit>
      </section>
    )
  }

  const pieces = view.count('visual:')
  const lone = pieces === 0
  return (
    <section className={cx(f.frame, s.picture)} data-frame="picture" data-lone={lone || undefined}>
      <p className={f.kicker}>{partTitle('problem')}</p>
      {headline(!lone)}
      {!lone && (
        <Fit start={pictureStart(scenario.problem.visual)} className={s.fit} fitKey={scenario.id}>
          <VisualView visual={p.visual} shown={pieces} showCaption={view.has('caption')} />
        </Fit>
      )}
    </section>
  )
}
