<script lang="ts">
  import { goto } from '$app/navigation';
  import { page } from '$app/state';
  import { api, message } from '$lib/api/client';
  import type { AnalysisView, Outcome } from '$lib/api/types';
  import Board from '$lib/components/Board.svelte';
  import BranchPicker from '$lib/components/BranchPicker.svelte';
  import Execute from '$lib/components/Execute.svelte';
  import JobLog from '$lib/components/JobLog.svelte';
  import { date, short } from '$lib/format';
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
  <div>
    <h1>Patch release</h1>
    <p class="muted">
      Voeg tickets toe aan een release branch die al gemaakt is: gereverte tickets worden opnieuw ingeschakeld, andere
      worden volledig gecherry-picked. Emergency-drop tickets en gereverte tickets die nu binnen de target vallen worden voorgesteld.
    </p>
  </div>

  <section class="card">
    <BranchPicker
      bind:value={branch}
      writable
      onpick={(b) => {
        fixVersion = b.fix_version ?? '';
      }}
    />
    <div class="row">
      <label class="fv">
        Fix version
        <input class="mono" bind:value={fixVersion} placeholder="uit de branchnaam" />
      </label>
      <button class="primary" onclick={analyse} disabled={!branch || !!hub.status?.active_job}>Analyseer {branch || 'de branch'}</button>
    </div>
  </section>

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
    <section class="card">
      <div class="spread">
        <h2>{view.branch}: wat {view.analysis.request.source} heeft en de branch mist</h2>
        <span class="muted">analyse {view.id} · {date(view.created)}</span>
      </div>
      <p class="muted">
        Release branch op <code>{short(view.analysis.compare_head)}</code> · merge-base
        <code>{short(view.analysis.merge_base)}</code> · target {view.analysis.request.fix_version}
      </p>
    </section>
    <Board bind:view />
    <Execute bind:view ondone={(o) => (patched = o)} onanalyse={analyse} />
    {#if patched?.pushed}
      <section class="card">
        <h2>Volgende stap</h2>
        <div class="row">
          <a class="button primary" href={`/dbt/release/promote?branch=${encodeURIComponent(view.branch)}`}>Promote de patch naar main…</a>
          <a class="button" href={`/announce?analysis=${view.id}`}>Announce de patch…</a>
        </div>
      </section>
    {/if}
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
