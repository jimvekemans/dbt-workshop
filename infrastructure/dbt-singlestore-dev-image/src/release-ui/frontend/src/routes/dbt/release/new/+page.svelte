<script lang="ts">
  import { goto } from '$app/navigation';
  import { page } from '$app/state';
  import { api, message } from '$lib/api/client';
  import type { AnalysisView, Outcome, ReleaseBranch } from '$lib/api/types';
  import Board from '$lib/components/Board.svelte';
  import DagSteps from '$lib/components/DagSteps.svelte';
  import Execute from '$lib/components/Execute.svelte';
  import JobLog from '$lib/components/JobLog.svelte';
  import ProblemCard from '$lib/components/ProblemCard.svelte';
  import Stepper from '$lib/components/Stepper.svelte';
  import { date, plural, short } from '$lib/format';
  import { dbtPath } from '$lib/paths';
  import { hub } from '$lib/status.svelte';

  const DROP = /^\d{4}_E?DROP\d{1,2}$/;

  let fixVersion = $state('');
  let source = $state('');
  let compare = $state('');
  let keepEmpty = $state(false);
  let job = $state<string | null>(null);
  let view = $state<AnalysisView | null>(null);
  let error = $state<string | null>(null);
  let released = $state<Outcome | null>(null);
  // The release branches on GitLab: they tell whether this release already exists (also after a reload).
  let branches = $state<ReleaseBranch[]>([]);

  const defaults = $derived(hub.status?.defaults);
  const asksDag = $derived(!!defaults?.release_dag);

  // The release branch is not a choice of its own: it is the prefix plus the fix version.
  const prefix = $derived(defaults?.branch_prefix ?? 'release/');
  const branchName = $derived(fixVersion ? `${prefix}${fixVersion}` : '');
  const cloned = $derived(hub.status?.repo.cloned ?? false);
  const jiraReady = $derived(hub.status?.jira.ready ?? true);
  /** The reason "Analyseer" is greyed out, in words (null: it is not). */
  const why = $derived(
    !cloned
      ? 'Haal eerst de werkkopie op.'
      : hub.status?.active_job
        ? 'Er loopt al een taak: wacht tot die klaar is.'
        : !DROP.test(fixVersion)
          ? 'Vul eerst een geldige DROP-naam in, bijvoorbeeld 2026_DROP25.'
          : null,
  );
  /** This release is on GitLab already (a returning user, or a reload) and was not made in this visit. */
  const existing = $derived(view && !released ? branches.find((b) => b.name === view?.branch) : undefined);

  // The proposal: the DROP after the newest release branch on origin. It is shown in the empty field and taken over
  // with Tab (or Enter, or the arrow to the right), so nobody has to retype what is already proposed.
  let suggestion = $state<string | null>(null);
  $effect(() => {
    if (!hub.status?.repo.cloned) return;
    api
      .releaseBranches()
      .then((list) => {
        branches = list;
        suggestion = nextDrop(list.map((b) => b.fix_version));
      })
      .catch(() => (suggestion = null));
  });

  /** The DROP after the newest regular one in `versions` (newest first); a new year starts at DROP01. */
  function nextDrop(versions: (string | null)[]): string | null {
    for (const version of versions) {
      const match = /^(\d{4})_DROP(\d{1,2})$/.exec(version ?? '');
      if (!match) continue;
      const [year, drop] = [Number(match[1]), Number(match[2])];
      const thisYear = new Date().getFullYear();
      return year < thisYear ? `${thisYear}_DROP01` : `${year}_DROP${String(drop + 1).padStart(2, '0')}`;
    }
    return null;
  }

  function takeSuggestion(event: KeyboardEvent) {
    if (!suggestion || fixVersion) return;
    if (event.key === 'Tab' && !event.shiftKey) {
      // Taken over, and the focus moves on to the next field as Tab does.
      fixVersion = suggestion;
    } else if (event.key === 'Enter' || event.key === 'ArrowRight') {
      event.preventDefault();
      fixVersion = suggestion;
    }
  }
  $effect(() => {
    if (defaults && !source) source = defaults.source;
    if (defaults && !compare) compare = defaults.main;
  });

  // ?analysis=a3 reopens a stored analysis.
  $effect(() => {
    const id = page.url.searchParams.get('analysis');
    if (id && view?.id !== id) {
      api
        .analysis(id)
        .then((v) => {
          view = v;
          fixVersion = v.analysis.request.fix_version;
        })
        .catch((e) => (error = message(e)));
    }
  });

  async function analyse(event: SubmitEvent) {
    event.preventDefault();
    await startAnalysis();
  }

  async function startAnalysis() {
    error = null;
    view = null;
    released = null;
    try {
      job = (await api.analyse({ kind: 'release', fix_version: fixVersion, source, compare, keep_empty: keepEmpty })).id;
    } catch (e) {
      error = message(e);
    }
  }

  async function reanalyse() {
    if (!view) return;
    const request = view.analysis.request;
    error = null;
    released = null;
    try {
      job = (await api.analyse({ kind: 'release', fix_version: request.fix_version, source: request.source, compare: request.compare, keep_empty: keepEmpty })).id;
      view = null;
    } catch (e) {
      error = message(e);
    }
  }

  async function analysed(id: string) {
    view = await api.analysis(id);
    job = null;
    await goto(`?analysis=${id}`, { replaceState: true, keepFocus: true, noScroll: true });
  }
</script>

<div class="page">
  <Stepper {...dbtPath('new', hub.status)} />
  <div>
    <h1>Tickets kiezen en release maken</h1>
    <p class="muted">
      Hier bepaal je welke tickets in een DROP meegaan en maak je er een release branch van op GitLab. Aan het einde
      staat <code>release/&lt;DROP&gt;</code> klaar om live te zetten op main (de productielijn). Tickets voor een
      emergency drop (EDROP) gaan altijd mee.
    </p>
  </div>

  {#if hub.status && !jiraReady}
    <p class="notice warn">
      Jira is niet verbonden. Zonder Jira weet de hub niet welke tickets bij deze DROP horen: dan staat elk ticket
      standaard bij "Gaat niet mee". <a href="/dbt#integraties">Verbind Jira</a> of kies de tickets zelf op het bord.
    </p>
  {/if}

  <form class="card" onsubmit={analyse}>
    <div class="fields">
      <label>
        <span class="label-line">
          Fix version (de naam van de DROP)
          {#if suggestion && !fixVersion}
            <button type="button" class="take" onclick={() => (fixVersion = suggestion ?? '')} tabindex="-1">
              neem {suggestion} over <kbd>Tab</kbd>
            </button>
          {/if}
        </span>
        <input
          bind:value={fixVersion}
          placeholder={`bv. ${suggestion ?? '2026_DROP25'}`}
          pattern={DROP.source}
          required
          class="mono"
          autocomplete="off"
          onkeydown={takeSuggestion}
        />
      </label>
      <p class="fact">
        <span class="muted">De release branch wordt</span>
        <code>{branchName || `${prefix}<DROP>`}</code>
      </p>
    </div>
    <label class="inline">
      <input type="checkbox" bind:checked={keepEmpty} />
      Standaard tickets zonder fix version behouden
    </label>
    <p class="hint">
      Aan: tickets zonder fix version staan bij het begin onder "Gaat mee in de release". Uit (standaard): ze staan
      onder "Gaat niet mee". Je kan ze daarna nog verschuiven.
    </p>
    <details class="options">
      <summary>Geavanceerd: waarmee wordt vergeleken</summary>
      <p class="hint">
        De hub neemt de tickets van de source en kijkt wat main nog mist. Pas dit alleen aan als een ontwikkelaar het zegt.
      </p>
      <div class="fields">
        <label>
          Source (waar de tickets vandaan komen, standaard dev)
          <input bind:value={source} class="mono" required />
        </label>
        <label>
          Vergelijk met (standaard main)
          <input bind:value={compare} class="mono" required />
        </label>
      </div>
    </details>
    <div class="row">
      <button class="primary" type="submit" disabled={!!why}>Ticketoverzicht maken</button>
      {#if why}
        <span class="hint">
          {why}
          {#if !cloned}<a href="/dbt#werkkopie">Naar de voorbereiding</a>{/if}
        </span>
      {/if}
    </div>
  </form>

  {#if error}
    <ProblemCard message={error} actions={{ analyse: DROP.test(fixVersion) ? startAnalysis : undefined }} />
  {/if}
  {#if job}
    <section class="card">
      <JobLog
        jobId={job}
        ondone={(j) => {
          if (j.result?.type === 'analysis') void analysed(j.result.analysis_id);
        }}
      />
    </section>
  {/if}

  {#if view}
    <section class="card summary">
      <div class="spread">
        <h2>{view.analysis.request.fix_version}: wat {view.analysis.request.source} heeft ten opzichte van {view.analysis.request.compare}</h2>
        <span class="muted">gemaakt op {date(view.created)}</span>
      </div>
      <p class="muted">
        {plural(view.analysis.tickets.length, 'ticket')} gevonden en {plural(view.analysis.uncoupled.length, 'wijziging', 'wijzigingen')} zonder ticket.
      </p>
      <details class="tech">
        <summary>Technische details</summary>
        <p>
          Ticketoverzicht {view.id} · merge-base <code>{short(view.analysis.merge_base)}</code> · source op
          <code>{short(view.analysis.source_head)}</code>
        </p>
      </details>
    </section>
    {#if existing}
      <section class="card exists" role="status">
        <h2>Deze release staat al op GitLab</h2>
        <p>
          <code>{view.branch}</code> bestaat al. Je hoeft niets opnieuw te maken: ga verder met de volgende stappen. Wil je
          de release toch opnieuw samenstellen, dan kan dat verderop onder "Opnieuw aanmaken", maar dat overschrijft wat
          er nu op GitLab staat.
        </p>
        {@render nextSteps(view.branch, view.id)}
      </section>
    {/if}
    <Board bind:view />
    <Execute
      bind:view
      ondone={(o) => (released = o)}
      onanalyse={() => {
        fixVersion = view?.analysis.request.fix_version ?? fixVersion;
        void reanalyse();
      }}
    >
      {#snippet next(outcome)}
        {@render nextSteps(outcome.branch, view?.id ?? '')}
      {/snippet}
    </Execute>
  {/if}
</div>

{#snippet nextSteps(branch: string, analysisId: string)}
  <div class="next">
    <h3>Volgende stappen</h3>
    {#if asksDag}
      {#key branch}
        <DagSteps {branch} />
      {/key}
    {/if}
    <div class="row">
      <a class="button primary" href={`/dbt/release/promote?branch=${encodeURIComponent(branch)}&analysis=${encodeURIComponent(analysisId)}`}>Release live zetten op main…</a>
      <a class="button" href={`/announce?analysis=${analysisId}`}>Aankondiging maken…</a>
    </div>
  </div>
{/snippet}

<style>
  /* One row of fields with nothing below the inputs, so they line up; the actions sit in a row of their own. */
  .fields {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 220px), 1fr));
    gap: 0.85rem;
    align-items: end;
  }
  .fact {
    margin: 0;
    display: grid;
    gap: 0.2rem;
    overflow-wrap: anywhere;
  }
  .options summary {
    cursor: pointer;
    color: var(--muted);
  }
  .exists {
    border: 2px solid var(--keep-border);
  }
  .next {
    display: grid;
    gap: 0.7rem;
  }
  .summary h2 {
    overflow-wrap: anywhere;
  }
</style>
