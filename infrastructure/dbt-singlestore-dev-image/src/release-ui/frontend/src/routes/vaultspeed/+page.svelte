<script lang="ts">
  import { message, vs } from '$lib/api/client';
  import type { ZipRow } from '$lib/api/types';
  import type { Job } from '$lib/api/client';
  import ConfirmDialog from '$lib/components/ConfirmDialog.svelte';
  import JobLog from '$lib/components/JobLog.svelte';
  import { capRows, ROW_CAP } from '$lib/caprows';
  import { ago, commitDate, date } from '$lib/format';
  import { hub } from '$lib/status.svelte';
  import { DROP, envState, envTitle, may, vaultspeed } from '$lib/vaultspeed.svelte';

  const summary = $derived(hub.status?.vaultspeed ?? null);
  const status = $derived(vaultspeed.status);
  const cloned = $derived(!!summary?.repo.cloned);

  let url = $state('');
  let repoJob = $state<string | null>(null);
  let repoError = $state<string | null>(null);
  let recloning = $state(false);
  let jobs = $state<Job[]>([]);
  let shownJob = $state<string | null>(null);
  let filter = $state('');
  let onlyBranches = $state(false);
  let limit = $state(40);

  const canMaintain = $derived(
    !!summary &&
      (may(hub.status?.auth, hub.status?.user, summary.main, 'push').ok ||
        summary.environments.some((e) => may(hub.status?.auth, hub.status?.user, e, 'push').ok)),
  );

  $effect(() => {
    if (summary && !url) url = summary.repo_url;
  });
  $effect(() => {
    if (cloned) void vaultspeed.load();
  });

  async function loadJobs() {
    try {
      jobs = await vs.jobs();
    } catch {
      jobs = [];
    }
  }
  $effect(() => {
    void loadJobs();
  });

  async function start(action: () => Promise<Job>) {
    repoError = null;
    try {
      repoJob = (await action()).id;
      void hub.refresh();
    } catch (e) {
      repoError = message(e);
    }
  }

  const matches = (zip: ZipRow) => {
    const q = filter.trim().toLowerCase();
    if (onlyBranches && !zip.branch) return false;
    if (!q) return true;
    return (
      zip.name.toLowerCase().includes(q) ||
      zip.tickets.some(
        (t) => t.key.toLowerCase().includes(q) || t.fix_versions.some((f) => f.toLowerCase().includes(q)),
      ) ||
      zip.releases.some((r) => r.toLowerCase().includes(q))
    );
  };
  const rows = $derived((status?.zips ?? []).filter(matches));

  const labels = { deployed: 'gedeployed', staged: 'staged', errors: 'fouten', none: '—' } as const;
</script>

<div class="page">
  <div class="spread">
    <div>
      <h1>VaultSpeed hub</h1>
      <p class="muted">
        Generation zips, PML scripts en releases van de framework repository. <code>{summary?.main ?? 'main'}</code>
        is het skelet; elke omgeving draagt haar eigen deploys bovenop dat skelet.
      </p>
    </div>
    {#if cloned}
      <div class="row">
        <button onclick={() => void vaultspeed.load(true)} disabled={vaultspeed.loading}>Vraag het opnieuw aan Jira</button>
        <a class="button primary" href="/vaultspeed/release">Bouw een release…</a>
      </div>
    {/if}
  </div>

  {#if !summary}
    <p class="muted">{hub.error ?? 'Verbinden met de release hub…'}</p>
  {:else}
    <div class="grid-2">
      <section class="card">
        <div class="spread">
          <h2>Repository</h2>
          {#if cloned}<span class="pill keep">cloned</span>{:else}<span class="pill warn">niet cloned</span>{/if}
        </div>
        {#if cloned}
          <dl class="facts">
            <dt>Origin</dt><dd class="mono">{summary.repo.origin_url ?? '—'}</dd>
            <dt>Clone</dt><dd class="mono">{summary.repo.dir}</dd>
            <dt>Laatste fetch</dt><dd>{summary.repo.last_fetch ? `${ago(summary.repo.last_fetch)} (${date(summary.repo.last_fetch)})` : 'nooit'}</dd>
          </dl>
          {#if summary.repo.health.length}
            <div class="notice warn">
              <strong>De clone heeft aandacht nodig</strong>
              <ul>
                {#each summary.repo.health as problem (problem.code)}<li>{problem.detail}</li>{/each}
              </ul>
              <div class="row">
                {#if summary.repo.health.some((p) => p.code !== 'broken')}
                  <button onclick={() => start(vs.repair)} disabled={!!summary.active_job || !canMaintain}>Herstel de clone</button>
                {/if}
                <button onclick={() => (recloning = true)} disabled={!!summary.active_job || !canMaintain}>Opnieuw clonen…</button>
              </div>
            </div>
          {/if}
          <div class="row">
            <button class="primary" onclick={() => start(vs.sync)} disabled={!!summary.active_job}>Synchroniseer met origin</button>
          </div>
        {:else}
          <p class="muted">Clone de framework repository naar <code>{summary.repo.dir}</code>.</p>
          <label>Repository-URL <input bind:value={url} class="mono" /></label>
          <div class="row">
            <button class="primary" onclick={() => start(() => vs.clone({ url }))} disabled={!url || !!summary.active_job || !canMaintain}>Clone</button>
            {#if !canMaintain}<span class="hint">Je hebt geen push-rechten in deze repository.</span>{/if}
          </div>
        {/if}
        {#if repoError}<p class="notice error">{repoError}</p>{/if}
        {#if repoJob}
          <JobLog
            jobId={repoJob}
            scope="vaultspeed"
            ondone={() => {
              void loadJobs();
              void vaultspeed.load();
            }}
          />
        {/if}
      </section>

      <section class="card">
        <h2>Omgevingen</h2>
        {#if status}
          <ul class="envs">
            {#each status.environments as env (env.name)}
              <li>
                <div class="spread">
                  <strong>{env.name}</strong>
                  <span class="row">
                    {#if env.automatic}<span class="pill info" title="CI merget elke zip branch zelf">automatisch</span>{/if}
                    {#if env.direct_zips}<span class="pill" title="Mag losse zip branches ontvangen">rechtstreekse zips</span>{/if}
                    {#if env.staged.length}<span class="pill warn" title={env.staged.join(', ')}>{env.staged.length} staged</span>{/if}
                    {#if env.pml.length}<span class="pill warn" title={env.pml.join(', ')}>{env.pml.length} PML</span>{/if}
                  </span>
                </div>
                <span class="muted commit">
                  <code>{env.head.short}</code> {env.head.subject} · {env.head.author}, {commitDate(env.head.timestamp)}
                </span>
              </li>
            {/each}
          </ul>
          <div class="row">
            <a class="button" href="/vaultspeed/merge">Merge naar een omgeving…</a>
            <a class="button ghost" href="/vaultspeed/branches">Branch herstellen of resetten…</a>
            <a class="button ghost" href="/vaultspeed/cleanup">Branches opruimen…</a>
          </div>
        {:else if cloned}
          <p class="muted">{vaultspeed.error ?? 'De branches worden gelezen…'}</p>
        {:else}
          <p class="muted">Clone eerst de repository.</p>
        {/if}
      </section>
    </div>

    {#if status}
      <section class="card">
        <div class="spread">
          <h2>Releases</h2>
          <span class="muted">{status.releases.length} branch(es) onder <code>{summary.release_prefix}</code></span>
        </div>
        {#if status.releases.length === 0}
          <p class="muted">Nog geen release branch. <a href="/vaultspeed/release">Bouw de eerste.</a></p>
        {:else}
          <div class="table-scroll">
            <table>
              <thead><tr><th>Branch</th><th>Zips</th><th>PML</th><th>In</th><th>Laatste commit</th><th></th></tr></thead>
              <tbody>
                {#each status.releases as release (release.branch)}
                  {@const drop = release.branch.slice(summary.release_prefix.length)}
                  <tr>
                    <td class="mono">{release.branch}</td>
                    <td>{release.zips.length}</td>
                    <td>{release.pml.length}</td>
                    <td>
                      {#each release.merged_into as env (env)}<span class="pill keep">{env}</span> {/each}
                      {#if release.merged_into.length === 0}<span class="muted">—</span>{/if}
                    </td>
                    <td class="muted">{release.head.subject} · {commitDate(release.head.timestamp)}</td>
                    <td class="row">
                      {#if DROP.test(drop)}
                        <a class="button small" href={`/vaultspeed/release?drop=${encodeURIComponent(drop)}`}>Uitbreiden</a>
                      {/if}
                      <a class="button small" href={`/vaultspeed/merge?source=${encodeURIComponent(release.branch)}`}>Merge…</a>
                    </td>
                  </tr>
                {/each}
              </tbody>
            </table>
          </div>
        {/if}
      </section>

      <section class="card">
        <div class="spread">
          <h2>Zips</h2>
          <div class="row">
            <input type="search" placeholder="Zip, ticket, fix version, release…" bind:value={filter} aria-label="Filter de zips" />
            <label class="inline"><input type="checkbox" bind:checked={onlyBranches} /> Met een zip branch</label>
          </div>
        </div>
        <p class="hint">
          Gedeployed = de eigen deploy van de omgeving heeft de zip gearchiveerd (zips die <code>{summary.main}</code> meedraagt
          tellen niet mee). Staged = gemerged, wacht op de deploy van CI. Fouten = de deploy liet een
          <code>deploy_errors_*.csv</code> achter in de logs van de omgeving en de zip is niet gearchiveerd: hij blijft staged
          en de volgende deploy probeert opnieuw (is hij nadien wel gearchiveerd, dan telt hij als gedeployed). Tickets komen
          uit de <code>Comment:</code>-regels in de zip; hun fix versions uit Jira. Hou de muis boven een status voor de details.
        </p>
        <div class="table-scroll" use:capRows={ROW_CAP}>
          <table class="zips">
            <thead>
              <tr>
                <th>Zip</th><th>Tickets</th>
                {#each status.environments as env (env.name)}<th>{env.name}</th>{/each}
                <th>Releases</th>
              </tr>
            </thead>
            <tbody>
              {#each rows.slice(0, limit) as zip (zip.name)}
                <tr>
                  <td>
                    <span class="mono">{zip.name}</span>
                    {#if !zip.branch}<span class="muted" title="De branch van VaultSpeed is verwijderd"> (geen branch)</span>{/if}
                    {#if zip.vs_release}<div class="hint">{zip.vs_release}</div>{/if}
                  </td>
                  <td>
                    {#each zip.tickets as ticket (ticket.key)}
                      <div title={ticket.error ?? ticket.summary}>
                        <span class="mono">{ticket.key}</span>
                        {#each ticket.fix_versions as fix (fix)}<span class="pill">{fix}</span> {/each}
                        {#if ticket.error}<span class="muted">?</span>{/if}
                      </div>
                    {:else}<span class="muted">—</span>{/each}
                  </td>
                  {#each status.environments as env (env.name)}
                    {@const state = envState(zip, env.name)}
                    <td>
                      <span
                        class="pill"
                        class:keep={state === 'deployed'}
                        class:warn={state === 'staged'}
                        class:revert={state === 'errors'}
                        title={envTitle(zip, env.name)}
                      >{labels[state]}</span>
                    </td>
                  {/each}
                  <td>{#each zip.releases as release (release)}<span class="pill info">{release}</span> {/each}</td>
                </tr>
              {:else}
                <tr><td colspan={3 + status.environments.length} class="muted">Geen zips gevonden.</td></tr>
              {/each}
            </tbody>
          </table>
        </div>
        {#if rows.length > limit}
          <button class="ghost" onclick={() => (limit += 60)}>Toon meer ({rows.length - limit} resterend)</button>
        {/if}
      </section>
    {:else if vaultspeed.error}
      <p class="notice error">{vaultspeed.error}</p>
    {/if}

    <section class="card">
      <div class="spread">
        <h2>Recente jobs</h2>
        <button class="small ghost" onclick={loadJobs}>Vernieuwen</button>
      </div>
      {#if jobs.length === 0}
        <p class="muted">Nog geen VaultSpeed jobs.</p>
      {:else}
        <div class="table-scroll">
          <table>
            <thead><tr><th>Job</th><th>Status</th><th>Gestart</th><th></th></tr></thead>
            <tbody>
              {#each jobs.slice(0, 12) as job (job.id)}
                <tr>
                  <td>{job.title}</td>
                  <td><span class="pill" class:keep={job.status === 'done'} class:revert={job.status === 'failed'} class:info={job.status === 'running'} class:warn={job.status === 'waiting' || job.status === 'interrupted'}>{job.status}</span></td>
                  <td class="muted">{date(job.started)}</td>
                  <td><button class="small ghost" onclick={() => (shownJob = shownJob === job.id ? null : job.id)}>{shownJob === job.id ? 'Verberg' : 'Log'}</button></td>
                </tr>
              {/each}
            </tbody>
          </table>
        </div>
        {#if shownJob}<JobLog jobId={shownJob} scope="vaultspeed" />{/if}
      {/if}
    </section>
  {/if}
</div>

<ConfirmDialog
  bind:open={recloning}
  title="De framework repository opnieuw clonen?"
  confirmLabel="Verwijder de clone en clone opnieuw"
  danger
  onconfirm={() => {
    recloning = false;
    void start(() => vs.reclone(summary?.repo.origin_url ?? undefined));
  }}
>
  <p>De clone van de hub in <code>{summary?.repo.dir}</code> wordt verwijderd en opnieuw cloned. Er verandert niets op origin.</p>
</ConfirmDialog>

<style>
  .facts {
    display: grid;
    grid-template-columns: auto 1fr;
    gap: 0.3rem 1rem;
    margin: 0;
  }
  .facts dt {
    color: var(--muted);
  }
  .facts dd {
    margin: 0;
    overflow-wrap: anywhere;
  }
  .envs {
    list-style: none;
    margin: 0;
    padding: 0;
    display: grid;
    gap: 0.6rem;
  }
  .envs li {
    display: grid;
    gap: 0.15rem;
    padding-bottom: 0.5rem;
    border-bottom: 1px solid var(--border);
  }
  .commit {
    font-size: 0.85rem;
    overflow-wrap: anywhere;
  }
  .zips td {
    vertical-align: top;
  }
  ul {
    margin: 0.3rem 0;
    padding-left: 1.2rem;
  }
  input[type='search'] {
    min-width: 260px;
  }
</style>
