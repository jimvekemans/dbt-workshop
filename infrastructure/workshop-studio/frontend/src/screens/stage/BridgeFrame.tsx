import type { Catalog, Scenario } from '../../api/types'
import { RichText } from '../../components/Term'
import { lookupTerm, parseGlossary, plainText } from '../../lib/glossary'
import { findCatalogScenario } from '../../lib/store'
import { chapterOf } from '../../lib/story'
import f from './frames.module.css'
import s from './BridgeFrame.module.css'

/** The words of a scenario that have an explanation, in the order they come up (the idea first, then the code). */
function termsOf(scenario: Scenario | null, glossary: Record<string, string>): { word: string; says: string }[] {
  if (!scenario) return []
  const texts = [...scenario.idea.points, scenario.idea.headline, ...scenario.code.flatMap((b) => [b.title, ...b.lines.map((l) => l.note ?? '')])]
  const out: { word: string; says: string }[] = []
  for (const text of texts) {
    for (const seg of parseGlossary(text)) {
      if (seg.kind !== 'term') continue
      const says = lookupTerm(glossary, seg.term)
      if (says && !out.some((t) => t.word.toLowerCase() === seg.label.toLowerCase())) out.push({ word: seg.label, says })
    }
  }
  return out.slice(0, 3)
}

/**
 * The slide between the talk and a side trip. `leave`: the talk pauses; what the trip is about in one plain sentence,
 * and for a technical deep-dive the few words the rest of the room needs to follow it. `return`: the talk is taken up
 * again, with the chapter and the idea the room was at, so nobody has to be gathered again.
 */
export function BridgeFrame({ kind, catalog, topic, scenario, tech }: { kind: 'leave' | 'return'; catalog: Catalog; topic: string; scenario: Scenario | null; tech: boolean }) {
  const entry = findCatalogScenario(catalog, topic)
  const chapter = chapterOf(catalog, topic)
  if (!entry) return null
  const idea = entry.idea?.headline || entry.promise
  if (kind === 'return') {
    return (
      <section className={f.frame} data-frame="return">
        <p className={f.kicker}>Terug naar het verhaal{chapter ? ` · hoofdstuk ${chapter.number} van ${chapter.total}` : ''}</p>
        {chapter && (
          <h1 className={f.headline}>
            <RichText text={chapter.title} />
          </h1>
        )}
        <div className={s.context}>
          <p className={s.label}>Waar we waren</p>
          <p className={s.topic}>{plainText(entry.title)}</p>
          <p className={s.idea}>
            <RichText text={idea} />
          </p>
        </div>
      </section>
    )
  }
  const terms = tech ? termsOf(scenario, catalog.glossary) : []
  return (
    <section className={f.frame} data-frame="leave">
      <p className={f.kicker}>{tech ? 'Even dieper, voor wie het technisch wil' : 'Even dieper'}</p>
      <h1 className={f.headline}>{plainText(entry.title)}</h1>
      <div className={s.context}>
        <p className={s.label}>Waar het over gaat</p>
        <p className={s.idea}>
          <RichText text={idea} />
        </p>
      </div>
      {terms.length > 0 && (
        <div className={s.terms}>
          <p className={s.label}>Om te kunnen volgen</p>
          <dl>
            {terms.map((t) => (
              <div key={t.word}>
                <dt>{t.word}</dt>
                <dd>{plainText(t.says)}</dd>
              </div>
            ))}
          </dl>
        </div>
      )}
      <p className={s.back}>Daarna gaan we verder waar we waren{chapter ? `: hoofdstuk ${chapter.number}` : ''}.</p>
    </section>
  )
}
