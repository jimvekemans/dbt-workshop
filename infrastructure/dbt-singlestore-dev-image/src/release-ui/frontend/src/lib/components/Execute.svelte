<script lang="ts">
  // Preview (dry run) → confirm → execute, for a release or a patch of a stored analysis. The execution is
  // bound to what the preview saw on origin; anything that would be lost needs an explicit tick. A release branch
  // that exists on origin is refused by the preview exactly as by the run unless it is recreated (`force`): the
  // choice is made before the preview, and the run sends the choice the preview was made with.
  import { api, message, type Job } from '$lib/api/client';
  import type {
    AnalysisView,
    OnConflictChoice,
    Outcome,
    StrategyChoice,
    Suggestion,
  } from '$lib/api/types';
  import { plural } from '$lib/format';
  import { hub } from '$lib/status.svelte';
  import ChangesView from './ChangesView.svelte';
  import ConfirmDialog from './ConfirmDialog.svelte';
  import JobLog from './JobLog.svelte';
  import OutcomeView from './OutcomeView.svelte';
  import ProblemCard from './ProblemCard.svelte';

  let {
    view = $bindable(),
    ondone,
    onanalyse,
  }: {
    view: AnalysisView;
    ondone?: (outcome: Outcome) => void;
    /** Starts a new analysis (the page knows how). */
    onanalyse?: () => void;
  } = $props();

  const release = $derived(view.analysis.request.kind === 'release');
  let branch = $state('');
  let force = $state(false);
  let acceptLosses = $state(false);
  let onConflict = $state<OnConflictChoice>('pause');
  let strategy = $state<StrategyChoice>('theirs_hunks');
  let exists = $state(false);
  let previewJob = $state<string | null>(null);
  let runJob = $state<string | null>(null);
  let planned = $state<Outcome | null>(null);
  /** The `force` the shown preview was made with: the run must ask for the same. */
  let previewedForce = $state(false);
  let result = $state<Outcome | null>(null);
  let failure = $state<string | null>(null);
  let notice = $state<string | null>(null);
  let confirming = $state(false);
  let repairJob = $state<string | null>(null);

  $effect(() => {
    branch = view.branch;
  });

  $effect(() => {
    if (!release) return;
    const name = branch;
    api
      .releaseBranches()
      .then((branches) => (exists = branches.some((b) => b.name === name)))
      .catch(() => (exists = false));
  });

  const outcomeOf = (job: Job) =>
    job.result?.type === 'release' || job.result?.type === 'patch' ? job.result.outcome : null;

  const losses = $derived(planned?.losses ?? []);
  const canConfirm = $derived(losses.length === 0 || acceptLosses);
  const readOnly = $derived(hub.status?.user ? !hub.status.user.can_release : false);

  async function start(dryRun: boolean) {
    failure = null;
    notice = null;
    try {
      const options = { on_conflict: onConflict, strategy };
      const job = release
        ? await api.release({
            analysis_id: view.id,
            branch,
            dry_run: dryRun,
            force: dryRun ? force : previewedForce,
            ...(dryRun ? {} : { expect: planned?.origin ?? undefined, accept_losses: acceptLosses }),
            ...options,
          })
        : await api.patch({ analysis_id: view.id, dry_run: dryRun, ...options });
      if (dryRun) {
        planned = null;
        acceptLosses = false;
        previewedForce = force;
        previewJob = job.id;
      } else {
        confirming = false;
        result = null;
        runJob = job.id;
      }
    } catch (e) {
      failure = message(e);
      confirming = false;
    }
  }

  /** A conflict suggestion: stop this run, change the board, and preview again. */
  async function suggest(suggestion: Suggestion, job: Job) {
    try {
      await api.resolve(job.id, { action: 'abort', choices: {} });
      const selection = new Set(view.selection);
      if (suggestion.action === 'keep_instead') selection.delete(suggestion.ticket);
      else selection.add(suggestion.ticket);
      view = await api.select(view.id, [...selection], view.version);
      notice = `Run gestopt; op het bord wordt ${suggestion.ticket} nu ${suggestion.action === 'keep_instead' ? 'behouden' : release ? 'gerevert' : 'toegevoegd'}. Doe opnieuw een preview.`;
      runJob = null;
    } catch (e) {
      failure = message(e);
    }
  }

  async function repair() {
    try {
      repairJob = (await api.repair()).id;
    } catch (e) {
      failure = message(e);
    }
  }

  const problemActions = $derived({
    preview: () => start(true),
    analyse: onanalyse,
    repair,
    recreate: release
      ? () => {
          force = true;
          void start(true);
        }
      : undefined,
    reload: async () => {
      view = await api.analysis(view.id);
    },
  });
</script>

<section class="card">
  <div class="spread">
    <h2>{release ? 'De release maken' : 'De patch toepassen'}</h2>
    <span class="muted">
      {release ? `${plural(view.selection.length, 'ticket')} gerevert` : `${plural(view.selection.length, 'ticket')} toegevoegd`}
    </span>
  </div>
  {#if release}
    <!-- Not a field: the branch is the prefix plus the fix version of the analysis. -->
    <p>
      Release branch <code>{branch}</code>
      <span class="muted">voor fix version {view.analysis.request.fix_version}</span>
    </p>
    {#if exists}
      <label class="inline">
        <input type="checkbox" bind:checked={force} />
        {branch} bestaat al op origin: maak ze opnieuw aan (vervangt ze, met een lease)
      </label>
      {#if !force}
        <p class="hint">Zonder dit vinkje weigert al de preview: maak ze opnieuw aan, of patch ze.</p>
      {/if}
    {/if}
  {:else}
    <p class="muted">
      Checkt <code>{view.branch}</code> uit zoals die op origin staat, activeert gereverte tickets opnieuw, cherry-pickt de merges van
      de andere (<code>-m 1</code>), herschrijft de changelog en pusht (met een lease).
    </p>
  {/if}
  <details class="options">
    <summary>Conflicts: {onConflict === 'pause' ? 'stoppen en het me vragen' : 'automatisch oplossen'}{strategy === 'strict' ? ', strict' : ''}</summary>
    <fieldset>
      <label class="inline"><input type="radio" bind:group={onConflict} value="pause" /> Stoppen en het me vragen (aanbevolen)</label>
      <label class="inline"><input type="radio" bind:group={onConflict} value="theirs" /> Automatisch oplossen in het voordeel van {release ? 'de revert' : 'de gepickte wijziging'} (en loggen)</label>
      <label class="inline"><input type="checkbox" checked={strategy === 'strict'} onchange={(e) => (strategy = e.currentTarget.checked ? 'strict' : 'theirs_hunks')} /> Strict: ook stoppen bij conflicterende lijnen (standaard: lijnen nemen {release ? 'de revert' : 'de wijziging'}, zoals voorheen)</label>
    </fieldset>
  </details>
  <div class="row">
    <button class="primary" onclick={() => start(true)} disabled={view.stale || !branch || readOnly}>Preview van de git-stappen…</button>
    {#if view.stale}<span class="hint">Verouderde analyse: analyseer opnieuw.</span>{/if}
    {#if readOnly}<span class="hint">Je account mag geen releases maken.</span>{/if}
  </div>
  {#if notice}<p class="notice">{notice}</p>{/if}
  {#if failure}<ProblemCard message={failure} actions={problemActions} />{/if}
  {#if previewJob}
    <JobLog
      jobId={previewJob}
      ondone={(job) => {
        planned = outcomeOf(job);
        if (planned) confirming = true;
        else if (job.error) failure = job.error;
      }}
    />
  {/if}
  {#if runJob}
    <JobLog
      jobId={runJob}
      onsuggestion={suggest}
      ondone={(job) => {
        result = outcomeOf(job);
        if (result) ondone?.(result);
        else if (job.error) failure = job.error;
      }}
    />
  {/if}
  {#if repairJob}<JobLog jobId={repairJob} />{/if}
  {#if result}
    <div class="notice ok">
      {result.pushed ? `${result.branch} is gepusht.` : `${result.branch} is niet gepusht.`}
    </div>
    <OutcomeView outcome={result} />
    {#if result.pushed}
      <ChangesView
        scope="dbt"
        from={release ? view.analysis.compare_head : (result.origin?.head ?? view.analysis.compare_head)}
        to={`origin/${result.branch}`}
        title={release ? `${result.branch} vergeleken met ${view.analysis.request.compare}` : `Wat de patch wijzigde op ${result.branch}`}
        intro="Bij elk bestand staan de commits die het wijzigden en hun auteurs."
      />
    {/if}
    {#if result.changelog}
      <details>
        <summary>{result.changelog.path}</summary>
        <pre class="changelog">{result.changelog.content}</pre>
      </details>
    {/if}
  {/if}
</section>

<ConfirmDialog
  bind:open={confirming}
  title={release ? `${branch} pushen?` : `${view.branch} patchen?`}
  confirmLabel={release ? (previewedForce ? 'Opnieuw aanmaken en pushen' : 'Aanmaken en pushen') : 'Toepassen en pushen'}
  danger={(release && previewedForce) || losses.length > 0}
  blocked={!canConfirm}
  onconfirm={() => start(false)}
>
  {#if planned}
    <p>
      {release
        ? `De branch wordt gemaakt vanaf ${view.analysis.request.source} op ${view.analysis.source_head.slice(0, 8)}, daarna:`
        : `Op ${view.branch} bij ${view.analysis.compare_head.slice(0, 8)}:`}
    </p>
    <OutcomeView outcome={planned} />
    {#if losses.length}
      <div class="notice error">
        <strong>Opnieuw aanmaken verliest {plural(losses.length, 'commit')} die enkel {branch} heeft:</strong>
        <ul>
          {#each losses as lost (lost.commit.hash)}
            <li><code>{lost.commit.short}</code> {lost.commit.subject} <span class="muted">({lost.commit.author})</span></li>
          {/each}
        </ul>
        <p>Vraag de developers om deze eerst naar dev te mergen, of aanvaard dat ze verloren gaan.</p>
        <label class="inline"><input type="checkbox" bind:checked={acceptLosses} /> Ik aanvaard dat deze commits verloren gaan</label>
      </div>
    {/if}
    {#if planned.changelog}
      <details>
        <summary>Changelog: {planned.changelog.path} (de laatste commit van de branch)</summary>
        <pre class="changelog">{planned.changelog.content}</pre>
      </details>
    {/if}
    {#if release && previewedForce && planned.origin?.head}
      <p class="notice warn">De bestaande {branch} op origin wordt vervangen, enkel als ze nog steeds is wat deze preview zag.</p>
    {/if}
  {/if}
</ConfirmDialog>

<style>
  .options summary {
    cursor: pointer;
    color: var(--muted);
  }
  fieldset {
    border: none;
    padding: 0.4rem 0 0;
    margin: 0;
    display: grid;
    gap: 0.3rem;
  }
  input[type='radio'] {
    width: auto;
    min-height: 0;
  }
  .changelog {
    max-height: 320px;
    overflow: auto;
    font-size: 0.78rem;
    background: var(--surface-2);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    padding: 0.5rem;
    white-space: pre-wrap;
  }
  ul {
    margin: 0.3rem 0;
    padding-left: 1.2rem;
  }
</style>
