import { useMemo } from 'react'
import type { CSSProperties } from 'react'
import type { CodeBlockData } from '../../api/types'
import { RichText } from '../../components/Term'
import { baseName, indentOf, segments } from '../../lib/code'
import { highlightLines } from '../../lib/highlight'
import f from './frames.module.css'
import s from './StageCode.module.css'

/**
 * A code block for the room: the real code, dimmed (it is proof, nobody reads it), and one note lit at a time. The notes
 * sit in a fixed panel, not under their line, so the code never moves when the note changes. Same note numbering as
 * `CodeBlock`: the k-th line that has a note is note k. Long runs without a note are one quiet row.
 */
export function StageCode({ block, note }: { block: CodeBlockData; note: number | null }) {
  const html = useMemo(() => highlightLines(block.lines.map((l) => l.text), block.language), [block])
  const noteOf: Record<number, number> = {}
  let count = 0
  block.lines.forEach((l, i) => {
    if (l.note) noteOf[i] = ++count
  })
  const lit = note === null ? undefined : block.lines.findIndex((_, i) => noteOf[i] === note)
  const text = lit !== undefined && lit >= 0 ? block.lines[lit]?.note : undefined
  const range = (start: number, end: number) => {
    const a = block.lines[start]?.n
    const b = block.lines[end - 1]?.n
    return a === b ? `regel ${a}` : `regels ${a}–${b}`
  }

  return (
    <div className={s.wrap} data-stage-code="">
      <div className={s.code} role="group" aria-label={`Code uit ${block.file_label || baseName(block.file)}`}>
        {segments(block.lines, new Set()).map((seg) => {
          if (seg.kind !== 'line') return <div key={`g${seg.start}`} className={s.gap} data-gap="">… {range(seg.start, seg.end)}</div>
          const l = block.lines[seg.i]!
          const k = noteOf[seg.i]
          return (
            <div key={l.n} className={s.row} data-note={k} data-lit={k !== undefined && k === note ? '' : undefined}>
              <span className={s.num} aria-hidden="true">{l.n}</span>
              <span className={s.mark} aria-hidden="true">{k && <b className={s.badge}>{k}</b>}</span>
              <code className={s.text} style={{ '--ind': `${indentOf(l.text)}ch` } as CSSProperties}>
                <span dangerouslySetInnerHTML={{ __html: html[seg.i] || ' ' }} />
              </code>
            </div>
          )
        })}
      </div>
      <div className={s.panel} data-note-panel="">
        {/* every note of the block, out of sight in the same place: the panel is as tall as the longest one from the
            first moment, so the block is drawn at one size whatever note is lit */}
        {block.lines.map((l, i) =>
          l.note ? (
            <div key={`ghost-${i}`} className={`${s.note} ${s.ghost}`} aria-hidden="true" data-ghost="">
              <b className={`${s.badge} ${s.big}`}>{noteOf[i]}</b>
              <span className={s.noteText}>
                <RichText text={l.note} />
              </span>
            </div>
          ) : null,
        )}
        {text && note !== null && (
          <div key={note} className={`${s.note} ${f.enter}`} role="note">
            <b className={`${s.badge} ${s.big}`} aria-hidden="true">{note}</b>
            <span className="sr-only">Opmerking {note}: </span>
            <span className={s.noteText}>
              <RichText text={text} />
            </span>
          </div>
        )}
      </div>
    </div>
  )
}
