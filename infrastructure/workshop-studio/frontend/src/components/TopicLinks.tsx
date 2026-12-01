import type { CatalogScenario } from '../api/types'
import { plainText } from '../lib/glossary'
import { isPlayed, itemKey, quizItems, tally, useQuiz, votesText } from '../lib/quiz'
import { diveHref } from '../lib/story'
import { useStudio } from '../lib/studio'
import styles from './TopicLinks.module.css'

/**
 * The quick ways from the talk into one scenario: its question for the room, its four parts, its live demo and, for a
 * technical listener, the real lines with their names; for a flow also the question and the demo of each stage. Used on a chapter's page and in the story rail.
 */
export function TopicLinks({ scenario, compact = false }: { scenario: CatalogScenario; compact?: boolean }) {
  const { catalog } = useStudio()
  const quiz = useQuiz()
  const items = quizItems(catalog).filter((i) => i.scenarioId === scenario.id)
  const own = items.find((i) => i.stepId === null) ?? null
  const stages = items.filter((i) => i.stepId !== null)
  const id = encodeURIComponent(scenario.id)
  const asked = own && isPlayed(quiz, own.key)
  const votes = own && asked ? tally(own.quiz, quiz.answers[own.key]) : null
  return (
    <div className={styles.links} data-compact={compact ? '' : undefined} data-topic-links={scenario.id}>
      <p className={styles.row}>
        {own && (
          <a className={styles.link} href={`#/quiz/${id}`} data-kind="question" title={plainText(own.quiz.question)}>
            Vraag{asked ? ' ✓' : ''}
          </a>
        )}
        <a className={styles.link} href={diveHref(scenario.id)} data-kind="scenario">
          Scenario
        </a>
        <a className={styles.link} href={diveHref(scenario.id, 'demo')} data-kind="demo">
          Demo
        </a>
        <a className={styles.link} href={diveHref(scenario.id, 'tech')} data-kind="tech" title="Voor wie het technisch wil: de echte regels, met hun namen">
          Techniek
        </a>
        <span className={styles.meta}>
          {scenario.kind === 'flow' ? `flow · ${scenario.steps?.length ?? 0} stappen · ` : ''}ongeveer {scenario.minutes} min
        </span>
      </p>
      {votes && votes.total > 0 && <p className={styles.votes}>De zaal koos: {votesText(votes)}</p>}
      {stages.length > 0 && (
        <details className={styles.stages}>
          <summary>
            {stages.length} vragen bij de stappen
          </summary>
          <ol>
            {stages.map((st) => (
              <li key={st.key}>
                <span className={styles.stage}>{plainText(st.feature ?? '')}</span>
                <a className={styles.link} href={`#/quiz/${id}/${encodeURIComponent(st.stepId ?? '')}`} data-kind="question">
                  Vraag{isPlayed(quiz, itemKey(scenario.id, st.stepId)) ? ' ✓' : ''}
                </a>
                <a className={styles.link} href={`#/s/${id}/demo?step=${encodeURIComponent(st.stepId ?? '')}`} data-kind="demo">
                  Live
                </a>
              </li>
            ))}
          </ol>
        </details>
      )}
    </div>
  )
}
