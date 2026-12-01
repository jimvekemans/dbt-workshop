<script lang="ts">
  import { goto } from '$app/navigation';
  import { page } from '$app/state';
  import { api, message } from '$lib/api/client';
  import type { AnalysisView, Outcome } from '$lib/api/types';
  import Board from '$lib/components/Board.svelte';
  import BranchPicker from '$lib/components/BranchPicker.svelte';
  import Execute from '$lib/components/Execute.svelte';
  import JobLog from '$lib/components/JobLog.svelte';
  import ProblemCard from '$lib/components/ProblemCard.svelte';
  import Stepper from '$lib/components/Stepper.svelte';
  import { date, short } from '$lib/format';
  import { dbtPath } from '$lib/paths';
  import { hub } from '$lib/status.svelte';

  let branch = $state(page.url.searchParams.get('branch') ?? '');
  let fixVersion = $state('');
  let job = $state<string | null>(null);
  let view = $state<AnalysisView | null>(null);
  let error = $state<string | null>(null);
  let patched = $state<Outcome | null>(null);

  $effect(() => {
    const id = page.url.searchParams.get('analysis');
    if (id && view?.id !== id) {
      api
        .analysis(id)
        .then((v) => {
          view = v;
          branch = v.branch;
        })
        .catch((e) => (error = message(e)));
    }
  });

  const cloned = $derived(hub.status?.repo.cloned ?? false);
  /** The reason "Ticketoverzicht maken" is greyed out, in words (null: it is not). */
  const why = $derived(
    !cloned
      ? 'Haal eerst de werkkopie op.'
      : hub.status?.active_job
        ? 'Er loopt al een taak: wacht tot die klaar is.'
        : !branch
          ? 'Kies eerst een release branch.'
          : null,
  );

  // The chosen branch stays in the address, so a reload keeps the place (an open ticketoverzicht has its own).
  $effect(() => {
    if (branch && !page.url.searchParams.get('analysis') && page.url.searchParams.get('branch') !== branch) {
      void goto(`?branch=${encodeURIComponent(branch)}`, { replaceState: true, keepFocus: true, noScroll: true });
    }
  });

  async function analyse() {
    error = null;
    view = null;
    patched = null;
    try {
      job = (
        await api.analyse({ kind: 'patch', compare: branch, fix_version: fixVersion || undefined })
      ).id;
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
  <Stepper {...dbtPath('patch', hub.status)} />
  <div>
    <h1>Een patch op een bestaande release</h1>
    <p class="muted">
      Hier voeg je tickets toe aan een release branch die al op GitLab staat, bijvoorbeeld een emergency drop (EDROP) of
      een ticket dat eerst was weggelaten. Aan het einde heeft die branch de extra tickets en kan je de patch live zetten
      op main (de productielijn).
    </p>
  </div>

  <section class="card">
    <BranchPicker
      bind:value={branch}
      writable
      preselect
      onpick={(b) => {
        fixVersion = b.fix_version ?? '';
      }}
    />
    <div class="row">
      <label class="fv">
        Fix version (optioneel)
        <input class="mono" bind:value={fixVersion} placeholder="bv. 2026_DROP05" />
        <span class="hint">Leeg laten: de hub neemt de DROP uit de naam van de branch.</span>
      </label>
      <button class="primary" onclick={analyse} disabled={!!why}>Ticketoverzicht maken voor {branch || 'de branch'}</button>
    </div>
    {#if why}
      <p class="hint">
        {why}
        {#if !cloned}<a href="/dbt#werkkopie">Naar de voorbereiding</a>{/if}
      </p>
    {/if}
  </section>

  {#if error}<ProblemCard message={error} actions={{ analyse: branch ? analyse : undefined }} />{/if}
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
    <section class="card">
      <div class="spread">
        <h2>{view.branch}: wat {view.analysis.request.source} heeft en deze release branch mist</h2>
        <span class="muted">gemaakt op {date(view.created)}</span>
      </div>
      <p class="muted">Het ticketoverzicht is gemaakt voor DROP {view.analysis.request.fix_version}.</p>
      <details class="tech">
        <summary>Technische details</summary>
        <p>
          Ticketoverzicht {view.id} · release branch op <code>{short(view.analysis.compare_head)}</code> · merge-base
          <code>{short(view.analysis.merge_base)}</code>
        </p>
      </details>
    </section>
    <Board bind:view />
    <Execute bind:view ondone={(o) => (patched = o)} onanalyse={analyse}>
      {#snippet next(outcome)}
        <div class="next">
          <h3>Volgende stappen</h3>
          <div class="row">
            <a class="button primary" href={`/dbt/release/promote?branch=${encodeURIComponent(outcome.branch)}&analysis=${encodeURIComponent(view?.id ?? "")}`}>Patch live zetten op main…</a>
            <a class="button" href={`/announce?analysis=${view?.id ?? ''}`}>Aankondiging maken…</a>
          </div>
        </div>
      {/snippet}
    </Execute>
  {/if}
</div>

<style>
  .fv {
    flex: 0 1 240px;
  }
  .row {
    align-items: end;
  }
</style>
