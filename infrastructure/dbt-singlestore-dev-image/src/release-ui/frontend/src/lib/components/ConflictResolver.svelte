<script lang="ts">
  // A job waits on a conflict: per file, the release manager keeps the branch's version, takes the change's
  // (or deletes), or leaves the whole step out, or aborts. Suggestions change the selection instead.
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
    content: 'beide hebben dezelfde lijnen gewijzigd',
    change_deletes: 'de stap verwijdert het; de branch heeft het sindsdien gewijzigd',
    branch_deleted: 'de branch heeft het verwijderd; de stap wijzigt het',
    both_added: 'beide hebben het toegevoegd',
    other: 'conflict',
  };
  const choiceLabel: Record<FileChoice, string> = $derived({
    branch: 'De versie van de branch behouden',
    change:
      report.operation === 'revert'
        ? 'De revert nemen'
        : report.operation === 'merge'
          ? 'De inkomende versie nemen'
          : 'De gepickte versie nemen',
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

<section class="resolver" aria-label="Conflict">
  <header>
    <h3>Conflict: {report.title}</h3>
    <p class="muted">
      De job is gepauzeerd; er wordt niets gepusht tot jij beslist. Andere git-acties wachten intussen.
    </p>
  </header>

  {#if report.suggestions.length}
    <div class="suggestions">
      <strong>Vermijd het door de selectie aan te passen</strong>
      {#each report.suggestions as suggestion (suggestion.ticket + suggestion.action)}
        <div class="suggestion">
          <span>{suggestion.reason}</span>
          {#if onsuggestion}
            <button class="small" disabled={sending} onclick={() => onsuggestion?.(suggestion)}>
              {suggestion.action === 'also_revert'
                ? `Revert ${suggestion.ticket} ook`
                : suggestion.action === 'keep_instead'
                  ? `Behoud ${suggestion.ticket}`
                  : `Voeg ${suggestion.ticket} toe`}
            </button>
          {/if}
        </div>
      {/each}
    </div>
  {/if}

  <div class="row">
    <span class="muted">Alle bestanden:</span>
    <button class="small ghost" onclick={() => setAll('branch')}>de branch behouden</button>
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
            <p class="muted">Een binair bestand: geen preview.</p>
          {:else}
            <div class="versions">
              {#each [['Voor (common ancestor)', v.base], ['De branch nu', v.branch], ['Na de stap', v.change]] as const as [title, text] (title)}
                <figure>
                  <figcaption>{title}</figcaption>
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

  {#if error}<p class="notice error">{error}</p>{/if}
  <div class="row">
    <button class="primary" disabled={!complete || sending} onclick={() => send('continue')}>Toepassen en verdergaan</button>
    {#if report.step}
      <button disabled={sending} onclick={() => send('skip_step')}>Deze stap weglaten</button>
    {/if}
    <button class="danger" disabled={sending} onclick={() => send('abort')}>Afbreken (niets pushen)</button>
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
