<script lang="ts">
  import { message, vs } from '$lib/api/client';
  import type { CommitOutcome, CommitRef, ResetOutcome } from '$lib/api/types';
  import type { Job } from '$lib/api/client';
  import ChangesView from '$lib/components/ChangesView.svelte';
  import CodeEditor from '$lib/components/CodeEditor.svelte';
  import ConfirmDialog from '$lib/components/ConfirmDialog.svelte';
  import JobLog from '$lib/components/JobLog.svelte';
  import ProblemCard from '$lib/components/ProblemCard.svelte';
  import Stepper from '$lib/components/Stepper.svelte';
  import Tabs from '$lib/components/Tabs.svelte';
  import { vaultspeedPath } from '$lib/paths';
  import { commitDate, plural } from '$lib/format';
  import { hub } from '$lib/status.svelte';
  import { may, vaultspeed } from '$lib/vaultspeed.svelte';

  const summary = $derived(hub.status?.vaultspeed ?? null);
  const status = $derived(vaultspeed.status);

  let branch = $state('');
  let tab = $state('fix');
  let fixNotice = $state<HTMLElement>();
  let resetNotice = $state<HTMLElement>();

  // Direct fix: one file, edited or deleted.
  let path = $state('');
  let loaded = $state<{ path: string; content: string | null; head: string } | null>(null);
  let content = $state('');
  let deleting = $state(false);
  let commitMessage = $state('');
  let fixPreview = $state<string | null>(null);
  let fixRun = $state<string | null>(null);
  let fixPlanned = $state<CommitOutcome | null>(null);
  let fixDone = $state<CommitOutcome | null>(null);
  let confirmFix = $state(false);

  // Reset: an earlier commit of the branch's own history.
  let history = $state<CommitRef[]>([]);
  let target = $state('');
  let resetPreview = $state<string | null>(null);
  let resetRun = $state<string | null>(null);
  let resetPlanned = $state<ResetOutcome | null>(null);
  let resetDone = $state<ResetOutcome | null>(null);
  let confirmReset = $state(false);
  let acceptLosses = $state(false);

  let error = $state<string | null>(null);

  $effect(() => {
    if (summary?.repo.cloned && !status) void vaultspeed.load();
  });

  const branches = $derived(
    summary && status ? [summary.main, ...status.environments.map((e) => e.name), ...status.releases.map((r) => r.branch)] : [],
  );
  const isMain = $derived(!!summary && branch === summary.main);
  const pushRight = $derived(may(hub.status?.auth, hub.status?.user, branch || 'x', 'push'));
  const forceRight = $derived(may(hub.status?.auth, hub.status?.user, branch || 'x', 'force'));
  const mergeLike = $derived(/^\s*(Merge branch|Auto-merge)/.test(commitMessage));
  const whyNoFixExample = $derived(
    summary?.active_job
      ? 'Er loopt al een taak: wacht tot die klaar is.'
      : !pushRight.ok
        ? (pushRight.reason ?? 'Je mag deze branch niet wijzigen.')
        : !commitMessage.trim()
          ? 'Schrijf eerst een omschrijving van de wijziging.'
          : mergeLike
            ? 'De omschrijving lijkt op een samenvoeging: schrijf wat je gewijzigd hebt.'
            : !deleting && loaded && loaded.content !== null && content === loaded.content
              ? 'Je hebt het bestand nog niet gewijzigd.'
              : '',
  );
  const whyNoResetExample = $derived(
    summary?.active_job
      ? 'Er loopt al een taak: wacht tot die klaar is.'
      : !forceRight.ok
        ? (forceRight.reason ?? 'Je mag deze branch niet overschrijven.')
        : !target
          ? 'Kies eerst de toestand waarnaar je terugzet.'
          : '',
  );

  $effect(() => {
    const b = branch;
    history = [];
    target = '';
    loaded = null;
    resetPlanned = null;
    fixPlanned = null;
    if (!b) return;
    vs.history(b, 40)
      .then((h) => (history = h))
      .catch((e) => (error = message(e)));
  });

  async function load() {
    error = null;
    try {
      const file = await vs.file(branch, path.trim());
      loaded = { path: file.path, content: file.content, head: file.head };
      content = file.content ?? '';
      deleting = false;
    } catch (e) {
      error = message(e);
    }
  }

  const edits = () => [{ path: loaded?.path ?? path.trim(), ...(deleting ? {} : { content }) }];
  const commitOf = (job: Job) => (job.result?.type === 'vs_commit' ? job.result.outcome : null);
  const resetOf = (job: Job) => (job.result?.type === 'vs_reset' ? job.result.outcome : null);

  async function previewFix() {
    error = null;
    fixPlanned = null;
    fixDone = null;
    try {
      fixPreview = (
        await vs.commit({ request: { branch, edits: edits(), message: commitMessage }, dry_run: true })
      ).id;
    } catch (e) {
      error = message(e);
    }
  }

  async function executeFix() {
    confirmFix = false;
    try {
      fixRun = (
        await vs.commit({ request: { branch, edits: edits(), message: commitMessage }, expect: fixPlanned?.origin_head ?? undefined })
      ).id;
    } catch (e) {
      error = message(e);
    }
  }

  async function previewReset() {
    error = null;
    resetPlanned = null;
    resetDone = null;
    acceptLosses = false;
    try {
      resetPreview = (await vs.reset({ request: { branch, target, accept_losses: false }, dry_run: true })).id;
    } catch (e) {
      error = message(e);
    }
  }

  async function executeReset() {
    confirmReset = false;
    try {
      resetRun = (
        await vs.reset({ request: { branch, target, accept_losses: acceptLosses }, expect: resetPlanned?.origin_head ?? undefined })
      ).id;
    } catch (e) {
      error = message(e);
    }
  }
</script>

<div class="page">
  <Stepper {...vaultspeedPath('branches', hub.status)} />
  <div>
    <h1>Een branch herstellen (voor ontwikkelaars)</h1>
    <p class="notice warn" role="note">
      <strong>Deze pagina is voor ontwikkelaars:</strong> ze wijzigt een omgeving rechtstreeks, buiten een release om. Twijfel je:
      doe hier niets en vraag het aan een ontwikkelaar.
    </p>
    <p class="muted">
      Je kan één bestand rechtstreeks aanpassen op een omgeving, een release branch of <code>{summary?.main ?? 'main'}</code> (het
      neutrale skelet: nooit uitrolgegevens), of een branch terugzetten naar een eerdere toestand van zichzelf. Zip branches
      (<code>{summary?.zip_prefix ?? 'release/'}…</code>) zijn van VaultSpeed en worden nooit gewijzigd. Een release branch heet hier
      <code>{summary?.release_prefix ?? 'feature/'}…</code>: bij VaultSpeed heet de release branch zo.
    </p>
  </div>

  {#if !summary?.repo.cloned}
    <p class="notice warn">Haal eerst de werkkopie van de repository op, op de <a href="/vaultspeed#werkkopie">VaultSpeed-pagina</a>.</p>
  {:else if status}
    <section class="card form">
      <label>
        Welke branch wil je wijzigen?
        <select bind:value={branch}>
          <option value="" disabled>Kies een branch</option>
          {#each branches as b (b)}<option value={b}>{b}</option>{/each}
        </select>
      </label>
      <Tabs
        tabs={[
          { id: 'fix', label: 'Eén bestand aanpassen' },
          { id: 'reset', label: 'Branch terugzetten' },
        ]}
        bind:active={tab}
        label="Wat wil je doen"
      />
      {#if !branch}<p class="hint">Kies eerst een branch: daarna kan je een van de twee dingen doen.</p>{/if}
    </section>

    {#if error}
      <ProblemCard message={error} actions={{ sync: () => void vs.sync().then(() => vaultspeed.load()) }} />
    {/if}

    {#if branch && tab === 'fix'}
      <div class="card form" id="panel-fix" role="tabpanel" aria-labelledby="tab-fix">
        <h2>Eén bestand aanpassen op <code>{branch}</code></h2>
        <p>
          Je past één bestand aan (of verwijdert het) rechtstreeks op <code>{branch}</code> op GitLab, zonder release. Wat er nu
          in dat bestand staat, wordt overschreven door jouw versie.
        </p>
        {#if isMain}
          <p class="notice warn">{branch} is het neutrale skelet: bestanden met uitrolgegevens (staging, deployed, airflow, ledger, logs) worden geweigerd. CI voegt het samen in elke omgeving.</p>
        {:else}
          <p class="hint">Een rechtstreekse aanpassing rolt niets uit: CI rolt enkel uit bij het samenvoegen van een release.</p>
        {/if}
        {#if !pushRight.ok}<p class="notice warn">{pushRight.reason}</p>{/if}
        <div class="row">
          <input bind:value={path} placeholder="bv. vaultspeed/staging/manual_changes/DDL/QUERY_MODIFICATIONS.json" class="mono grow" aria-label="Pad van het bestand" />
          <button onclick={load} disabled={!path.trim()}>Openen</button>
        </div>
        {#if loaded}
          <p class="muted">
            {loaded.content === null ? 'Dit bestand bestaat nog niet: je maakt het nieuw.' : 'Dit is het bestand zoals het nu op GitLab staat.'}
            {#if loaded.content !== null}
              <label class="inline"><input type="checkbox" bind:checked={deleting} /> Verwijder het bestand</label>
            {/if}
          </p>
          {#if !deleting}
            <CodeEditor bind:value={content} language={loaded.path.endsWith('.sql') ? 'sql' : 'text'} label={`Inhoud van ${loaded.path}`} />
          {/if}
          <label>
            Omschrijving van de wijziging
            <input bind:value={commitMessage} placeholder="bv. Regex aangepast voor sources met '_' in de naam" aria-invalid={mergeLike} />
            {#if mergeLike}<span class="hint">Een omschrijving die op een samenvoeging lijkt, zou CI laten uitrollen: schrijf wat je gewijzigd hebt.</span>{/if}
          </label>
          <div class="row">
            <button
              class="primary"
              onclick={previewFix}
              disabled={!!whyNoFixExample}
            >Voorbeeld…</button>
            {#if whyNoFixExample}<span class="hint">{whyNoFixExample}</span>{/if}
          </div>
        {/if}
        {#if fixPreview}
          <JobLog
            jobId={fixPreview}
            scope="vaultspeed"
            example
            ondone={(job) => {
              fixPlanned = commitOf(job);
              if (fixPlanned && !fixPlanned.commit) error = 'Er verandert niets: het bestand is al zo.';
              else if (job.error) error = job.error;
              if (fixPlanned?.commit) {
                confirmFix = true;
                queueMicrotask(() => fixNotice?.scrollIntoView({ block: 'center' }));
              }
            }}
          />
        {/if}
        {#if fixPlanned?.commit && !fixDone}
          <div class="notice ok" bind:this={fixNotice} role="status">
            <strong>Het voorbeeld is klaar: er is nog niets gewijzigd.</strong>
            <p>Volgende stap: de aanpassing naar GitLab sturen, rechtstreeks op <code>{branch}</code>.</p>
            <div class="row">
              <button class="primary" onclick={() => (confirmFix = true)} disabled={!!summary.active_job}>Aanpassing naar GitLab sturen…</button>
            </div>
          </div>
          <ChangesView scope="vaultspeed" from={fixPlanned.origin_head} to={fixPlanned.commit} title="Wat er verandert" />
        {/if}
        {#if fixRun}
          <JobLog
            jobId={fixRun}
            scope="vaultspeed"
            ondone={(job) => {
              fixDone = commitOf(job);
              if (job.error) error = job.error;
              void vaultspeed.load();
            }}
          />
        {/if}
        {#if fixDone?.pushed}<p class="notice ok" role="status">{fixDone.branch} is aangepast op GitLab ({fixDone.files.join(', ')}).</p>{/if}
      </div>
    {/if}

    {#if branch && tab === 'reset'}
      <div class="card form" id="panel-reset" role="tabpanel" aria-labelledby="tab-reset">
        <h2><code>{branch}</code> terugzetten</h2>
        <p>
          Je zet <code>{branch}</code> op GitLab terug naar een eerdere toestand. Alles wat daarna op de branch kwam, verdwijnt van
          de branch; je ziet eerst precies wat. Dit overschrijft wat er nu op GitLab staat.
        </p>
        {#if !forceRight.ok}<p class="notice warn">{forceRight.reason}</p>{/if}
        <p class="hint">Kies hieronder de toestand waarnaar de branch teruggaat.</p>
        <div class="table-scroll">
          <table>
            <thead><tr><th><span class="sr-only">Kies</span></th><th>Toestand</th><th>Omschrijving</th><th>Auteur</th><th>Wanneer</th></tr></thead>
            <tbody>
              {#each history as commit, i (commit.hash)}
                <tr>
                  <td>
                    {#if i > 0}<input type="radio" bind:group={target} value={commit.hash} aria-label={`Terugzetten naar ${commit.subject}`} />{:else}<span class="pill">nu</span>{/if}
                  </td>
                  <td class="mono">{commit.short}</td>
                  <td>{commit.subject}</td>
                  <td class="muted">{commit.author}</td>
                  <td class="muted">{commitDate(commit.timestamp)}</td>
                </tr>
              {/each}
            </tbody>
          </table>
        </div>
        <div class="row">
          <button class="primary danger" onclick={previewReset} disabled={!!whyNoResetExample}>Voorbeeld van het terugzetten…</button>
          {#if whyNoResetExample}<span class="hint">{whyNoResetExample}</span>{/if}
        </div>
        {#if resetPreview}
          <JobLog
            jobId={resetPreview}
            scope="vaultspeed"
            example
            ondone={(job) => {
              resetPlanned = resetOf(job);
              if (!resetPlanned && job.error) error = job.error;
              if (resetPlanned) {
                confirmReset = true;
                queueMicrotask(() => resetNotice?.scrollIntoView({ block: 'center' }));
              }
            }}
          />
        {/if}
        {#if resetPlanned && !resetDone}
          <ChangesView
            scope="vaultspeed"
            from={resetPlanned.origin_head}
            to={resetPlanned.target.hash}
            title={`Wat verdwijnt van ${resetPlanned.branch}`}
            intro={`${resetPlanned.branch} nu vergeleken met de gekozen toestand: de wijzigingen van ${plural(resetPlanned.losses.length, 'verdwijnende wijziging', 'verdwijnende wijzigingen')}, omgekeerd.`}
          />
          {#if resetPlanned.triggers_deploy}
            <p class="notice warn">Let op: de gekozen toestand van <code>{resetPlanned.branch}</code> is een samenvoeging. CI rolt die daarna opnieuw uit.</p>
          {/if}
          <div class="notice ok" bind:this={resetNotice} role="status">
            <strong>Het voorbeeld is klaar: er is nog niets gewijzigd.</strong>
            <p>
              Volgende stap: <code>{resetPlanned.branch}</code> terugzetten. {plural(resetPlanned.losses.length, 'wijziging', 'wijzigingen')} verdwijnen van de branch.
            </p>
            <div class="row">
              <button class="primary danger" onclick={() => (confirmReset = true)} disabled={!!summary.active_job}>Branch terugzetten…</button>
            </div>
          </div>
        {/if}
        {#if resetRun}
          <JobLog
            jobId={resetRun}
            scope="vaultspeed"
            ondone={(job) => {
              resetDone = resetOf(job);
              if (job.error) error = job.error;
              void vaultspeed.load();
            }}
          />
        {/if}
        {#if resetDone?.pushed}<p class="notice ok" role="status">{resetDone.branch} staat terug op de toestand "{resetDone.target.subject}".</p>{/if}
      </div>
    {/if}
  {:else}
    <p class="muted">{vaultspeed.error ?? 'De branches worden gelezen…'}</p>
  {/if}
</div>

<ConfirmDialog bind:open={confirmFix} title={`Een bestand aanpassen op ${branch}?`} confirmLabel="Aanpassing naar GitLab sturen" onconfirm={executeFix}>
  {#if fixPlanned}
    <p>
      "{commitMessage}" wijzigt {fixPlanned.files.join(', ')} rechtstreeks op <code>{branch}</code> op GitLab. Het gebeurt alleen als
      de branch daar nog zo staat als in het voorbeeld.
    </p>
    <details class="tech"><summary>Technische details</summary><p>Vertrekpunt: <code>{fixPlanned.origin_head.slice(0, 8)}</code> (lease).</p></details>
  {/if}
</ConfirmDialog>

<ConfirmDialog
  bind:open={confirmReset}
  title={`${branch} terugzetten?`}
  confirmLabel="Branch terugzetten"
  danger
  blocked={!acceptLosses}
  onconfirm={executeReset}
>
  {#if resetPlanned}
    <p>
      <code>{branch}</code> gaat op GitLab terug naar "{resetPlanned.target.subject}". Dit overschrijft wat er nu op GitLab staat.
    </p>
    <div class="notice error">
      <strong>{plural(resetPlanned.losses.length, 'wijziging', 'wijzigingen')} verdwijnen van de branch:</strong>
      <ul>
        {#each resetPlanned.losses as lost (lost.hash)}<li>{lost.subject} <span class="muted">({lost.author})</span></li>{/each}
      </ul>
      <label class="inline"><input type="checkbox" bind:checked={acceptLosses} /> Ik aanvaard dat deze wijzigingen verdwijnen</label>
    </div>
    <p class="muted">De uitrolgegevens die deze wijzigingen vastlegden (archief, ledger) verdwijnen mee; de database wordt niet gewijzigd.</p>
    {#if resetPlanned.triggers_deploy}
      <p class="notice warn">Let op: de gekozen toestand van <code>{resetPlanned.branch}</code> is een samenvoeging. CI rolt die daarna opnieuw uit.</p>
    {/if}
    <details class="tech">
      <summary>Technische details</summary>
      <p>Doel: <code>{resetPlanned.target.short}</code>; huidige stand op GitLab <code>{resetPlanned.origin_head.slice(0, 8)}</code> (lease, force push).</p>
      <ul>{#each resetPlanned.losses as lost (lost.hash)}<li><code>{lost.short}</code> {lost.subject}</li>{/each}</ul>
    </details>
  {/if}
</ConfirmDialog>

<style>
  .form {
    display: grid;
    gap: 0.6rem;
  }
  .grow {
    flex: 1;
    min-width: 280px;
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
