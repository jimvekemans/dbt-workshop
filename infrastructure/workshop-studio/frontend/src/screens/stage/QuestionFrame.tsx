import { useMemo } from 'react'
import type { QuizTone } from '../../api/types'
import { Reality } from '../../components/Reality'
import { StatusMark } from '../../components/Status'
import { StatusBadge } from '../../components/StatusBadge'
import { RichText } from '../../components/Term'
import { cx } from '../../lib/cx'
import { plainText } from '../../lib/glossary'
import { LETTERS, tally } from '../../lib/quiz'
import type { QuizItem, QuizState } from '../../lib/quiz'
import type { StageView } from '../../lib/stage/beats'
import { splitSentences } from '../../lib/stage/sentences'
import { verdict } from '../Question'
import { Fit } from './Fit'
import f from './frames.module.css'
import s from './QuestionFrame.module.css'

const TONE_WORDS: Record<QuizTone, string> = { good: 'Loopt goed', warn: 'Heeft een prijs', bad: 'Loopt mis' }
const TONE_MARK = { good: 'ok', warn: 'warn', bad: 'bad' } as const
const hands = (n: number) => (n === 1 ? 'hand' : 'handen')

/**
 * A question for the room on the audience screen, in three slides: the situation, the question and the choices (one
 * press each); the impact of every choice (one press each, then the platform's choice); what really happened and what
 * to remember. Before the reveal nothing here names the scenario, the feature or a tone.
 */
export function QuestionFrame({ item, view, quiz }: { item: QuizItem; view: StageView; quiz: QuizState }) {
  const q = item.quiz
  const sentences = useMemo(() => splitSentences(q.situation), [q.situation])
  const t = tally(q, quiz.answers[item.key])
  const ours = q.options.findIndex((o) => o.platform)

  if (view.frame === 'after') {
    const said = verdict(item, t)
    const mine = q.options[ours]
    return (
      <section className={cx(f.frame, s.after)} data-frame="after">
        <p className={f.kicker}>Vraag aan de zaal</p>
        <h1 className={s.question} data-small="">
          <RichText text={q.question} />
        </h1>
        <Fit align="start" start={1.35} fitKey={item.key}>
        <div className={s.afterBody}>
        {mine && (
          <p className={s.recap}>
            <span className={s.letter} aria-hidden="true">{LETTERS[ours]}</span>
            <span className={s.recapLabel}>{plainText(mine.label)}</span>
            {item.status ? <StatusBadge status={item.status} /> : <span className={s.shown}>Dit toont de demo</span>}
          </p>
        )}
        {view.has('reality') && <Reality size="lg" text={item.reality} className={cx(s.reality, view.now('reality') && f.enter)} />}
        {view.has('takeaway') && (said || q.takeaway) && (
          <div className={cx(s.lesson, view.now('takeaway') && f.enter)}>
            {said && <p className={s.verdict}>{said}</p>}
            {q.takeaway && (
              <p className={s.takeaway}>
                <RichText text={q.takeaway} />
              </p>
            )}
          </div>
        )}
        </div>
        </Fit>
      </section>
    )
  }

  const impact = view.frame === 'impact'
  const asked = impact || view.has('question')
  const options = impact || view.count('opt:') > 0
  return (
    <section className={cx(f.frame, s.ask)} data-frame={impact ? 'impact' : 'ask'} data-options={options || undefined}>
      <p className={f.kicker}>Vraag aan de zaal</p>
      {!impact && (
        <p className={s.situation} data-small={asked || undefined}>
          {sentences.slice(0, view.count('sit:')).map((x, i) => (
            <span key={i} className={cx(view.now(`sit:${i}`) && f.enter)} data-sentence="">
              <RichText text={x} />{' '}
            </span>
          ))}
        </p>
      )}
      {asked && (
        <h1 className={cx(s.question, view.now('question') && f.enter)} data-small={impact || options || undefined}>
          <RichText text={q.question} />
        </h1>
      )}
      {options && (
        <Fit align="start" start={impact ? 1.45 : 1.6} fitKey={`${item.key}:${impact ? 'impact' : 'ask'}`}>
        <ol className={s.options} data-count={q.options.length}>
          {q.options.map((o, i) => {
            const on = impact || view.has(`opt:${i}`)
            const told = impact && view.has(`impact:${i}`)
            const votes = t.votes[i] ?? 0
            const share = t.total > 0 ? votes / t.total : 0
            return (
              <li key={i} className={cx(s.option, told && s[o.tone], told && o.platform && view.has('ours') && s.platform, !on && f.hidden, view.now(`opt:${i}`) && f.enter)} data-option={on ? LETTERS[i] : undefined}>
                <div className={s.pick}>
                  <span className={s.letter} aria-hidden="true">{LETTERS[i]}</span>
                  <span className={s.label}>{plainText(o.label)}</span>
                  {t.total > 0 && (
                    <span className={s.votes}>
                      <b>{votes}</b>
                      <small>{hands(votes)}</small>
                    </span>
                  )}
                </div>
                {told && (
                  <div className={cx(s.result, view.now(`impact:${i}`) && f.enter)}>
                    {t.total > 0 && (
                      <span className={s.bar} aria-hidden="true">
                        <span className={s.fill} style={{ width: `${Math.round(share * 100)}%` }} />
                      </span>
                    )}
                    <p className={s.tone}>
                      <StatusMark state={TONE_MARK[o.tone]} size="1.2em" />
                      <span>{TONE_WORDS[o.tone]}</span>
                    </p>
                    <p className={s.impact}>
                      <RichText text={o.impact} />
                    </p>
                    {/* the room of the line that comes with the next press, so the cards do not change size when it does */}
                    {o.platform && !view.has('ours') && <p className={s.oursRoom} aria-hidden="true" />}
                    {o.platform && view.has('ours') && (
                      <p className={cx(s.ours, view.now('ours') && f.enter)}>
                        {item.status ? <StatusBadge status={item.status} /> : <span className={s.shown}>Dit toont de demo</span>}
                        {item.feature && <span className={s.feature}>{plainText(item.feature)}</span>}
                      </p>
                    )}
                  </div>
                )}
              </li>
            )
          })}
        </ol>
        </Fit>
      )}
    </section>
  )
}
