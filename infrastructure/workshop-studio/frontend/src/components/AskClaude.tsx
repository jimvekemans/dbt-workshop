import { useCallback, useEffect, useId, useRef, useState } from 'react'
import type { FormEvent } from 'react'
import type { AskReply } from '../api/types'
import { askItems, recallAsk, rememberAsk } from '../lib/ask'
import { useStudio } from '../lib/studio'
import { Button } from './Button'
import { Callout } from './Callout'
import { Dialog } from './Dialog'
import { TechLine } from './TechLine'
import styles from './AskClaude.module.css'

interface Props {
  open: boolean
  onClose: () => void
  /** A question to ask at once (handed over by the scenario search). */
  initial?: string
  /** The scenario the presenter is on, so "this" in a question means something. */
  here: string | null
}

/**
 * "Vraag het aan Claude": the presenter types what the room asked about, and gets the places in the studio that deal
 * with it, each with the ways in: the question for the room, the scenario, the demo, the code. It lives in the
 * presenter's window only; the audience screen never shows it. The last answer stays until the next question, so the
 * presenter can open the question first and come back for the demo.
 */
export function AskClaude({ open, onClose, initial, here }: Props) {
  const { catalog, actions } = useStudio()
  const [question, setQuestion] = useState('')
  const [reply, setReply] = useState<AskReply | null>(null)
  const [asked, setAsked] = useState('')
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const inputRef = useRef<HTMLInputElement>(null)
  const latest = useRef(0)
  const [restored, setRestored] = useState(0)
  const uid = useId()
  const withClaude = !!catalog?.ask?.claude

  const ask = useCallback(
    async (text: string) => {
      const q = text.trim()
      if (!q) return
      const mine = ++latest.current
      setBusy(true)
      setError(null)
      try {
        const answer = await actions.ask(q, here)
        if (mine !== latest.current) return
        setReply(answer)
        setAsked(q)
        rememberAsk({ question: q, reply: answer })
      } catch (e) {
        if (mine === latest.current) setError(e instanceof Error ? e.message : 'Er is iets misgelopen.')
      } finally {
        if (mine === latest.current) setBusy(false)
      }
    },
    [actions, here],
  )

  // opening: the question handed over is asked at once; otherwise the last question and its answer are back
  useEffect(() => {
    if (!open) {
      latest.current += 1
      setBusy(false)
      return
    }
    const last = recallAsk()
    setError(null)
    if (initial?.trim()) {
      setQuestion(initial.trim())
      setReply(null)
      setAsked('')
      void ask(initial)
    } else {
      setQuestion(last.question)
      setReply(last.reply)
      setAsked(last.reply ? last.question : '')
      setRestored((n) => n + 1)
    }
    // `ask` changes with the route; the dialog only reacts to being opened
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open, initial])

  // the question that came back is selected, so typing replaces it (after the render that put it in the box)
  useEffect(() => {
    if (open && restored) inputRef.current?.select()
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [restored])

  const onSubmit = (e: FormEvent) => {
    e.preventDefault()
    void ask(question)
  }

  const items = askItems(catalog, reply)
  const stale = !!reply && question.trim() !== asked

  return (
    <Dialog open={open} title="Vraag het aan Claude" onClose={onClose} wide>
      <form className={styles.form} onSubmit={onSubmit}>
        <label htmlFor={`${uid}-q`} className="sr-only">
          Je vraag
        </label>
        <input
          ref={inputRef}
          id={`${uid}-q`}
          className={styles.input}
          type="text"
          autoComplete="off"
          maxLength={500}
          placeholder="Waar gaat het over? Bijvoorbeeld “een tabel overslaan in de nachtelijke load”"
          value={question}
          onChange={(e) => setQuestion(e.target.value)}
        />
        <Button variant="primary" loading={busy} disabled={!question.trim()} onClick={() => void ask(question)}>
          Vraag
        </Button>
      </form>
      <p className={styles.sub}>
        {withClaude
          ? 'Claude kent elk scenario, elke vraag aan de zaal en elke demo. Enkel jij ziet dit, niet de zaal.'
          : 'Claude is niet ingesteld, dus dit zoekt op trefwoord: gebruik woorden uit een titel of een technische naam. Enkel jij ziet dit, niet de zaal.'}
      </p>

      <div aria-live="polite" className={styles.result} data-stale={stale && !busy ? '' : undefined}>
        {busy && (
          <p className={styles.busy} role="status">
            <span className={styles.dot} aria-hidden="true" />
            {withClaude ? 'Claude zoekt in de scenario’s…' : 'Zoeken…'}
          </p>
        )}
        {error && !busy && (
          <Callout tone="bad" role="alert">
            {error}
          </Callout>
        )}
        {reply && !busy && !error && (
          <>
            {reply.answer && <p className={styles.answer}>{reply.answer}</p>}
            {/* without a key the line under the box already says it is a keyword search */}
            {reply.note && withClaude && <p className={styles.note}>{reply.note}</p>}
            {items.length === 0 ? (
              <p className={styles.none}>
                {reply.source === 'claude'
                  ? 'Daar is geen scenario, vraag of demo over.'
                  : `Niets gevonden voor “${asked}”. Probeer een woord uit een titel, of een technische naam.`}
              </p>
            ) : (
              <ol className={styles.list}>
                {items.map((it) => (
                  <li key={it.key} className={styles.item}>
                    <p className={styles.context}>
                      {it.context}
                      {it.minutes ? ` · ongeveer ${it.minutes} min` : ''}
                    </p>
                    <p className={styles.title}>{it.title}</p>
                    <p className={styles.why}>{it.why}</p>
                    <TechLine tech={it.tech} />
                    <p className={styles.links}>
                      {it.links.map((l, i) => (
                        <a key={l.way + l.href} className={styles.link} href={l.href} title={l.title} data-way={l.way} data-primary={i === it.primary ? '' : undefined} onClick={onClose}>
                          {l.label}
                        </a>
                      ))}
                    </p>
                  </li>
                ))}
              </ol>
            )}
          </>
        )}
      </div>
      <p className={styles.hint} aria-hidden="true">
        <kbd>Enter</kbd> om te vragen, <kbd>Tab</kbd> naar de knoppen, <kbd>Esc</kbd> om te sluiten. Druk op <kbd>?</kbd> om dit overal te openen; je laatste antwoord blijft staan.
      </p>
    </Dialog>
  )
}
