<script lang="ts">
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
  import { commitDate, plural, short } from '$lib/format';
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

  const main = $derived(hub.status?.defaults.main ?? 'origin/main');
  const kind = $derived(choice === 'auto' ? detection?.kind : choice);
  const readOnly = $derived(hub.status?.user ? !hub.status.user.can_release : false);
  const blocked = $derived(
    !!planned &&
      ((!!planned.rollback_from && !acceptRollback) ||
        (planned.losses.length > 0 && !acceptLosses)),
  );

  function detect(name: string) {
    api
      .promotion(name)
      .then((d) => (detection = d))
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
  <div>
    <h1>Promote naar main</h1>
    <p class="muted">
      Een <strong>nieuwe</strong> release reset main naar de merge-base van main en de release en merget de release
      (<code>--no-ff</code>). Een <strong>patch</strong> merget de release branch ongewijzigd op main. Beide worden gepusht
      met een lease op main zoals het voorbeeld die zag.
    </p>
  </div>

  <div class="grid-2">
    <section class="card">
      <BranchPicker bind:value={branch} writable />
    </section>

    <section class="card">
      <h2>{branch || 'Kies een branch'}</h2>
      {#if detection}
        {#if detection.nothing_to_promote}
          <p class="notice ok">{detection.reason}: niets te promoten.</p>
        {:else}
          <p>
            Gedetecteerd: <span class="pill" class:info={detection.kind === 'patch'} class:warn={detection.kind === 'new'}>{detection.kind}</span>
            <span class="muted">— {detection.reason}</span>
          </p>
        {/if}
        <p class="commit">
          main staat op <code>{detection.main_head.short}</code> {detection.main_head.subject}
          <span class="muted">· {detection.main_head.author}, {commitDate(detection.main_head.timestamp)}</span>
        </p>
        {#if detection.rollback_from}
          <p class="notice warn">
            main heeft {detection.rollback_from}, nieuwer dan {branch}: promoten rolt main terug.
          </p>
        {/if}
        <fieldset>
          <legend>Promotion</legend>
          <label class="inline"><input type="radio" bind:group={choice} value="auto" /> Zoals gedetecteerd ({detection.kind})</label>
          <label class="inline"><input type="radio" bind:group={choice} value="new" /> Nieuwe release (reset main)</label>
          <label class="inline"><input type="radio" bind:group={choice} value="patch" /> Patch (merge op main)</label>
        </fieldset>
        <div class="row">
          <button class="primary" onclick={() => start(true)} disabled={!!hub.status?.active_job || readOnly}>Voorbeeld…</button>
          {#if readOnly}<span class="hint">Je account mag niet releasen.</span>{/if}
        </div>
      {:else if branch}
        <p class="muted">Main bekijken…</p>
      {/if}
      {#if error}
        <ProblemCard message={error} actions={{ preview: () => start(true), repair }} />
      {/if}
      {#if previewJob}
        <JobLog
          jobId={previewJob}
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
        <p class="notice ok">
          {result.branch} staat op main ({result.kind}){result.main_head ? ` at ${short(result.main_head)}` : ''}.
        </p>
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
            ? 'Een nieuwe release: main wordt de release branch. Elk bestand toont de commits die het meebrachten en hun auteurs.'
            : 'Een patch: main na het mergen van de release branch erop. Elk bestand toont de commits die main nog niet heeft en hun auteurs.'}
        />
      {/key}
    </section>
  {/if}
</div>

<ConfirmDialog
  bind:open={confirming}
  title={`${branch} promoten naar ${main}?`}
  confirmLabel={kind === 'new' ? 'Reset main en merge' : 'Merge op main'}
  danger={kind === 'new' || !!planned?.rollback_from}
  {blocked}
  onconfirm={() => start(false)}
>
  {#if planned}
    <p class="muted">{planned.reason}</p>
    {#if planned.kind === 'new'}
      <p>
        Main wordt gereset naar <code>{short(planned.merge_base)}</code> (de merge-base van main en de release),
        <code>{branch}</code> wordt gemerged met <code>--no-ff</code>, en main wordt enkel gepusht als het nog op
        <code>{short(planned.main_before)}</code> staat en {branch} nog op <code>{short(planned.release_head)}</code>.
      </p>
    {:else}
      <p><code>{branch}</code> wordt met <code>--no-ff</code> op main gemerged (bij een changelog-conflict wordt de versie van de release genomen).</p>
    {/if}
    {#if planned.rollback_from}
      <div class="notice warn">
        main heeft {planned.rollback_from}, een nieuwere release.
        <label class="inline"><input type="checkbox" bind:checked={acceptRollback} /> Rol main terug naar {branch}</label>
      </div>
    {/if}
    {#if planned.losses.length}
      <div class="notice error">
        <strong>De reset dropt {plural(planned.losses.length, 'commit')} van main die dev niet heeft:</strong>
        <ul>
          {#each planned.losses as lost (lost.commit.hash)}
            <li><code>{lost.commit.short}</code> {lost.commit.subject} <span class="muted">({lost.commit.author})</span></li>
          {/each}
        </ul>
        <p>Vraag de developers om deze fixes eerst naar dev te mergen voor je released, of aanvaard dat ze van main verdwijnen.</p>
        <label class="inline"><input type="checkbox" bind:checked={acceptLosses} /> Aanvaard het verlies van deze commits</label>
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
  input[type='radio'] {
    width: auto;
    min-height: 0;
  }
  ul {
    margin: 0.3rem 0;
    padding-left: 1.2rem;
  }
</style>
