<script lang="ts">
  import { goto } from '$app/navigation';
  import { page } from '$app/state';
  import { api, message } from '$lib/api/client';
  import type { AnalysisView, Outcome } from '$lib/api/types';
  import Board from '$lib/components/Board.svelte';
  import DagSteps from '$lib/components/DagSteps.svelte';
  import Execute from '$lib/components/Execute.svelte';
  import JobLog from '$lib/components/JobLog.svelte';
  import { date, short } from '$lib/format';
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
  // A new release may get DROP steps in the release DAG: asked once the branch is pushed, before the next step.
  let dagAnswered = $state(false);

  const defaults = $derived(hub.status?.defaults);
  const asksDag = $derived(!!defaults?.release_dag);

  // The release branch is not a choice of its own: it is the prefix plus the fix version.
  const prefix = $derived(defaults?.branch_prefix ?? 'release/');
  const branchName = $derived(fixVersion ? `${prefix}${fixVersion}` : '');

  // The proposal: the DROP after the newest release branch on origin. It is shown in the empty field and taken over
  // with Tab (or Enter, or the arrow to the right), so nobody has to retype what is already proposed.
  let suggestion = $state<string | null>(null);
  $effect(() => {
    if (!hub.status?.repo.cloned) return;
    api
      .releaseBranches()
      .then((branches) => (suggestion = nextDrop(branches.map((b) => b.fix_version))))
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
  <div>
    <h1>New release</h1>
    <p class="muted">
      Maak een release branch aan vanaf de source: tickets waarvan de fix version na de target ligt, of die er geen
      hebben, worden gereverted. Tickets voor een emergency drop (EDROP) zijn altijd inbegrepen.
    </p>
  </div>

  <form class="card" onsubmit={analyse}>
    <div class="fields">
      <label>
        <span class="label-line">
          Fix version
          {#if suggestion && !fixVersion}
            <button type="button" class="take" onclick={() => (fixVersion = suggestion ?? '')} tabindex="-1">
              neem {suggestion} over <kbd>Tab</kbd>
            </button>
          {/if}
        </span>
        <input
          bind:value={fixVersion}
          placeholder={suggestion ?? '2026_DROP25'}
          pattern={DROP.source}
          required
          class="mono"
          autocomplete="off"
          onkeydown={takeSuggestion}
        />
      </label>
      <label>
        Release branch (volgt de fix version)
        <input class="mono derived" value={branchName} placeholder={`${prefix}${suggestion ?? '<fix version>'}`} readonly tabindex="-1" />
      </label>
      <label>
        Source
        <input bind:value={source} class="mono" required />
      </label>
      <label>
        Vergelijk met
        <input bind:value={compare} class="mono" required />
      </label>
    </div>
    <div class="row">
      <button class="primary" type="submit" disabled={!DROP.test(fixVersion) || !!hub.status?.active_job}>Analyseer</button>
      <label class="inline">
        <input type="checkbox" bind:checked={keepEmpty} />
        Standaard tickets zonder fix version behouden
      </label>
    </div>
  </form>

  {#if error}<p class="notice error">{error}</p>{/if}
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
        <h2>{view.analysis.request.fix_version}: {view.analysis.request.source} vs {view.analysis.request.compare}</h2>
        <span class="muted">analyse {view.id} · {date(view.created)}</span>
      </div>
      <p class="muted">
        Merge-base <code>{short(view.analysis.merge_base)}</code> · source op <code>{short(view.analysis.source_head)}</code>
        · {view.analysis.tickets.length} tickets · {view.analysis.uncoupled.length} ongekoppelde commits
      </p>
    </section>
    <Board bind:view />
    <Execute
      bind:view
      ondone={(o) => {
        dagAnswered = false;
        released = o;
      }}
      onanalyse={() => {
        fixVersion = view?.analysis.request.fix_version ?? fixVersion;
        void reanalyse();
      }}
    />
    {#if released?.pushed && asksDag}
      {#key released.branch}
        <DagSteps branch={released.branch} onanswered={() => (dagAnswered = true)} />
      {/key}
    {/if}
    {#if released?.pushed && (!asksDag || dagAnswered)}
      <section class="card next">
        <h2>Volgende stap</h2>
        <div class="row">
          <a class="button primary" href={`/dbt/release/promote?branch=${encodeURIComponent(released.branch)}`}>Promote {released.branch} naar main…</a>
          <a class="button" href={`/announce?analysis=${view.id}`}>Announce de release…</a>
        </div>
      </section>
    {/if}
  {/if}
</div>

<style>
  /* One row of fields with nothing below the inputs, so they line up; the actions sit in a row of their own. */
  .fields {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 220px), 1fr));
    gap: 0.85rem;
    align-items: end;
  }
  .derived {
    background: var(--surface-2);
    color: var(--muted);
    cursor: default;
  }
  .summary h2 {
    overflow-wrap: anywhere;
  }
</style>
