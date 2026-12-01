import { plainText } from '../lib/glossary'
import type { CodeBlockData, Scenario } from '../api/types'
import { CodeBlock } from '../components/CodeBlock'
import { JumpNav } from '../components/JumpNav'
import { StageMark } from '../components/StageMark'
import { useBeatBlock } from '../lib/stage/driver'
import { RichText } from '../components/Term'
import { partTitle } from '../lib/router'
import styles from './parts.module.css'

/** One block of the presenter's page; a hook per block, so it is a component of its own. */
function CodeSection({ i, block: b, total }: { i: number; block: CodeBlockData; total: number }) {
  const beat = useBeatBlock(`code:${i}`)
  return (
    <section className={styles.block} aria-label={plainText(b.title)} {...beat}>
      <h3 className={styles.blockTitle} id={`block-title-${i}`} tabIndex={-1}>
        {total > 1 && (
          <>
            <span className="kicker">
              Blok {i + 1} van {total}
            </span>
            <br />
          </>
        )}
        <RichText text={b.title} />
      </h3>
      <StageMark block={`code:${i}`} />
      <CodeBlock block={b} />
    </section>
  )
}

export function CodePart({ scenario }: { scenario: Scenario }) {
  const links = scenario.code.some((b) => b.gitlab_url)
  return (
    <>
      <div className={styles.head}>
        <p className="kicker">{partTitle('code')}</p>
        <h2 className={styles.h2} id="part-heading" tabIndex={-1}>
          De regels die het doen
        </h2>
        <p className={styles.lead}>
          Je moet de code niet lezen. Lees de genummerde opmerkingen; elke opmerking staat onder de regel die ze uitlegt.
          {links && ' “Openen in GitLab” vraagt de workshoplogin.'}
        </p>
      </div>
      {scenario.code.length > 3 && (
        <JumpNav label="De codeblokken van dit scenario" items={scenario.code.map((b, i) => ({ target: `block-title-${i}`, title: plainText(b.title), mark: String(i + 1) }))} />
      )}
      <div className={styles.blocks}>
        {scenario.code.map((b, i) => (
          <CodeSection key={i} i={i} block={b} total={scenario.code.length} />
        ))}
      </div>
    </>
  )
}
