import type { ActionResult, DemoStep, LiveEvidence, StepDef, StepStatus } from '../api/types'

/** The words of a step's state; the same on the presenter's card and on the audience screen. */
export const STEP_WORDS = { running: 'Bezig', done: 'Klaar', failed: 'Mislukt', stopped: 'Gestopt' } as const
/** The mark of a progress line per action status. */
export const ACTION_STATE = { todo: 'idle', running: 'running', done: 'ok', failed: 'bad' } as const

export interface StepView {
  status: StepStatus
  running: boolean
  done: boolean
  failed: boolean
  stopped: boolean
  /** The step ran but the result still shows the problem ("Net niet"). */
  notQuite: boolean
  /** The live items once the step has them, else what the scenario file says it will show. */
  evidence: LiveEvidence[]
  failedAction: ActionResult | undefined
  /** What the step ended with: the live text, else the scenario's own. */
  outcomeText: string | null | undefined
}

export function stepView(def: StepDef, state: DemoStep | null): StepView {
  const status = state?.status ?? 'todo'
  const done = status === 'done'
  return {
    status,
    running: status === 'running',
    done,
    failed: status === 'failed',
    stopped: status === 'stopped',
    notQuite: done && state?.outcome_kind === 'not_quite',
    evidence: state && state.evidence.length > 0 ? state.evidence : def.show,
    failedAction: state?.actions.find((a) => a.status === 'failed'),
    outcomeText: state?.outcome || def.outcome,
  }
}

/** The second half of a progress line, or null when it only repeats the label. */
export function actionSummary(a: ActionResult): string | null {
  return a.summary && a.summary.replace(/\.$/, '') !== a.label.replace(/\.$/, '') ? a.summary : null
}
