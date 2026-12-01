<script lang="ts">
  import { message, vs } from '$lib/api/client';
  import type { CommitOutcome, CommitRef, ResetOutcome } from '$lib/api/types';
  import type { Job } from '$lib/api/client';
  import ChangesView from '$lib/components/ChangesView.svelte';
  import CodeEditor from '$lib/components/CodeEditor.svelte';
  import ConfirmDialog from '$lib/components/ConfirmDialog.svelte';
  import JobLog from '$lib/components/JobLog.svelte';
  import { commitDate, plural } from '$lib/format';
  import { hub } from '$lib/status.svelte';
  import { may, vaultspeed } from '$lib/vaultspeed.svelte';

  const summary = $derived(hub.status?.vaultspeed ?? null);
  const status = $derived(vaultspeed.status);

  let branch = $state('');
  let tab = $state<'fix' | 'reset'>('fix');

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
  <div>
    <h1>Branch herstellen of resetten</h1>
    <p class="muted">
      Een direct fix commit één bestand op een omgeving, een release branch of <code>{summary?.main ?? 'main'}</code> (het
      skelet: nooit deploy state). Een reset zet een branch terug naar een eerdere commit van zichzelf (een force push). Zip
      branches zijn van VaultSpeed en worden nooit gewijzigd.
    </p>
  </div>

  {#if !summary?.repo.cloned}
    <p class="notice warn">Clone eerst de framework repository, op de <a href="/vaultspeed">VaultSpeed hub</a>.</p>
  {:else if status}
    <section class="card form">
      <label>
        Branch
        <select bind:value={branch}>
          <option value="" disabled>Kies een branch</option>
          {#each branches as b (b)}<option value={b}>{b}</option>{/each}
        </select>
      </label>
      <div class="row" role="tablist">
        <button role="tab" class:selected={tab === 'fix'} aria-selected={tab === 'fix'} onclick={() => (tab = 'fix')}>Direct fix</button>
        <button role="tab" class:selected={tab === 'reset'} aria-selected={tab === 'reset'} onclick={() => (tab = 'reset')}>Reset</button>
      </div>
    </section>

    {#if error}<p class="notice error">{error}</p>{/if}

    {#if branch && tab === 'fix'}
      <section class="card form">
        <h2>Direct fix op <code>{branch}</code></h2>
        {#if isMain}
          <p class="notice warn">{branch} is het skelet: state paths (staging, deployed, airflow, ledger, logs) worden geweigerd. CI merget het in elke omgeving.</p>
        {:else}
          <p class="hint">Een direct fix deployt niet: CI deployt enkel bij merges.</p>
        {/if}
        {#if !pushRight.ok}<p class="notice warn">{pushRight.reason}</p>{/if}
        <div class="row">
          <input bind:value={path} placeholder="vaultspeed/staging/manual_changes/DDL/QUERY_MODIFICATIONS.json" class="mono grow" aria-label="Bestandspad" />
          <button onclick={load} disabled={!path.trim()}>Openen</button>
        </div>
        {#if loaded}
          <p class="muted">
            {loaded.content === null ? 'Nieuw bestand' : 'Zoals origin het heeft'} op <code>{loaded.head.slice(0, 8)}</code>.
            {#if loaded.content !== null}
              <label class="inline"><input type="checkbox" bind:checked={deleting} /> Verwijder het bestand</label>
            {/if}
          </p>
          {#if !deleting}
            <CodeEditor bind:value={content} language={loaded.path.endsWith('.sql') ? 'sql' : 'text'} label={`Inhoud van ${loaded.path}`} />
          {/if}
          <label>
            Commit message
            <input bind:value={commitMessage} placeholder="Regex aangepast voor sources met '_' in de naam" aria-invalid={mergeLike} />
            {#if mergeLike}<span class="hint">Een bericht dat op een merge lijkt, zou CI laten deployen: schrijf wat je gewijzigd hebt.</span>{/if}
          </label>
          <div class="row">
            <button
              class="primary"
              onclick={previewFix}
              disabled={!pushRight.ok || !commitMessage.trim() || mergeLike || (!deleting && content === (loaded.content ?? '') && loaded.content !== null) || !!summary.active_job}
            >Preview…</button>
          </div>
        {/if}
        {#if fixPreview}
          <JobLog
            jobId={fixPreview}
            scope="vaultspeed"
            ondone={(job) => {
              fixPlanned = commitOf(job);
              if (fixPlanned && !fixPlanned.commit) error = 'Er verandert niets: het bestand is al zo.';
              else if (job.error) error = job.error;
            }}
          />
        {/if}
        {#if fixPlanned?.commit && !fixDone}
          <ChangesView scope="vaultspeed" from={fixPlanned.origin_head} to={fixPlanned.commit} title="De fix" />
          <div class="row">
            <button class="primary" onclick={() => (confirmFix = true)} disabled={!!summary.active_job}>Commit en push…</button>
          </div>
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
        {#if fixDone?.pushed}<p class="notice ok">{fixDone.branch} is gepusht ({fixDone.files.join(', ')}).</p>{/if}
      </section>
    {/if}

    {#if branch && tab === 'reset'}
      <section class="card form">
        <h2>Reset <code>{branch}</code></h2>
        {#if !forceRight.ok}<p class="notice warn">{forceRight.reason}</p>{/if}
        <p class="hint">Kies de commit waarnaar de branch teruggaat; alles erna wordt uit {branch} gedropt (en getoond voor je bevestigt).</p>
        <div class="table-scroll">
          <table>
            <thead><tr><th></th><th>Commit</th><th>Subject</th><th>Auteur</th><th>Wanneer</th></tr></thead>
            <tbody>
              {#each history as commit, i (commit.hash)}
                <tr>
                  <td>
                    {#if i > 0}<input type="radio" bind:group={target} value={commit.hash} aria-label={`Reset naar ${commit.short}`} />{:else}<span class="pill">head</span>{/if}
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
          <button class="primary danger" onclick={previewReset} disabled={!target || !forceRight.ok || !!summary.active_job}>Preview van de reset…</button>
        </div>
        {#if resetPreview}
          <JobLog
            jobId={resetPreview}
            scope="vaultspeed"
            ondone={(job) => {
              resetPlanned = resetOf(job);
              if (!resetPlanned && job.error) error = job.error;
            }}
          />
        {/if}
        {#if resetPlanned && !resetDone}
          <ChangesView
            scope="vaultspeed"
            from={resetPlanned.origin_head}
            to={resetPlanned.target.hash}
            title={`Wat de reset ongedaan maakt op ${resetPlanned.branch}`}
            intro={`${resetPlanned.branch} nu (${resetPlanned.origin_head.slice(0, 8)}) vergeleken met ${resetPlanned.target.short}: de wijzigingen van de ${plural(resetPlanned.losses.length, 'gedropte commit')}, omgekeerd.`}
          />
          {#if resetPlanned.triggers_deploy}
            <p class="notice warn">Let op: het doel van deze reset op <code>{resetPlanned.branch}</code> is een merge-commit — na de force-push zal CI deze opnieuw deployen.</p>
          {/if}
          <div class="row">
            <button class="primary danger" onclick={() => (confirmReset = true)} disabled={!!summary.active_job}>Reset en force-push…</button>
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
        {#if resetDone?.pushed}<p class="notice ok">{resetDone.branch} staat terug op {resetDone.target.short} ({resetDone.target.subject}).</p>{/if}
      </section>
    {/if}
  {:else}
    <p class="muted">{vaultspeed.error ?? 'De branches worden gelezen…'}</p>
  {/if}
</div>

<ConfirmDialog bind:open={confirmFix} title={`Committen op ${branch}?`} confirmLabel="Commit en push" onconfirm={executeFix}>
  {#if fixPlanned}
    <p>“{commitMessage}” wijzigt {fixPlanned.files.join(', ')}; enkel gepusht als {branch} nog op {fixPlanned.origin_head.slice(0, 8)} staat.</p>
  {/if}
</ConfirmDialog>

<ConfirmDialog
  bind:open={confirmReset}
  title={`${branch} resetten?`}
  confirmLabel="Reset en force-push"
  danger
  blocked={!acceptLosses}
  onconfirm={executeReset}
>
  {#if resetPlanned}
    <p>{branch} gaat terug naar <code>{resetPlanned.target.short}</code> {resetPlanned.target.subject}.</p>
    <div class="notice error">
      <strong>De reset dropt {plural(resetPlanned.losses.length, 'commit')}:</strong>
      <ul>
        {#each resetPlanned.losses as lost (lost.hash)}<li><code>{lost.short}</code> {lost.subject} <span class="muted">({lost.author})</span></li>{/each}
      </ul>
      <label class="inline"><input type="checkbox" bind:checked={acceptLosses} /> Ik aanvaard dat deze commits verloren gaan</label>
    </div>
    <p class="muted">De deploy state die de gedropte commits vastlegden (archive, ledger) verdwijnt mee; de database wordt niet gewijzigd.</p>
    {#if resetPlanned.triggers_deploy}
      <p class="notice warn">Let op: het doel van deze reset op <code>{resetPlanned.branch}</code> is een merge-commit — na de force-push zal CI deze opnieuw deployen.</p>
    {/if}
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
  button.selected {
    border-color: var(--primary);
    background: var(--info-bg);
  }
  ul {
    margin: 0.3rem 0;
    padding-left: 1.2rem;
  }
</style>
