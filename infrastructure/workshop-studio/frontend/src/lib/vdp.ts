import type { VdpMark } from '../api/types'

/** The words of the mark at the client, everywhere (badges, the topic slide, the closing overview). */
export const VDP_WORDS: Record<VdpMark, string> = {
  as_is: 'Bij VDAB: zo in gebruik',
  partial: 'Bij VDAB: deels',
  missing: 'Bij VDAB: nog niet',
}

export function isVdpMark(x: unknown): x is VdpMark {
  return x === 'as_is' || x === 'partial' || x === 'missing'
}

/** "4 van 7 stappen zo in gebruik, 2 deels, 1 nog niet": the stages of a flow by their mark (null without any mark). */
export function stagesLine(steps: readonly { vdp?: VdpMark | string | null }[] | null | undefined): string | null {
  const marks = (steps ?? []).map((s) => s.vdp).filter(isVdpMark)
  if (marks.length === 0) return null
  const count = (m: VdpMark) => marks.filter((x) => x === m).length
  const [asIs, partial, missing] = [count('as_is'), count('partial'), count('missing')]
  const parts: string[] = []
  if (asIs > 0) parts.push(`${asIs} zo in gebruik`)
  if (partial > 0) parts.push(`${partial} deels`)
  if (missing > 0) parts.push(`${missing} nog niet`)
  const noun = marks.length === 1 ? 'stap' : 'stappen'
  return `${parts[0]!.replace(/^(\d+)/, `$1 van ${marks.length} ${noun}`)}${parts.length > 1 ? ', ' + parts.slice(1).join(', ') : ''}.`
}

/** What a scenario's mark says in words: its own note, or for a flow the count of its stages. */
export function vdpNote(s: { kind?: string | null; vdp_note?: string | null; steps?: readonly { vdp?: VdpMark | string | null }[] | null }): string | null {
  if (s.vdp_note && s.vdp_note.trim()) return s.vdp_note
  return s.kind === 'flow' ? stagesLine(s.steps) : null
}
