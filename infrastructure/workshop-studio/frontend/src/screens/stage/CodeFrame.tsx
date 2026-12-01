import type { Scenario } from '../../api/types'
import { techText } from '../../lib/techNames'
import { RichText } from '../../components/Term'
import { StatusBadge } from '../../components/StatusBadge'
import { baseName } from '../../lib/code'
import type { StageView } from '../../lib/stage/beats'
import { Fit } from './Fit'
import { StageCode } from './StageCode'
import f from './frames.module.css'
import s from './StageCode.module.css'

/** Part 3 on the audience screen: one code block per frame (`code:<bi>`), its notes lit one per press. */
export function CodeFrame({ scenario, view, tech = false }: { scenario: Scenario; view: StageView; tech?: boolean }) {
  const bi = Number(/^code:(\d+)$/.exec(view.frame ?? '')?.[1] ?? -1)
  const block = scenario.code[bi]
  if (!block) return <section className={f.frame} data-frame="code" />
  const k = /^code:\d+:note:(\d+)$/.exec(view.current?.id ?? '')?.[1]
  const note = k ? Number(k) : null
  return (
    <section className={`${f.frame} ${f.top} ${s.frameRows}`} data-frame={`code:${bi}`}>
      <header className={s.head}>
        {scenario.code.length > 1 && (
          <p className={f.kicker}>
            Blok {bi + 1} van {scenario.code.length}
          </p>
        )}
        <h1 className={s.title}>
          <RichText text={block.title} />
        </h1>
        <p className={s.file}>
          <span>{block.file_label ? <RichText text={block.file_label} /> : baseName(block.file)}</span>
          {block.status && <StatusBadge status={block.status} />}
        </p>
        {/* a technical deep-dive: the real names, for the listener who asked for them */}
        {tech && (
          <p className={s.tech} data-code-tech="">
            <code>{block.file}</code>
            {techText(scenario.tech) && <span>{techText(scenario.tech)}</span>}
          </p>
        )}
      </header>
      <Fit className={s.fit} start={1.45} align="start" fitKey={`${scenario.id}:${bi}`}>
        <StageCode block={block} note={note} />
      </Fit>
    </section>
  )
}
