import type { Scenario } from '../../api/types'
import { RichText } from '../../components/Term'
import { VisualView } from '../../components/VisualView'
import { cx } from '../../lib/cx'
import { partTitle } from '../../lib/router'
import type { StageView } from '../../lib/stage/beats'
import { pictureStart } from '../../lib/stage/beats'
import { Fit } from './Fit'
import f from './frames.module.css'
import s from './PartFrames.module.css'

/** Part 2 on the audience screen, in two slides: the headline with its points, one press each; the picture, piece by piece. */
export function IdeaFrame({ scenario, view }: { scenario: Scenario; view: StageView }) {
  const p = scenario.idea
  const headline = (small: boolean) => (
    <h1 className={cx(f.headline, view.now('headline') && f.enter)} data-small={small || undefined}>
      <RichText text={p.headline} />
    </h1>
  )

  if (view.frame === 'picture') {
    return (
      <section className={cx(f.frame, s.picture)} data-frame="picture">
        <p className={f.kicker}>{partTitle('idea')}</p>
        {headline(true)}
        <Fit start={pictureStart(scenario.idea.visual)} className={s.fit} fitKey={scenario.id}>
          <VisualView visual={p.visual} shown={view.count('visual:')} showCaption={view.has('caption')} />
        </Fit>
      </section>
    )
  }

  const reached = view.count('point:')
  return (
    <section className={cx(f.frame, s.points)} data-frame="points">
      <p className={f.kicker}>{partTitle('idea')}</p>
      {headline(false)}
      <Fit start={1} align="start">
        <ul className={s.list}>
          {p.points.slice(0, reached).map((t, i) => (
            <li key={i} className={cx(view.now(`point:${i}`) && f.enter)}>
              <span>
                <RichText text={t} />
              </span>
            </li>
          ))}
        </ul>
      </Fit>
    </section>
  )
}
