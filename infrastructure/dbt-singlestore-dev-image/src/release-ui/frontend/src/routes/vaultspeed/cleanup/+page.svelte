<script lang="ts">
  import { message, vs } from '$lib/api/client';
  import type { CleanupBranch, CleanupOutcome, CleanupReason, CleanupReport, DeleteStep, DeleteStepOutcome } from '$lib/api/types';
  import type { Job } from '$lib/api/client';
  import { capRows, ROW_CAP } from '$lib/caprows';
  import ConfirmDialog from '$lib/components/ConfirmDialog.svelte';
  import JobLog from '$lib/components/JobLog.svelte';
  import ProblemCard from '$lib/components/ProblemCard.svelte';
  import Stepper from '$lib/components/Stepper.svelte';
  import { cleanupStepLabel } from '$lib/labels';
  import { vaultspeedPath } from '$lib/paths';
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
  // "Never promoted" is the risky reason: it starts off, so those branches only show when asked for.
  let reasons = $state<Record<CleanupReason, boolean>>({
    merged_everywhere: true,
    archived_everywhere: true,
    outdated: true,
    never_promoted: false,
  });
  let kinds = $state({ zip: true, release: true });
  // A branch that is younger may simply not be released yet.
  let minDays = $state(30);
  // The age field is committed on change, so typing is never rewritten under the caret.
  let minDaysText = $state('30');
  let exampleDone = $state<HTMLElement>();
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
      label: 'Overal samengevoegd',
      explain: `De branch staat al in elke omgeving waar hij heen moet: een zip branch in ${report?.environments.join(', ') ?? 'alle omgevingen'}, een release branch in alle omgevingen behalve ${lowest} (die CI zelf voedt).`,
    },
    archived_everywhere: {
      label: 'Overal uitgerold',
      explain: 'De zip van de branch is op elke omgeving uitgerold en gearchiveerd.',
    },
    outdated: {
      label: `${report?.outdated_after ?? 200}+ versies oud`,
      explain: `Het zipnummer ligt ${report?.outdated_after ?? 200} of meer onder dat van de nieuwste generatie${report?.newest ? ` (${report.newest.zip})` : ''}.`,
    },
    never_promoted: {
      label: `Nooit in ${second}`,
      explain: `Riskant: de zip kwam niet verder dan ${lowest} (niemand stuurde hem naar een hogere omgeving), of de release branch staat op geen enkele omgeving. Misschien is hij nooit nodig geweest, maar misschien wacht hij nog op een release. Controleer dit eerst.`,
    },
  });

  const days = (branch: CleanupBranch) => Math.floor((Date.now() / 1000 - branch.head.timestamp) / 86400);
  const matches = $derived(matcher(filter));
  const candidates = $derived((report?.branches ?? []).filter((b) => b.reasons.length > 0));
  const count = (reason: CleanupReason) => candidates.filter((b) => b.reasons.includes(reason)).length;
  // Risky: never promoted, or commits that exist nowhere else. These are never selected by a button, only by their own tick.
  const risky = (b: CleanupBranch) => b.reasons.includes('never_promoted') || !b.contained;
  const rowMatches = (b: CleanupBranch) => matches([b.name, ...b.zips, ...b.fix_versions, ...b.reasons.map((r) => labels[r].label)]);
  const passes = (b: CleanupBranch) =>
    b.reasons.some((r) => reasons[r]) && kinds[b.kind] && days(b) >= (Number(minDays) || 0) && rowMatches(b);
  const visible = $derived(candidates.filter((b) => passes(b)));
  // How many branches each filter keeps out of the list. A branch that two filters hide counts for both: counting only
  // what one filter hides alone would name no way out for it.
  const hiddenBy = $derived({
    reasons: candidates.filter((b) => !b.reasons.some((r) => reasons[r])).length,
    kinds: candidates.filter((b) => !kinds[b.kind]).length,
    age: candidates.filter((b) => days(b) < (Number(minDays) || 0)).length,
    search: candidates.filter((b) => !rowMatches(b)).length,
  });
  const hiddenRisky = $derived(candidates.filter((b) => !b.reasons.some((r) => reasons[r]) && b.reasons.includes('never_promoted')).length);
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

  // Only the safe rows: a risky one needs its own tick.
  const selectable = $derived(visible.filter((b) => !risky(b)));
  const selectAll = () => selectable.forEach((b) => (chosen[b.name] = true));
  const selectNone = () => visible.forEach((b) => (chosen[b.name] = false));
  const riskySelected = $derived(selected.filter(risky));

  function commitDays() {
    const n = Math.max(0, Math.floor(Number(minDaysText)));
    minDays = Number.isFinite(n) ? n : 0;
    minDaysText = String(minDays);
  }
  function showYounger() {
    minDays = 0;
    minDaysText = '0';
  }
  const whyNoExample = $derived(
    summary?.active_job
      ? 'Er loopt al een taak: wacht tot die klaar is.'
      : selected.length === 0
        ? 'Vink eerst minstens één branch aan.'
        : !right.ok
          ? (right.reason ?? 'Je mag deze branches niet verwijderen.')
          : '',
  );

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

  const restore = (step: DeleteStep) => `git push origin ${step.head}:refs/heads/${step.branch}`;
</script>

<div class="page">
  <Stepper {...vaultspeedPath('cleanup', hub.status)} />
  <div class="spread">
    <div>
      <h1>Opruimen</h1>
      <p class="muted">
        Hier verwijder je zip branches en release branches die hun werk gedaan hebben, zodat de repository overzichtelijk blijft. Je
        vinkt zelf aan wat weg mag: er staat niets aangevinkt tot jij dat doet. <code>{summary?.main ?? 'main'}</code> en de
        omgevingen kunnen hier nooit weg, en niets verdwijnt zonder voorbeeld.
      </p>
      <p class="hint">
        Een zip branch (<code>{summary?.zip_prefix ?? 'release/'}…</code>) maakt VaultSpeed zelf aan per generatie. Een release branch
        (<code>{summary?.release_prefix ?? 'feature/'}…</code>: bij VaultSpeed heet de release branch zo) stel je samen op de pagina
        "Release samenstellen".
      </p>
    </div>
    {#if cloned}
      <button onclick={load} disabled={loading}>{loading ? 'Bezig…' : 'Opnieuw lezen'}</button>
    {/if}
  </div>

  {#if !cloned}
    <p class="notice warn">Haal eerst de werkkopie van de repository op, op de <a href="/vaultspeed#werkkopie">VaultSpeed-pagina</a>.</p>
  {:else if !report}
    {#if error}<ProblemCard message={error} actions={{ sync: () => void vs.sync().then(load) }} />{:else}<p class="muted">De branches worden gelezen…</p>{/if}
  {:else}
    <section class="card">
      <div class="spread">
        <h2>Wat mag weg</h2>
        <span class="muted">
          {plural(candidates.length, 'branch', 'branches')} met een reden om weg te mogen, op {report.branches.length} zip en release branches op GitLab
        </span>
      </div>

      <ul class="reasons">
        {#each REASONS as reason (reason)}
          <li class:risky={reason === 'never_promoted'}>
            <label class="inline">
              <input type="checkbox" bind:checked={reasons[reason]} />
              <strong>{labels[reason].label}</strong>
              <span class="pill" class:warn={reason === 'never_promoted'}>{count(reason)}</span>
            </label>
            <span class="hint">{labels[reason].explain}</span>
          </li>
        {/each}
      </ul>

      {#if report.newest}
        <details class="explain">
          <summary>Wat is de nieuwste generatie?</summary>
          <p>
            Dat is <code>{report.newest.zip}</code>, het hoogste zipnummer bij de hoogste fix version
            (<code>{report.newest.fix_version}</code>). Een hoger nummer zonder ticket (een zip met de hand gemaakt) of voor een
            oudere fix version telt niet als nieuwste, en krijgt dus ook geen "versies achter".
          </p>
        </details>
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
          aria-label="Zoek in de branches"
        />
        <label class="inline"><input type="checkbox" bind:checked={kinds.zip} /> Zip branches</label>
        <label class="inline"><input type="checkbox" bind:checked={kinds.release} /> Release branches</label>
        <label class="inline">
          Laatste wijziging ouder dan
          <input
            type="text"
            inputmode="numeric"
            class="days"
            value={minDaysText}
            oninput={(e) => (minDaysText = e.currentTarget.value)}
            onchange={commitDays}
            onblur={commitDays}
            onfocus={(e) => e.currentTarget.select()}
            aria-label="Minimale leeftijd in dagen"
          /> dagen
        </label>
        <span class="row">
          <button class="small ghost" onclick={selectAll} disabled={selectable.length === 0}>Alle veilige selecteren</button>
          <button class="small ghost" onclick={selectNone} disabled={visible.length === 0}>Niets selecteren</button>
        </span>
      </div>
      <p class="hint">
        De knop "Alle veilige selecteren" slaat riskante branches over (zie "Nooit in {second}" en "commits gaan verloren"): die vink je zelf aan.
        De leeftijd is die van de laatste wijziging op de branch: een jonge branch is misschien gewoon nog niet in een release gebruikt.
      </p>
      <p class="hint" role="status">
        <strong>{selected.length}</strong> aangevinkt{hiddenSelected ? `, waarvan ${hiddenSelected} nu niet getoond` : ''}
        · {visible.length} van {candidates.length} getoond
      </p>

      {#if visible.length < candidates.length}
        <div class="notice warn" role="status">
          <strong>{plural(candidates.length - visible.length, 'branch', 'branches')} met een reden zijn verborgen door je keuze.</strong>
          <ul class="outs">
            {#if hiddenBy.reasons}
              <li>
                {plural(hiddenBy.reasons, 'branch', 'branches')} verborgen omdat hun reden niet aangevinkt staat{hiddenRisky ? ` (${hiddenRisky} riskant: "Nooit in ${second}")` : ''}.
                {#if hiddenRisky}<button class="small ghost" onclick={() => (reasons.never_promoted = true)}>Toon ook "Nooit in {second}" ({hiddenRisky})</button>{/if}
              </li>
            {/if}
            {#if hiddenBy.age}
              <li>
                {plural(hiddenBy.age, 'branch', 'branches')} verborgen omdat de laatste wijziging jonger is dan {minDays} dagen.
                <button class="small ghost" onclick={showYounger}>Toon ook branches jonger dan {minDays} dagen ({hiddenBy.age})</button>
              </li>
            {/if}
            {#if hiddenBy.kinds}
              <li>
                {plural(hiddenBy.kinds, 'branch', 'branches')} verborgen door de keuze zip of release branches.
                <button class="small ghost" onclick={() => (kinds = { zip: true, release: true })}>Toon beide soorten ({hiddenBy.kinds})</button>
              </li>
            {/if}
            {#if hiddenBy.search}
              <li>
                {plural(hiddenBy.search, 'branch', 'branches')} verborgen door je zoekterm.
                <button class="small ghost" onclick={() => (filter = '')}>Wis de zoekterm ({hiddenBy.search})</button>
              </li>
            {/if}
          </ul>
        </div>
      {/if}

      <details class="explain">
        <summary>Hoe lees ik deze tabel?</summary>
        <ul class="legend">
          <li><strong>Branch</strong>: de naam. "release" betekent een release branch, de rest zijn zip branches. De fix version en het aantal zips staan eronder.</li>
          <li><span class="pill revert">commits gaan verloren</span> de wijzigingen op deze branch staan nergens anders (niet in {summary?.main ?? 'main'} of op een omgeving). Verwijderen maakt ze onvindbaar voor wie de branch niet terugzet.</li>
          <li><strong>Waarom</strong>: de reden(en) waarom de branch weg mag. Groen is gewoon; <span class="pill warn">Nooit in {second}</span> is riskant.</li>
          <li><strong>Samengevoegd in</strong>: de omgevingen waar de branch al in zit.</li>
          <li><strong>Uitgerold in</strong>: de omgevingen waar de zip is uitgerold en gearchiveerd (enkel voor zip branches).</li>
          <li><strong>Versies achter</strong>: hoeveel generaties de zip achter de nieuwste ligt. Een vraagteken betekent dat dat niet te bepalen is: geen ticket met een fix version, of een nummer boven dat van de nieuwste generatie.</li>
          <li><strong>Laatste wijziging</strong>: de datum van de laatste commit op de branch en hoeveel dagen geleden dat was.</li>
        </ul>
      </details>

      {#if visible.length === 0}
        <p class="muted">Geen branch past bij deze keuze{candidates.length ? `: ${candidates.length} verborgen, zie hierboven hoe je ze toont.` : '.'}</p>
      {:else}
        <div class="table-scroll" use:capRows={uncapped ? null : ROW_CAP}>
          <table>
            <thead>
              <tr><th><span class="sr-only">Verwijderen</span></th><th>Branch</th><th>Waarom</th><th>Samengevoegd in</th><th>Uitgerold in</th><th>Versies achter</th><th>Laatste wijziging</th></tr>
            </thead>
            <tbody>
              {#each visible as branch (branch.name)}
                <tr class:risky-row={risky(branch)}>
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
                      <span class="pill revert" title={`De wijzigingen van deze branch staan niet in ${summary?.main ?? 'main'} of op een omgeving: ze gaan verloren`}>commits gaan verloren</span>
                    {/if}
                    {#if branch.fix_versions.length}<div class="hint">{branch.fix_versions.join(', ')}</div>{/if}
                    {#if branch.kind === 'release' && branch.zips.length}<div class="hint">{plural(branch.zips.length, 'zip')}</div>{/if}
                  </td>
                  <td>
                    {#each branch.reasons as reason (reason)}
                      <span class="pill" class:keep={reason !== 'never_promoted'} class:warn={reason === 'never_promoted'} title={labels[reason].explain}>{labels[reason].label}{reason === 'never_promoted' ? ' (riskant)' : ''}</span>{' '}
                    {/each}
                  </td>
                  <td>{branch.merged_into.join(', ') || '—'}</td>
                  <td>{branch.kind === 'zip' ? branch.archived_in.join(', ') || '—' : ''}</td>
                  <td>
                    {#if branch.behind !== null}{branch.behind}
                    {:else if branch.kind === 'zip'}<span class="muted" title="Niet te bepalen: geen ticket met een fix version, of een nummer boven dat van de nieuwste generatie">?</span>{/if}
                  </td>
                  <td class="muted">{commitDate(branch.head.timestamp)} <span class="hint">({days(branch)} dagen geleden)</span></td>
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
      <h2>Voorbeeld en verwijderen</h2>
      <p>
        {plural(selected.length, 'branch', 'branches')} aangevinkt om te verwijderen op GitLab{losing.length
          ? `, waarvan ${losing.length} met wijzigingen die nergens anders staan`
          : ''}.
      </p>
      {#if riskySelected.length}
        <p class="notice warn">
          {plural(riskySelected.length, 'aangevinkte branch is', 'aangevinkte branches zijn')} riskant ("Nooit in {second}" of met wijzigingen die nergens anders staan):
          {riskySelected.map((b) => b.name).join(', ')}. Controleer ze voor je verdergaat.
        </p>
      {/if}
      <div class="row">
        <button class="primary" onclick={preview} disabled={!!whyNoExample}>Voorbeeld…</button>
        {#if whyNoExample}<span class="hint">{whyNoExample}</span>{/if}
      </div>
      <p class="hint">
        Elke branch gaat alleen weg als hij op GitLab nog zo staat als hier getoond. Een verwijderde branch kan een ontwikkelaar
        terugzetten zolang de wijzigingen nog bestaan.
      </p>
      {#if error}
        <ProblemCard message={error} actions={{ preview: whyNoExample ? undefined : preview, sync: () => void vs.sync().then(load) }} />
      {/if}
      {#if previewJob}
        <JobLog
          jobId={previewJob}
          scope="vaultspeed"
          example
          ondone={(job) => {
            planned = outcomeOf(job);
            if (!planned && job.error) error = job.error;
            if (planned && stepsWith(planned, 'planned').length) {
              confirming = true;
              queueMicrotask(() => exampleDone?.scrollIntoView({ block: 'center' }));
            }
          }}
        />
      {/if}
      {#if planned && !runJob}
        {@const going = stepsWith(planned, 'planned')}
        {@const kept = stepsWith(planned, 'moved', 'gone')}
        <div class="notice ok" bind:this={exampleDone} role="status">
          <strong>Het voorbeeld is klaar: er is nog niets gewijzigd.</strong>
          <p>
            {#if going.length}
              Dit voorbeeld zou {plural(going.length, 'branch', 'branches')} verwijderen: {going.map((s) => s.branch).join(', ')}.
            {:else}
              Dit voorbeeld zou niets verwijderen.
            {/if}
          </p>
        </div>
        {#if kept.length}
          <div class="notice warn">
            {plural(kept.length, 'branch blijft', 'branches blijven')} buiten schot:
            <ul>
              {#each kept as step (step.branch)}<li><span class="mono">{step.branch}</span>: {cleanupStepLabel[step.outcome]}</li>{/each}
            </ul>
            <details class="tech"><summary>Melding</summary><ul>{#each kept as step (step.branch)}<li>{step.detail}</li>{/each}</ul></details>
          </div>
        {/if}
        <div class="row">
          <button class="danger" onclick={() => (confirming = true)} disabled={going.length === 0 || !!summary?.active_job}>
            {plural(going.length, 'branch', 'branches')} verwijderen…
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
          <div class="notice ok" role="status">
            <strong>{plural(deleted.length, 'branch', 'branches')} verwijderd op GitLab: {deleted.map((s) => s.branch).join(', ')}.</strong>
            <p>
              Een verwijderde branch kan een ontwikkelaar terugzetten, zolang de wijzigingen nog bekend zijn. Geef hen deze namen.
            </p>
            <details class="tech">
              <summary>Technische details</summary>
              <p>Terugzetten, per branch:</p>
              <pre class="restore">{deleted.map(restore).join('\n')}</pre>
            </details>
          </div>
        {/if}
        {#if failed.length}
          <div class="notice error">
            <strong>{plural(failed.length, 'branch', 'branches')} geweigerd door GitLab (ze bestaan nog):</strong>
            <ul>
              {#each failed as step (step.branch)}<li><span class="mono">{step.branch}</span></li>{/each}
            </ul>
            <p>Een beschermde branch kan GitLab niet via git laten verwijderen: dat moet in GitLab zelf, of door een ontwikkelaar.</p>
            <details class="tech"><summary>Melding</summary><ul>{#each failed as step (step.branch)}<li>{step.detail}</li>{/each}</ul></details>
          </div>
        {/if}
        {#if kept.length}
          <p class="notice warn">
            Niet aangeraakt: {kept.map((s) => `${s.branch} (${cleanupStepLabel[s.outcome]})`).join(', ')}.
          </p>
        {/if}
      {/if}
    </section>
  {/if}
</div>

<ConfirmDialog
  bind:open={confirming}
  title={`${plural(stepsWith(planned, 'planned').length, 'branch', 'branches')} verwijderen op GitLab?`}
  confirmLabel="Verwijder de branches"
  danger
  blocked={stepsWith(planned, 'planned').some((s) => !s.contained) && !acceptLosses}
  onconfirm={execute}
>
  {#if planned}
    {@const going = stepsWith(planned, 'planned')}
    {@const lost = going.filter((s) => !s.contained)}
    <p>
      Deze branches verdwijnen van GitLab. Elke branch gaat alleen weg als hij daar nog zo staat als in het voorbeeld. Een ontwikkelaar kan
      een verwijderde branch terugzetten zolang de wijzigingen nog bekend zijn.
    </p>
    <ul class="going">
      {#each going as step (step.branch)}
        <li><span class="mono">{step.branch}</span></li>
      {/each}
    </ul>
    {#if lost.length}
      <div class="notice error">
        <strong>
          {plural(lost.length, 'branch heeft', 'branches hebben')} wijzigingen die niet in {summary?.main ?? 'main'} of op een omgeving staan:
        </strong>
        <ul>
          {#each lost as step (step.branch)}<li><span class="mono">{step.branch}</span></li>{/each}
        </ul>
        <label class="inline"><input type="checkbox" bind:checked={acceptLosses} /> Ik aanvaard dat deze wijzigingen verloren gaan</label>
      </div>
    {/if}
    <details class="tech">
      <summary>Technische details</summary>
      <ul>{#each going as step (step.branch)}<li><code>{step.branch}</code> op <code>{step.head.slice(0, 8)}</code></li>{/each}</ul>
    </details>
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
  .reasons li.risky {
    border-left: 3px solid var(--warn);
    padding-left: 0.6rem;
  }
  .risky-row td:first-child {
    box-shadow: inset 3px 0 0 var(--warn);
  }
  .outs {
    list-style: none;
    padding-left: 0;
  }
  .legend {
    font-size: 0.85rem;
    color: var(--muted);
    display: grid;
    gap: 0.3rem;
  }
  .explain summary {
    color: var(--link);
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
