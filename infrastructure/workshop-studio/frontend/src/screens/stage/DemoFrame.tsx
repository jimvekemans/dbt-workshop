import type { NumberTrails, VersionTags } from '../../api/adapt'
import { versionKey } from '../../api/adapt'
import type { Scenario, ServerState, StepDef } from '../../api/types'
import { Callout } from '../../components/Callout'
import { EvidencePair } from '../../components/EvidencePair'
import { EvidenceView } from '../../components/EvidenceView'
import { Reality } from '../../components/Reality'
import { Status, StatusMark } from '../../components/Status'
import { StatusBadge } from '../../components/StatusBadge'
import { VdpBadge } from '../../components/VdpBadge'
import { RichText } from '../../components/Term'
import { cx } from '../../lib/cx'
import { valueWords } from '../../lib/inputs'
import { inputsStore } from '../../lib/stage/cursor'
import { useShared } from '../../lib/stage/shared'
import type { StageView } from '../../lib/stage/beats'
import { demoFor, stepState } from '../../lib/store'
import { ACTION_STATE, STEP_WORDS, stepView } from '../../lib/stepView'
import { finalEvidence } from '../StepCard'
import { Fit } from './Fit'
import f from './frames.module.css'
import s from './DemoFrame.module.css'

export interface DemoFrameProps {
  scenario: Scenario
  view: StageView
  server: ServerState | null
  /** The version of each environment when a step started, and the values a number showed (see lib/stage/cursor.ts, the mirror). */
  versionBaselines: Record<string, VersionTags>
  numberTrails: NumberTrails
}

/** Which step the slide is about, and which evidence item (`ev`) or the closing slide (`end`), from the frame id. */
function parseFrame(frame: string | null, steps: StepDef[]): { index: number; ev: number | null; end: boolean } | null {
  if (!frame) return null
  for (const [index, def] of steps.entries()) {
    const own = `step:${def.id}`
    if (frame === own) return { index, ev: null, end: false }
    if (frame === `${own}:end`) return { index, ev: null, end: true }
    if (frame.startsWith(`${own}:ev:`)) {
      const j = Number(frame.slice(own.length + 4))
      if (Number.isInteger(j)) return { index, ev: j, end: false }
    }
  }
  return null
}

/**
 * One demo step on the audience screen, one slide per part: the step and what it does, each evidence item alone and
 * large (a changed picture as "Voor | Na"), then what happened. Never the words meant for the presenter, the
 * technical details, input controls or buttons; a step that failed gets one calm sentence.
 */
export function DemoFrame({ scenario, view, server, versionBaselines, numberTrails }: DemoFrameProps) {
  const chosen = useShared(inputsStore)
  const steps = scenario.demo.steps
  const at = parseFrame(view.frame, steps)
  const def = at ? steps[at.index] : undefined
  if (!at || !def) return <section className={f.frame} data-frame="demo" />

  const demo = demoFor(server, scenario.id)
  const state = stepState(demo, def.id)
  const sv = stepView(def, state)
  const sid = def.id
  const own = `step:${sid}`
  const kicker = (
    <p className={f.kicker}>
      Stap {at.index + 1} van {steps.length}
    </p>
  )
  const title = (small: boolean) => (
    <h1 className={f.headline} data-small={small || undefined}>
      <RichText text={def.title} />
    </h1>
  )

  if (sv.failed || sv.stopped) {
    return (
      <section className={f.frame} data-frame="step-stopped">
        {kicker}
        {title(false)}
        <p className={s.calm}>
          {sv.failed ? <Status state="bad">Deze stap is mislukt</Status> : <Status state="idle">{STEP_WORDS.stopped}</Status>}
          <span>{sv.failed ? 'Er is niets stuk.' : 'Er ging niets verloren.'}</span>
        </p>
      </section>
    )
  }

  if (at.ev !== null) {
    const item = sv.evidence[at.ev]
    if (!item) return <section className={f.frame} data-frame="demo" />
    const key = versionKey(scenario.id, sid, at.ev)
    const after = <EvidenceView item={item} stepStatus={sv.status} previous={versionBaselines[key]} trail={numberTrails[key]} />
    const before = item.before_of ? finalEvidence(stepState(demo, item.before_of), item.type) : null
    const onBefore = view.now(`${own}:ev:${at.ev}:before`)
    return (
      <section className={cx(f.frame, s.evidence)} data-frame="evidence" data-evidence={at.ev}>
        {title(true)}
        <Fit start={1.6} fitKey={`${key}:${before ? (onBefore ? 'before' : 'pair') : 'one'}`}>
          <div className={s.holder}>
            {before ? <EvidencePair before={before} after={after} onlyBefore={onBefore} side /> : after}
          </div>
        </Fit>
      </section>
    )
  }

  if (at.end) {
    const text = sv.outcomeText
    return (
      <section className={f.frame} data-frame="end">
        {title(true)}
        {text && view.has(`${own}:outcome`) && (
          <Callout tone={sv.notQuite ? 'warn' : 'good'} role="status" title={sv.notQuite ? 'Net niet' : 'Wat er net gebeurde'} className={cx(s.outcome, view.now(`${own}:outcome`) && f.enter)}>
            <RichText text={text} />
          </Callout>
        )}
        {view.has(`${own}:reality`) && <Reality size="lg" text={def.reality} className={cx(s.reality, view.now(`${own}:reality`) && f.enter)} />}
      </section>
    )
  }

  // the step itself: the title first, then what is happening once it runs
  const run = view.has(`${own}:run`)
  // "next" on the step's title sets the demo up first: the room sees that something happens
  const preparing = !run && server?.job?.kind === 'prepare' && (server.job.scenario === null || server.job.scenario === scenario.id)
  const values = chosen?.key === `${scenario.id}/${sid}` ? def.inputs.map((inp) => `${inp.label}: ${valueWords(inp, chosen.values[inp.id])}`) : []
  const actions = state?.actions ?? []
  return (
    <section className={f.frame} data-frame="step" data-run={run || undefined}>
      {kicker}
      {title(run)}
      {(def.status || def.vdp) && (
        <p className={s.feature}>
          {def.vdp ? <VdpBadge mark={def.vdp} /> : <StatusBadge status={def.status} />}
          {def.feature && <span className={s.featureName}><RichText text={def.feature} /></span>}
        </p>
      )}
      {preparing && (
        <p className={cx(s.state, f.enter)} data-preparing="">
          <Status state="running">De demo wordt klaargezet</Status>
        </p>
      )}
      {run && (
        <div className={cx(s.run, view.now(`${own}:run`) && f.enter)}>
          <p className={s.state}>{sv.done ? <Status state="ok">{STEP_WORDS.done}</Status> : <Status state="running">{STEP_WORDS.running}</Status>}</p>
          {values.length > 0 && <p className={s.values}>{values.join('; ')}</p>}
          {actions.length > 0 && (
            <ol className={s.progress}>
              {actions.map((a, i) => (
                <li key={i} className={s.act} data-state={ACTION_STATE[a.status]}>
                  <StatusMark state={ACTION_STATE[a.status]} />
                  <span>
                    <b>{a.label}</b>
                  </span>
                </li>
              ))}
            </ol>
          )}
        </div>
      )}
    </section>
  )
}
