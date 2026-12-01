<script lang="ts">
  import { message, vs } from '$lib/api/client';
  import type { CleanupBranch, CleanupOutcome, CleanupReason, CleanupReport, DeleteStep, DeleteStepOutcome } from '$lib/api/types';
  import type { Job } from '$lib/api/client';
  import { capRows, ROW_CAP } from '$lib/caprows';
  import ConfirmDialog from '$lib/components/ConfirmDialog.svelte';
  import JobLog from '$lib/components/JobLog.svelte';
  import { matcher } from '$lib/filter';
  import { commitDate, plural } from '$lib/format';
  import { hub } from '$lib/status.svelte';
  import { may, vaultspeed } from '$lib/vaultspeed.svelte';

  const summary = $derived(hub.status?.vaultspeed ?? null);
  const cloned = $derived(!!summary?.repo.cloned);

  let report = $state<CleanupReport | null>(null);
  let loading = $state(false);
  let error = $state<string | null>(null);

  // What is listed: the reasons that are ticked, the kinds, a minimum age and a search.
  const REASONS: CleanupReason[] = ['merged_everywhere', 'archived_everywhere', 'outdated', 'never_promoted'];
  let reasons = $state<Record<CleanupReason, boolean>>({
    merged_everywhere: true,
    archived_everywhere: true,
    outdated: true,
    never_promoted: true,
  });
  let kinds = $state({ zip: true, release: true });
  // A branch that is younger may simply not be released yet.
  let minDays = $state(30);
  let filter = $state('');
  let uncapped = $state(false);

  let chosen = $state<Record<string, boolean>>({});
  let acceptLosses = $state(false);
  let previewJob = $state<string | null>(null);
  let runJob = $state<string | null>(null);
  let planned = $state<CleanupOutcome | null>(null);
  let result = $state<CleanupOutcome | null>(null);
  let confirming = $state(false);

  async function load() {
    loading = true;
    try {
      report = await vs.cleanup();
      error = null;
      // What is gone cannot stay chosen.
      const names = new Set(report.branches.map((b) => b.name));
      chosen = Object.fromEntries(Object.entries(chosen).filter(([name, on]) => on && names.has(name)));
    } catch (e) {
      error = message(e);
    } finally {
      loading = false;
    }
  }
  $effect(() => {
    if (cloned && !report && !loading && !error) void load();
  });

  const lowest = $derived(report?.environments[0] ?? 'LDV');
  const second = $derived(report?.environments[1] ?? 'ABT');
  const labels = $derived<Record<CleanupReason, { label: string; explain: string }>>({
    merged_everywhere: {
      label: 'Overal gemerged',
      explain: `De branch zit in elke omgeving waar hij heen moet: een zip branch in ${report?.environments.join(', ') ?? 'alle omgevingen'}, een release branch in alle omgevingen behalve ${lowest} (die CI zelf voedt).`,
    },
    archived_everywhere: {
      label: 'Overal gearchiveerd',
      explain: 'De zip van de branch staat in de archive-map van elke omgeving: overal gedeployed.',
    },
    outdated: {
      label: `${report?.outdated_after ?? 200}+ versies oud`,
      explain: `Het zipnummer ligt ${report?.outdated_after ?? 200} of meer onder dat van de nieuwste generatie${report?.newest ? ` (${report.newest.zip})` : ''}.`,
    },
    never_promoted: {
      label: `Nooit in ${second}`,
      explain: `Een zip branch die niet verder kwam dan ${lowest} (niet gemerged in een hogere omgeving, zip daar niet staged of gearchiveerd), of een release branch die in geen enkele omgeving zit.`,
    },
  });

  const days = (branch: CleanupBranch) => Math.floor((Date.now() / 1000 - branch.head.timestamp) / 86400);
  const matches = $derived(matcher(filter));
  const candidates = $derived((report?.branches ?? []).filter((b) => b.reasons.length > 0));
  const count = (reason: CleanupReason) => candidates.filter((b) => b.reasons.includes(reason)).length;
  const visible = $derived(
    candidates.filter(
      (b) =>
        b.reasons.some((r) => reasons[r]) &&
        kinds[b.kind] &&
        days(b) >= (Number(minDays) || 0) &&
        matches([b.name, ...b.zips, ...b.fix_versions, ...b.reasons.map((r) => labels[r].label)]),
    ),
  );
  const selected = $derived((report?.branches ?? []).filter((b) => chosen[b.name]));
  const hiddenSelected = $derived(selected.filter((b) => !visible.includes(b)).length);
  const losing = $derived(selected.filter((b) => !b.contained));

  // Deleting is a force push on the rule of each kind that is chosen.
  const right = $derived.by(() => {
    if (!summary) return { ok: false, reason: null as string | null };
    for (const [kind, prefix] of [['zip', summary.zip_prefix], ['release', summary.release_prefix]] as const) {
      if (!selected.some((b) => b.kind === kind)) continue;
      const r = may(hub.status?.auth, hub.status?.user, `${prefix}x`, 'force');
      if (!r.ok) return r;
    }
    return { ok: true, reason: null };
  });

  const selectAll = () => visible.forEach((b) => (chosen[b.name] = true));
  const selectNone = () => visible.forEach((b) => (chosen[b.name] = false));

  // A new choice makes an earlier preview say nothing any more.
  const key = $derived(selected.map((b) => `${b.name}@${b.head.hash}`).join(','));
  let previewedFor = $state('');
  $effect(() => {
    if (key !== previewedFor) {
      planned = null;
      previewJob = null;
    }
  });

  const request = (dryRun: boolean) => ({
    request: {
      branches: selected.map((b) => ({ branch: b.name, expect: b.head.hash })),
      accept_losses: acceptLosses,
    },
    dry_run: dryRun,
  });
  const outcomeOf = (job: Job) => (job.result?.type === 'vs_cleanup' ? job.result.outcome : null);
  const stepsWith = (outcome: CleanupOutcome | null, ...names: DeleteStepOutcome[]) =>
    (outcome?.steps ?? []).filter((s) => names.includes(s.outcome));

  async function preview() {
    error = null;
    result = null;
    runJob = null;
    acceptLosses = false;
    previewedFor = key;
    try {
      previewJob = (await vs.cleanups(request(true))).id;
    } catch (e) {
      error = message(e);
    }
  }

  async function execute() {
    confirming = false;
    error = null;
    try {
      runJob = (await vs.cleanups(request(false))).id;
    } catch (e) {
      error = message(e);
    }
  }

  const outcomeLabels: Record<DeleteStepOutcome, string> = {
    planned: 'gaat weg',
    deleted: 'verwijderd',
    moved: 'verplaatst: blijft',
    gone: 'was al weg',
    failed: 'geweigerd: blijft',
  };
  const restore = (step: DeleteStep) => `git push origin ${step.head}:refs/heads/${step.branch}`;
</script>

<div class="page">
  <div class="spread">
    <div>
      <h1>Opruimen</h1>
      <p class="muted">
        Zip branches (<code>{summary?.zip_prefix ?? 'release/'}*</code>) en release branches (<code>{summary?.release_prefix ?? 'feature/'}*</code>)
        op origin die hun werk gedaan hebben. <code>{summary?.main ?? 'main'}</code> en de omgevingen kunnen hier nooit weg, en
        niets verdwijnt zonder preview.
      </p>
    </div>
    {#if cloned}
      <button onclick={load} disabled={loading}>{loading ? 'Bezig…' : 'Opnieuw lezen'}</button>
    {/if}
  </div>

  {#if !cloned}
    <p class="notice warn">Clone eerst de framework repository, op de <a href="/vaultspeed">VaultSpeed hub</a>.</p>
  {:else if !report}
    <p class={error ? 'notice error' : 'muted'}>{error ?? 'De branches worden gelezen…'}</p>
  {:else}
    <section class="card">
      <div class="spread">
        <h2>Wat mag weg</h2>
        <span class="muted">
          {plural(candidates.length, 'branch', 'branches')} met een reden, van {report.branches.length} zip en release branches op origin
        </span>
      </div>

      <ul class="reasons">
        {#each REASONS as reason (reason)}
          <li>
            <label class="inline">
              <input type="checkbox" bind:checked={reasons[reason]} />
              <strong>{labels[reason].label}</strong>
              <span class="pill">{count(reason)}</span>
            </label>
            <span class="hint">{labels[reason].explain}</span>
          </li>
        {/each}
      </ul>

      {#if report.newest}
        <p class="hint">
          Nieuwste generatie: <code>{report.newest.zip}</code>, het hoogste zipnummer bij de hoogste fix version
          (<code>{report.newest.fix_version}</code>). Een hoger nummer zonder ticket (een zip met de hand gemaakt) of voor een
          oudere fix version telt niet als nieuwste, en krijgt dus ook geen "versies achter".
        </p>
      {:else}
        <p class="notice warn">
          Geen nieuwste generatie bekend: geen enkele zip heeft een ticket met een fix version (antwoordt Jira?). Daardoor is
          niets "{labels.outdated.label}".
        </p>
      {/if}

      <div class="toolbar">
        <input
          type="search"
          class="mono"
          bind:value={filter}
          placeholder="Zoek op branch, zip of fix version, bv. *_FMC of 2026_DROP1?"
          aria-label="Filter de branches"
        />
        <label class="inline"><input type="checkbox" bind:checked={kinds.zip} /> Zip branches</label>
        <label class="inline"><input type="checkbox" bind:checked={kinds.release} /> Release branches</label>
        <label class="inline">
          Ouder dan <input type="number" min="0" step="1" bind:value={minDays} class="days" aria-label="Minimale leeftijd in dagen" /> dagen
        </label>
        <span class="row">
          <button class="small ghost" onclick={selectAll} disabled={visible.length === 0}>Alles selecteren</button>
          <button class="small ghost" onclick={selectNone} disabled={visible.length === 0}>Niets selecteren</button>
        </span>
      </div>
      <p class="hint">
        <strong>{selected.length}</strong> geselecteerd{hiddenSelected ? `, waarvan ${hiddenSelected} nu niet getoond` : ''}
        · {visible.length} van {candidates.length} getoond. De leeftijd is die van de laatste commit op de branch: een jonge
        branch is misschien gewoon nog niet gereleased.
      </p>

      {#if visible.length === 0}
        <p class="muted">Geen branch past bij deze keuze.</p>
      {:else}
        <div class="table-scroll" use:capRows={uncapped ? null : ROW_CAP}>
          <table>
            <thead>
              <tr><th></th><th>Branch</th><th>Waarom</th><th>Gemerged in</th><th>Gearchiveerd in</th><th>Achter</th><th>Laatste commit</th></tr>
            </thead>
            <tbody>
              {#each visible as branch (branch.name)}
                <tr>
                  <td>
                    <input
                      type="checkbox"
                      checked={!!chosen[branch.name]}
                      onchange={(e) => (chosen[branch.name] = e.currentTarget.checked)}
                      aria-label={`${branch.name} verwijderen`}
                    />
                  </td>
                  <td>
                    <span class="mono">{branch.name}</span>
                    {#if branch.kind === 'release'}<span class="pill info">release</span>{/if}
                    {#if !branch.contained}
                      <span class="pill revert" title={`De commits van deze branch zitten niet in ${summary?.main ?? 'main'} of in een omgeving: ze gaan verloren`}>commits gaan verloren</span>
                    {/if}
                    {#if branch.fix_versions.length}<div class="hint">{branch.fix_versions.join(', ')}</div>{/if}
                    {#if branch.kind === 'release' && branch.zips.length}<div class="hint">{plural(branch.zips.length, 'zip')}</div>{/if}
                  </td>
                  <td>
                    {#each branch.reasons as reason (reason)}
                      <span class="pill" class:keep={reason !== 'never_promoted'} class:warn={reason === 'never_promoted'} title={labels[reason].explain}>{labels[reason].label}</span>{' '}
                    {/each}
                  </td>
                  <td>{branch.merged_into.join(', ') || '—'}</td>
                  <td>{branch.kind === 'zip' ? branch.archived_in.join(', ') || '—' : ''}</td>
                  <td>
                    {#if branch.behind !== null}{branch.behind}
                    {:else if branch.kind === 'zip'}<span class="muted" title="Geen ticket met een fix version, of een nummer boven dat van de nieuwste generatie">?</span>{/if}
                  </td>
                  <td class="muted">{commitDate(branch.head.timestamp)} <span class="hint">({days(branch)} d)</span></td>
                </tr>
              {/each}
            </tbody>
          </table>
        </div>
        {#if visible.length > ROW_CAP}
          <p class="hint">
            {uncapped ? `Alle ${visible.length} rijen onder elkaar.` : `${ROW_CAP} rijen tegelijk; scroll in de lijst voor de andere ${visible.length - ROW_CAP}.`}
            <button class="take" onclick={() => (uncapped = !uncapped)}>{uncapped ? `Toon er ${ROW_CAP} en scroll` : 'Toon alles onder elkaar'}</button>
          </p>
        {/if}
      {/if}
    </section>

    <section class="card">
      <h2>Preview en verwijderen</h2>
      <p>
        {plural(selected.length, 'branch', 'branches')} om te verwijderen op origin{losing.length
          ? `, waarvan ${losing.length} met commits die nergens anders zitten`
          : ''}.
      </p>
      <div class="row">
        <button class="primary" onclick={preview} disabled={selected.length === 0 || !!summary?.active_job || !right.ok}>Preview…</button>
        {#if !right.ok && selected.length}<span class="hint">{right.reason}</span>{/if}
      </div>
      <p class="hint">
        Elke branch gaat alleen weg als origin hem nog heeft op de commit die hier getoond werd. Een branch terugzetten kan
        zolang zijn commit bestaat: het resultaat toont het commando per branch.
      </p>
      {#if error}<p class="notice error">{error}</p>{/if}
      {#if previewJob}
        <JobLog
          jobId={previewJob}
          scope="vaultspeed"
          ondone={(job) => {
            planned = outcomeOf(job);
            if (!planned && job.error) error = job.error;
          }}
        />
      {/if}
      {#if planned && !runJob}
        {@const going = stepsWith(planned, 'planned')}
        {@const kept = stepsWith(planned, 'moved', 'gone')}
        {#if kept.length}
          <div class="notice warn">
            {plural(kept.length, 'branch blijft', 'branches blijven')} buiten schot:
            <ul>
              {#each kept as step (step.branch)}<li><span class="mono">{step.branch}</span> — {outcomeLabels[step.outcome]} ({step.detail})</li>{/each}
            </ul>
          </div>
        {/if}
        <div class="row">
          <button class="danger" onclick={() => (confirming = true)} disabled={going.length === 0 || !!summary?.active_job}>
            Verwijder {plural(going.length, 'branch', 'branches')}…
          </button>
        </div>
      {/if}
      {#if runJob}
        <JobLog
          jobId={runJob}
          scope="vaultspeed"
          ondone={(job) => {
            result = outcomeOf(job);
            if (job.error) error = job.error;
            if (result) chosen = {};
            void load();
            void vaultspeed.load();
          }}
        />
      {/if}
      {#if result}
        {@const deleted = stepsWith(result, 'deleted')}
        {@const failed = stepsWith(result, 'failed')}
        {@const kept = stepsWith(result, 'moved', 'gone')}
        {#if deleted.length}
          <div class="notice ok">
            <strong>{plural(deleted.length, 'branch', 'branches')} verwijderd op origin.</strong>
            <details>
              <summary>Terugzetten (zolang de commit bestaat)</summary>
              <pre class="restore">{deleted.map(restore).join('\n')}</pre>
            </details>
          </div>
        {/if}
        {#if failed.length}
          <div class="notice error">
            <strong>{plural(failed.length, 'branch', 'branches')} geweigerd door origin (ze bestaan nog):</strong>
            <ul>
              {#each failed as step (step.branch)}<li><span class="mono">{step.branch}</span> — {step.detail}</li>{/each}
            </ul>
            Een protected branch kan GitLab niet via git laten verwijderen: dat moet in GitLab zelf.
          </div>
        {/if}
        {#if kept.length}
          <p class="notice warn">
            Niet aangeraakt: {kept.map((s) => `${s.branch} (${outcomeLabels[s.outcome]})`).join(', ')}.
          </p>
        {/if}
      {/if}
    </section>
  {/if}
</div>

<ConfirmDialog
  bind:open={confirming}
  title={`${plural(stepsWith(planned, 'planned').length, 'branch', 'branches')} verwijderen op origin?`}
  confirmLabel="Verwijder de branches"
  danger
  blocked={stepsWith(planned, 'planned').some((s) => !s.contained) && !acceptLosses}
  onconfirm={execute}
>
  {#if planned}
    {@const going = stepsWith(planned, 'planned')}
    {@const lost = going.filter((s) => !s.contained)}
    <p>Elke branch gaat alleen weg als origin hem nog heeft op de commit van de preview.</p>
    <ul class="going">
      {#each going as step (step.branch)}
        <li><span class="mono">{step.branch}</span> <code>{step.head.slice(0, 8)}</code></li>
      {/each}
    </ul>
    {#if lost.length}
      <div class="notice error">
        <strong>
          {plural(lost.length, 'branch heeft', 'branches hebben')} commits die niet in {summary?.main ?? 'main'} of in een omgeving zitten:
        </strong>
        <ul>
          {#each lost as step (step.branch)}<li><span class="mono">{step.branch}</span></li>{/each}
        </ul>
        <label class="inline"><input type="checkbox" bind:checked={acceptLosses} /> Ik aanvaard dat deze commits verloren gaan</label>
      </div>
    {/if}
  {/if}
</ConfirmDialog>

<style>
  .reasons {
    list-style: none;
    margin: 0;
    padding: 0;
    display: grid;
    gap: 0.5rem;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 280px), 1fr));
  }
  .reasons li {
    display: grid;
    gap: 0.15rem;
    align-content: start;
  }
  .toolbar {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem 1rem;
    align-items: center;
  }
  .toolbar input[type='search'] {
    flex: 1 1 18rem;
    min-width: 0;
  }
  .days {
    width: 4.5rem;
  }
  .going {
    max-height: 16rem;
    overflow: auto;
  }
  .restore {
    margin: 0.4rem 0 0;
    font-family: var(--mono);
    font-size: 0.8rem;
    white-space: pre;
    overflow-x: auto;
    max-height: 14rem;
  }
  details summary {
    cursor: pointer;
  }
  ul {
    margin: 0.3rem 0;
    padding-left: 1.2rem;
  }
  ul.reasons {
    padding-left: 0;
  }
</style>
