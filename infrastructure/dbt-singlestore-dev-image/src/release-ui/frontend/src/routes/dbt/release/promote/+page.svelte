<script lang="ts">
  import { goto } from '$app/navigation';
  import { page } from '$app/state';
  import { api, message } from '$lib/api/client';
  import type { Detection, PromotionChoice, Promoted } from '$lib/api/types';
  import type { Job } from '$lib/api/client';
  import BranchPicker from '$lib/components/BranchPicker.svelte';
  import ChangesView from '$lib/components/ChangesView.svelte';
  import ConfirmDialog from '$lib/components/ConfirmDialog.svelte';
  import DagSteps from '$lib/components/DagSteps.svelte';
  import JobLog from '$lib/components/JobLog.svelte';
  import ProblemCard from '$lib/components/ProblemCard.svelte';
  import Stepper from '$lib/components/Stepper.svelte';
  import { commitDate, plural, short } from '$lib/format';
  import { dbtPath } from '$lib/paths';
  import { hub } from '$lib/status.svelte';

  let branch = $state(page.url.searchParams.get('branch') ?? '');
  let detection = $state<Detection | null>(null);
  let choice = $state<PromotionChoice>('auto');
  let error = $state<string | null>(null);
  let previewJob = $state<string | null>(null);
  let runJob = $state<string | null>(null);
  let repairJob = $state<string | null>(null);
  let planned = $state<Promoted | null>(null);
  let result = $state<Promoted | null>(null);
  let confirming = $state(false);
  let acceptRollback = $state(false);
  let acceptLosses = $state(false);
  // Bumped when the release branch got a commit here (DROP steps in the DAG): what main gets is read again.
  let branchVersion = $state(0);

  // The ticketoverzicht the user came from (if any): the aankondiging page opens on it.
  const analysis = page.url.searchParams.get('analysis');
  const announceHref = analysis ? `/announce?analysis=${encodeURIComponent(analysis)}` : '/announce';

  // The chosen branch stays in the address, so a reload keeps the place.
  $effect(() => {
    if (branch && page.url.searchParams.get('branch') !== branch) {
      const query = new URLSearchParams(page.url.searchParams);
      query.set('branch', branch);
      void goto(`?${query}`, { replaceState: true, keepFocus: true, noScroll: true });
    }
  });

  const cloned = $derived(hub.status?.repo.cloned ?? false);
  const recommended = $derived(detection?.kind === 'patch' ? 'een patch' : 'een nieuwe release');
  const kind = $derived(choice === 'auto' ? detection?.kind : choice);
  const readOnly = $derived(hub.status?.user ? !hub.status.user.can_release : false);
  /** The reason "Voorbeeld" is greyed out, in words (null: it is not). */
  const why = $derived(
    readOnly
      ? 'Je account mag niet releasen.'
      : hub.status?.active_job
        ? 'Er loopt al een taak: wacht tot die klaar is.'
        : null,
  );
  const canReopen = $derived(!!planned && !confirming && !runJob);
  const blocked = $derived(
    !!planned &&
      ((!!planned.rollback_from && !acceptRollback) ||
        (planned.losses.length > 0 && !acceptLosses)),
  );

  function detect(name: string) {
    api
      .promotion(name)
      .then((d) => {
        if (name === branch) detection = d;
      })
      .catch((e) => (error = message(e)));
  }

  $effect(() => {
    const name = branch;
    detection = null;
    planned = null;
    result = null;
    error = null;
    if (name) detect(name);
  });

  /** DROP steps were committed on the release branch: an earlier preview no longer shows what will be promoted. */
  function dagChanged(changed: boolean) {
    if (!changed) return;
    planned = null;
    previewJob = null;
    branchVersion++;
    detect(branch);
  }

  const promotedOf = (job: Job) => (job.result?.type === 'promotion' ? job.result.promoted : null);

  async function start(dryRun: boolean) {
    error = null;
    try {
      const job = await api.promote({
        branch,
        kind: choice,
        dry_run: dryRun,
        ...(dryRun
          ? {}
          : {
              expect_main: planned?.main_before,
              // The release head the preview promoted: refused if the branch moved since.
              expect_release: planned?.release_head || undefined,
              accept_rollback: acceptRollback,
              accept_losses: acceptLosses,
            }),
      });
      if (dryRun) {
        planned = null;
        acceptRollback = false;
        acceptLosses = false;
        runJob = null;
        previewJob = job.id;
      } else {
        confirming = false;
        runJob = job.id;
      }
    } catch (e) {
      error = message(e);
      confirming = false;
    }
  }

  async function repair() {
    try {
      repairJob = (await api.repair()).id;
    } catch (e) {
      error = message(e);
    }
  }
</script>

<div class="page">
  <Stepper {...dbtPath('promote', hub.status)} />
  <div>
    <h1>Release live zetten op main</h1>
    <p class="muted">
      Hier zet je een release branch live (promote): main, de productielijn, krijgt de inhoud van de release. Bij een
      <strong>nieuwe</strong> release wordt main gelijkgezet met de release; bij een <strong>patch</strong> wordt de
      patch aan main toegevoegd. Je ziet eerst een voorbeeld en bevestigt daarna. Aan het einde staat de release op
      main en kan je de aankondiging maken.
    </p>
  </div>

  <div class="grid-2">
    <section class="card">
      <BranchPicker bind:value={branch} writable preselect />
    </section>

    <section class="card">
      <h2>{branch || 'Kies een release branch'}</h2>
      {#if !cloned}
        <p class="notice warn">Er is nog geen werkkopie. <a href="/dbt#werkkopie">Haal ze eerst op</a>.</p>
      {/if}
      {#if detection}
        {#if detection.nothing_to_promote}
          {#if !result?.pushed}
            <div class="result" role="status">
              <strong>Deze release staat al volledig op main. Hier is niets meer te doen.</strong>
              <a class="button primary" href={announceHref}>Volgende stap: aankondiging maken…</a>
            </div>
          {/if}
        {:else}
          <p>
            {detection.kind === 'new'
              ? 'Dit is een nieuwe release: main heeft er nog niets van.'
              : 'Dit is een patch: main heeft al een deel van deze release.'}
          </p>
        {/if}
        <p class="commit">
          main staat nu op: {detection.main_head.subject}
          <span class="muted">· {detection.main_head.author}, {commitDate(detection.main_head.timestamp)}</span>
        </p>
        <details class="tech">
          <summary>Technische details</summary>
          <p>Gedetecteerd: <code>{detection.kind}</code>. Reden van de server: {detection.reason}</p>
          <p>main op <code>{detection.main_head.short}</code></p>
        </details>
        {#if detection.rollback_from}
          <p class="notice warn">
            main heeft al {detection.rollback_from}, een nieuwere release dan {branch}. Deze release live zetten zet main
            dus terug naar een oudere stand.
          </p>
        {/if}
        {#if !detection.nothing_to_promote}
          <fieldset>
            <legend>Wat gebeurt er met main?</legend>
            <label class="inline"><input type="radio" bind:group={choice} value="auto" /> Zoals herkend: {recommended} (aanbevolen)</label>
            <label class="inline"><input type="radio" bind:group={choice} value="new" /> Nieuwe release: main wordt gelijkgezet met de release</label>
            <label class="inline"><input type="radio" bind:group={choice} value="patch" /> Patch: de release wordt aan main toegevoegd</label>
          </fieldset>
          <div class="row">
            <button class="primary" onclick={() => start(true)} disabled={!!why}>Voorbeeld maken…</button>
            {#if canReopen}<button onclick={() => (confirming = true)}>Bevestiging opnieuw openen</button>{/if}
            {#if why}<span class="hint">{why}</span>{/if}
          </div>
        {/if}
      {:else if branch}
        <p class="muted">main bekijken…</p>
      {/if}
      {#if error}
        <ProblemCard message={error} actions={{ preview: () => start(true), repair }} />
      {/if}
      {#if previewJob && !runJob}
        <JobLog
          jobId={previewJob}
          example
          ondone={(job) => {
            planned = promotedOf(job);
            if (planned && !planned.nothing_to_promote) confirming = true;
            else if (job.error) error = job.error;
          }}
        />
      {/if}
      {#if runJob}
        <JobLog
          jobId={runJob}
          ondone={(job) => {
            result = promotedOf(job);
            if (result) detect(branch);
            else if (job.error) error = job.error;
          }}
        />
      {/if}
      {#if repairJob}<JobLog jobId={repairJob} />{/if}
      {#if result?.pushed}
        <div class="result" role="status">
          <strong>{result.branch} staat live op main</strong>
          <span>
            {result.kind === 'patch' ? 'De patch is aan main toegevoegd.' : 'main is gelijkgezet met deze release.'}
            Volgende stap: de aankondiging.
          </span>
          <a class="button primary" href={announceHref}>Aankondiging maken…</a>
          <details class="tech">
            <summary>Technische details</summary>
            <p>Soort: <code>{result.kind}</code>{result.main_head ? ` · main staat nu op ${short(result.main_head)}` : ''}</p>
          </details>
        </div>
      {/if}
    </section>
  </div>

  {#if detection && detection.kind === 'new' && !detection.nothing_to_promote && hub.status?.defaults.release_dag && !result?.pushed}
    {#key branch}
      <DagSteps {branch} context="promote" onanswered={dagChanged} />
    {/key}
  {/if}

  {#if detection && !detection.nothing_to_promote}
    <section class="card">
      {#key branchVersion}
        <ChangesView
          scope="dbt"
          promotion={branch}
          title={`Wat main krijgt van ${branch}`}
          intro={detection.kind === 'new'
            ? 'Een nieuwe release: main wordt gelijkgezet met de release branch. Elk bestand toont de wijzigingen die het meebrachten en hun auteurs.'
            : 'Een patch: main na het toevoegen van de release branch. Elk bestand toont de wijzigingen die main nog niet heeft en hun auteurs.'}
        />
      {/key}
    </section>
  {/if}
</div>

<ConfirmDialog
  bind:open={confirming}
  title={`${branch} live zetten op main?`}
  confirmLabel={kind === 'new' ? 'Zet live op main' : 'Voeg toe aan main'}
  danger={kind === 'new' || !!planned?.rollback_from}
  {blocked}
  onconfirm={() => start(false)}
>
  {#if planned}
    {#if planned.kind === 'new'}
      <p>
        main, de productielijn, wordt gelijkgezet met deze release. Wat er nu op main staat wordt vervangen door de
        inhoud van <code>{branch}</code>. Terug naar een eerdere release kan door die opnieuw live te zetten.
      </p>
    {:else}
      <p>Deze patch wordt aan main toegevoegd: wat er al op main staat blijft, <code>{branch}</code> komt erbij.</p>
    {/if}
    <details class="tech">
      <summary>Technische details</summary>
      <p>Server: {planned.reason}</p>
      {#if planned.kind === 'new'}
        <p>
          main wordt gereset naar <code>{short(planned.merge_base)}</code> (de merge-base van main en de release),
          <code>{branch}</code> wordt gemerged met <code>--no-ff</code>, en main wordt enkel gepusht (met een lease) als
          het nog op <code>{short(planned.main_before)}</code> staat en {branch} nog op <code>{short(planned.release_head)}</code>.
        </p>
      {:else}
        <p><code>{branch}</code> wordt met <code>--no-ff</code> op main gemerged (bij een changelog-conflict wordt de versie van de release genomen).</p>
      {/if}
    </details>
    {#if planned.rollback_from}
      <div class="notice warn">
        main heeft al {planned.rollback_from}, een nieuwere release. Live zetten zet main terug naar de oudere stand van {branch}.
        <label class="inline"><input type="checkbox" bind:checked={acceptRollback} /> Ik ga ermee akkoord dat main teruggaat naar {branch}</label>
      </div>
    {/if}
    {#if planned.losses.length}
      <div class="notice error">
        <strong>Dit laat {plural(planned.losses.length, 'wijziging', 'wijzigingen')} vallen die alleen op main staan en niet op dev.</strong>
        <p>Vraag de ontwikkelaars ze eerst naar dev te brengen voor je live zet, of ga ermee akkoord dat ze van main verdwijnen.</p>
        <details class="tech">
          <summary>Technische details: welke wijzigingen</summary>
          <ul>
            {#each planned.losses as lost (lost.commit.hash)}
              <li><code>{lost.commit.short}</code> {lost.commit.subject} <span class="muted">({lost.commit.author})</span></li>
            {/each}
          </ul>
        </details>
        <label class="inline"><input type="checkbox" bind:checked={acceptLosses} /> Ik ga ermee akkoord dat deze wijzigingen van main verdwijnen</label>
      </div>
    {/if}
  {/if}
</ConfirmDialog>

<style>
  fieldset {
    border: 1px solid var(--border);
    border-radius: var(--radius);
    display: grid;
    gap: 0.35rem;
    padding: 0.6rem 0.8rem;
    margin: 0;
  }
  legend {
    font-weight: 500;
    padding: 0 0.3rem;
  }
  .commit {
    overflow-wrap: anywhere;
  }
  .result {
    display: grid;
    gap: 0.6rem;
    justify-items: start;
    padding: 1rem 1.1rem;
    border-radius: var(--radius-lg);
    background: var(--keep-bg);
    border: 2px solid var(--keep-border);
  }
  .result > strong {
    font-size: 1.2rem;
    color: var(--keep);
    overflow-wrap: anywhere;
  }
  input[type='radio'] {
    width: auto;
    min-height: 0;
  }
  ul {
    margin: 0.3rem 0;
    padding-left: 1.2rem;
  }
</style>
