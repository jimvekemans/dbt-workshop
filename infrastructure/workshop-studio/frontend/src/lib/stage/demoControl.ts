/**
 * What the presenter's demo page can do for "next" on the audience screen: set the demo up, or start a step with the
 * values chosen on the page. The demo part registers itself while it is on screen (one at a time); the stage driver
 * of the same window uses it when the next beat waits on a step, so the clicker keeps the demo going and the
 * presenter never has to leave the audience window to press a button.
 */
export interface DemoControl {
  scenario: string
  /** "Demo klaarzetten". */
  prepare: () => void
  /** Start the step, exactly as its own button does. */
  run: (stepId: string) => void
}

let current: DemoControl | null = null

/** Register the demo page's control; the returned function takes it away again (only if it is still this one). */
export function setDemoControl(control: DemoControl): () => void {
  current = control
  return () => {
    if (current === control) current = null
  }
}

/** The control of this scenario's demo page, if that page is open in this window. */
export function demoControl(scenario: string): DemoControl | null {
  return current?.scenario === scenario ? current : null
}
