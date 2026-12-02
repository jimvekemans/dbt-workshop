import { useMemo } from 'react'
import type { Catalog } from '../../api/types'
import { StatusBadge } from '../../components/StatusBadge'
import { RichText } from '../../components/Term'
import { plainText } from '../../lib/glossary'
import { quizItems, score, useQuiz } from '../../lib/quiz'
import { buildRoadmap } from '../../lib/roadmap'
import type { RoadmapRow } from '../../lib/roadmap'
import { roadmapAreas } from '../../lib/stage/beats'
import type { StageView } from '../../lib/stage/beats'
import { chapters } from '../../lib/story'
import { VdpBadge } from '../../components/VdpBadge'
import { Fit } from './Fit'
import f from './frames.module.css'
import s from './RoadmapFrame.module.css'

function Rows({ rows }: { rows: RoadmapRow[] }) {
  return (
    <ul className={s.rows}>
      {rows.map((r) => (
        <li key={r.key} className={s.row}>
          <RichText text={r.feature} />
          {r.vdp === 'partial' && <> <VdpBadge mark="partial" className={s.partial} /></>}
        </li>
      ))}
    </ul>
  )
}

/**
 * The closing overview on the audience screen: the intro, then one slide per chapter (and one per area of rows without
 * a demo) with what is in place today beside what is a next step, then the closing line. Only the names of the features:
 * what goes wrong without them is what the presenter tells.
 */
export function RoadmapFrame({ catalog, view }: { catalog: Catalog; view: StageView }) {
  const roadmap = catalog.roadmap
  const built = useMemo(() => buildRoadmap(catalog), [catalog])
  const quiz = useQuiz()
  const room = useMemo(() => score(quizItems(catalog), quiz), [catalog, quiz])
  const frame = view.frame
  if (!roadmap || !frame) return null

  if (frame === 'intro') {
    return (
      <section className={f.frame} data-frame="intro">
        <p className={f.kicker}>Het einde van de workshop</p>
        <h1 className={f.headline}>
          <RichText text={roadmap.title} />
        </h1>
        <p className={s.lead}>
          <RichText text={roadmap.intro} />
        </p>
        <p className={s.counts}>
          <span><StatusBadge status="today" /> <b>{built.today}</b></span>
          <span><StatusBadge status="next" /> <b>{built.next}</b></span>
        </p>
      </section>
    )
  }
  if (frame === 'closing') {
    return (
      <section className={f.frame} data-frame="closing">
        <p className={f.kicker}>Het einde van de workshop</p>
        <p className={s.closing}>
          <RichText text={roadmap.closing ?? ''} />
        </p>
        {room.counted > 0 && (
          <p className={s.room}>
            De zaal koos {room.agreed} van de {room.counted} keer wat het platform doet.
          </p>
        )}
      </section>
    )
  }

  // one chapter (or one area of rows without a demo): what is in place today beside what is a next step
  const [kind, ref] = frame.split(':')
  const chapter = kind === 'g' ? chapters(catalog).find((c) => c.id === ref) : undefined
  const area = kind === 'a' ? roadmapAreas(catalog)[Number(ref)] : undefined
  if (!chapter && area === undefined) return null
  const columns = built.sections.map((section) => ({
    status: section.status,
    rows: chapter ? (section.groups.find((g) => g.id === chapter.id)?.blocks.flatMap((b) => b.rows) ?? []) : (section.areas.find((a) => a.area === area)?.rows ?? []),
  }))
  return (
    <section className={`${f.frame} ${f.top} ${s.group}`} data-frame={frame}>
      <p className={f.kicker}>{chapter ? `Hoofdstuk ${chapter.number} van ${chapter.total}` : 'Ook nog'}</p>
      <h1 className={f.headline} data-small="">
        {chapter ? <RichText text={chapter.title} /> : plainText(area ?? '')}
      </h1>
      <Fit align="start" start={1.5} fitKey={frame}>
        <div className={s.columns}>
          {columns.map((c) => (
            <div key={c.status} className={s.block} data-status={c.status}>
              <p className={s.badge}>
                <StatusBadge status={c.status} /> <b>{c.rows.length}</b>
              </p>
              <Rows rows={c.rows} />
            </div>
          ))}
        </div>
      </Fit>
    </section>
  )
}
