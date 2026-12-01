<script lang="ts">
  // A job waits on a botsing (conflict): the first route is to change the selection (the suggestions); the second is
  // to decide per file: keep the branch's version, take the change's (or delete), leave the whole step out, or abort.
  import { jobsApi, message, type Scope } from '$lib/api/client';
  import type { ConflictReport, ConflictVersionsView, FileChoice, Suggestion } from '$lib/api/types';

  let {
    jobId,
    scope = 'dbt',
    report,
    onsuggestion,
  }: {
    jobId: string;
    scope?: Scope;
    report: ConflictReport;
    /** Applies a suggested selection change (the page aborts this run and previews again). */
    onsuggestion?: (suggestion: Suggestion) => void;
  } = $props();

  const kinds: Record<string, string> = {
    content: 'beide hebben dezelfde regels gewijzigd',
    change_deletes: 'de stap verwijdert het bestand, maar de branch heeft het sindsdien gewijzigd',
    branch_deleted: 'de branch heeft het bestand verwijderd, maar de stap wijzigt het',
    both_added: 'beide hebben het bestand toegevoegd',
    other: 'botsing',
  };
  const choiceLabel: Record<FileChoice, string> = $derived({
    branch: 'Zoals het nu op de branch staat laten',
    change:
      report.operation === 'revert'
        ? 'De weglating nemen'
        : report.operation === 'merge'
          ? 'De inkomende versie nemen'
          : 'De toegevoegde versie nemen',
    delete: 'Het bestand verwijderen',
  });

  let choices = $state<Record<string, FileChoice>>({});
  let open = $state<string | null>(null);
  let versions = $state<Record<string, ConflictVersionsView>>({});
  let sending = $state(false);
  let error = $state<string | null>(null);

  const complete = $derived(report.files.every((f) => choices[f.path]));

  async function show(path: string) {
    open = open === path ? null : path;
    if (open && !versions[path]) {
      try {
        versions[path] = await jobsApi(scope).conflictFile(jobId, path);
      } catch (e) {
        error = message(e);
      }
    }
  }

  async function send(action: 'continue' | 'skip_step' | 'abort') {
    sending = true;
    error = null;
    try {
      await jobsApi(scope).resolve(jobId, { action, choices: action === 'continue' ? choices : {} });
    } catch (e) {
      error = message(e);
      sending = false;
    }
  }

  function setAll(choice: FileChoice) {
    for (const f of report.files) choices[f.path] = choice;
  }
</script>

<section class="resolver" aria-label="Botsing">
  <header>
    <h3>Twee wijzigingen raken hetzelfde bestand: de hub kan niet zelf kiezen</h3>
    <p class="muted">
      Dit heet een botsing (conflict). De taak staat stil en er wordt niets naar GitLab gestuurd tot jij beslist. Beslis
      je niet binnen de ingestelde tijd, dan wordt de taak afgebroken en gaat er niets naar GitLab. Andere taken
      wachten intussen.
    </p>
    <details class="tech">
      <summary>Technische details</summary>
      <p>{report.title}</p>
    </details>
  </header>

  {#if report.suggestions.length}
    <div class="suggestions">
      <strong>Eerst proberen: vermijd de botsing door de keuze van tickets aan te passen</strong>
      {#each report.suggestions as suggestion (suggestion.ticket + suggestion.action)}
        <div class="suggestion">
          <span>{suggestion.reason}</span>
          {#if onsuggestion}
            <button class="small primary" disabled={sending} onclick={() => onsuggestion?.(suggestion)}>
              {suggestion.action === 'also_revert'
                ? `${suggestion.ticket} ook weglaten`
                : suggestion.action === 'keep_instead'
                  ? `${suggestion.ticket} toch meenemen`
                  : `${suggestion.ticket} toevoegen`}
            </button>
          {/if}
        </div>
      {/each}
      <p class="hint">De taak wordt dan gestopt (er gaat niets naar GitLab) en je maakt daarna een nieuw voorbeeld.</p>
    </div>
  {/if}

  <details class="manual" open={!report.suggestions.length}>
    <summary>Zelf beslissen per bestand (voor ontwikkelaars)</summary>
    <div class="row">
      <span class="muted">Alle bestanden:</span>
      <button class="small ghost" onclick={() => setAll('branch')}>zoals het nu op de branch staat laten</button>
      <button class="small ghost" onclick={() => setAll('change')}>{choiceLabel.change.toLowerCase()}</button>
    </div>

    <ul class="files">
      {#each report.files as file (file.path)}
        <li>
          <div class="spread">
            <button class="link mono" aria-expanded={open === file.path} onclick={() => show(file.path)}>
              {file.path}
            </button>
            <span class="muted kind">{kinds[file.kind] ?? file.kind}</span>
          </div>
          {#if file.touched_by.length}
            <p class="hint">Gewijzigd door {file.touched_by.join(', ')}</p>
          {/if}
          <div class="choices" role="radiogroup" aria-label={`Beslissing voor ${file.path}`}>
            {#each ['branch', 'change', 'delete'] as const as choice (choice)}
              <label class="inline">
                <input type="radio" name={file.path} value={choice} bind:group={choices[file.path]} />
                {choiceLabel[choice]}
              </label>
            {/each}
          </div>
          {#if open === file.path}
            {@const v = versions[file.path]}
            {#if !v}
              <p class="muted">Laden…</p>
            {:else if v.binary}
              <p class="muted">Een binair bestand: er is geen vergelijking te tonen.</p>
            {:else}
              <div class="versions">
                {#each [['Voor beide wijzigingen', v.base, 'Het gemeenschappelijke beginpunt (common ancestor)'], ['Zoals het nu op de branch staat', v.branch, ''], ['Zoals de stap het wil', v.change, '']] as const as [title, text, hover] (title)}
                  <figure>
                    <figcaption title={hover || undefined}>{title}</figcaption>
                    {#if text === null}
                      <p class="muted">(geen bestand)</p>
                    {:else}
                      <pre>{text}</pre>
                    {/if}
                  </figure>
                {/each}
              </div>
              {#if v.truncated}<p class="hint">Afgekapt op 256 KB.</p>{/if}
            {/if}
          {/if}
        </li>
      {/each}
    </ul>
    <div class="row">
      <button class="primary" disabled={!complete || sending} onclick={() => send('continue')}>Mijn keuzes toepassen en verdergaan</button>
      {#if !complete}<span class="hint">Kies eerst bij elk bestand wat er moet gebeuren.</span>{/if}
    </div>
  </details>

  {#if error}<p class="notice error">{error}</p>{/if}
  <div class="row">
    {#if report.step}
      <button disabled={sending} onclick={() => send('skip_step')}>Deze stap overslaan</button>
    {/if}
    <button class="danger" disabled={sending} onclick={() => send('abort')}>Afbreken</button>
    <span class="hint">Afbreken stopt de taak: er wordt niets naar GitLab gestuurd.</span>
  </div>
</section>

<style>
  .resolver {
    display: grid;
    gap: 0.75rem;
    padding: 0.9rem;
    border: 2px solid var(--warn);
    border-radius: var(--radius-lg);
    background: var(--warn-bg);
    color: var(--text);
  }
  .manual > summary {
    cursor: pointer;
    font-weight: 500;
  }
  .manual[open] > summary {
    margin-bottom: 0.5rem;
  }
  .manual {
    display: block;
  }
  .suggestions {
    display: grid;
    gap: 0.4rem;
  }
  .suggestion {
    display: flex;
    gap: 0.6rem;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
  }
  .files {
    list-style: none;
    margin: 0;
    padding: 0;
    display: grid;
    gap: 0.6rem;
  }
  .files li {
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    padding: 0.6rem 0.75rem;
    display: grid;
    gap: 0.35rem;
    min-width: 0;
  }
  .link {
    background: none;
    border: none;
    padding: 0;
    min-height: 0;
    color: var(--info);
    text-decoration: underline;
    white-space: normal;
    overflow-wrap: anywhere;
    text-align: left;
  }
  .kind {
    font-size: 0.85rem;
  }
  .choices {
    display: flex;
    gap: 0.4rem 1rem;
    flex-wrap: wrap;
  }
  input[type='radio'] {
    width: auto;
    min-height: 0;
  }
  .versions {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 220px), 1fr));
    gap: 0.5rem;
  }
  figure {
    margin: 0;
    min-width: 0;
  }
  figcaption {
    font-size: 0.8rem;
    color: var(--muted);
  }
  pre {
    margin: 0;
    max-height: 260px;
    overflow: auto;
    font-size: 0.78rem;
    background: var(--surface-2);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    padding: 0.4rem;
  }
</style>
