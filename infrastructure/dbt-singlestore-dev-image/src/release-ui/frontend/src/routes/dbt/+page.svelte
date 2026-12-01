<script lang="ts">
  import { api, message } from '$lib/api/client';
  import type { Job } from '$lib/api/client';
  import ConfirmDialog from '$lib/components/ConfirmDialog.svelte';
  import Credentials from '$lib/components/Credentials.svelte';
  import JobLog from '$lib/components/JobLog.svelte';
  import { REPOSITORIES } from '$lib/config/repos';
  import { ago, date, short } from '$lib/format';
  import { hub } from '$lib/status.svelte';

  const status = $derived(hub.status);

  let url = $state('');
  let repoJob = $state<string | null>(null);
  let repoError = $state<string | null>(null);

  let name = $state('');
  let email = $state('');
  let identityNote = $state<{ ok: boolean; text: string } | null>(null);
  let identityLoaded = false;

  let jobs = $state<Job[]>([]);
  let recloning = $state(false);
  let shownJob = $state<string | null>(null);

  const presets = $derived.by(() => {
    const all = [...REPOSITORIES];
    const configured = status?.defaults.repo_url;
    if (configured && !all.some((r) => r.url === configured)) {
      all.unshift({ name: 'configured', url: configured, description: '[release_hub].repo_url' });
    }
    return all;
  });

  $effect(() => {
    if (!status) return;
    if (!url) url = status.defaults.repo_url;
    if (!identityLoaded && status.identity) {
      name = status.identity.name;
      email = status.identity.email;
      identityLoaded = true;
    }
  });

  async function loadJobs() {
    try {
      jobs = await api.jobs();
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

  async function saveIdentity(event: SubmitEvent) {
    event.preventDefault();
    try {
      const saved = await api.setIdentity({ name, email });
      identityNote = { ok: true, text: `Commits worden gemaakt als ${saved.name} <${saved.email}>.` };
      void hub.refresh();
    } catch (e) {
      identityNote = { ok: false, text: message(e) };
    }
  }

  const actions = [
    { href: '/dbt/release/new', title: 'New release', text: 'Maak release/<DROP> aan vanaf dev, revert wat buiten scope valt en push.' },
    { href: '/dbt/release/patch', title: 'Patch release', text: 'Voeg tickets (EDROPs, opnieuw ingeschakelde features) toe aan een bestaande release branch.' },
    { href: '/dbt/release/promote', title: 'Promote naar main', text: 'Breng een release branch naar main: een nieuwe release of een patch van de huidige.' },
    { href: '/announce', title: 'Announce', text: 'Mail de release announcement: één mail per VDP-release, met dbt als sectie.' },
  ];
</script>

<div class="page">
  <div class="spread">
    <div>
      <h1>Release hub</h1>
      <p class="muted">dbt-vdp releases, patches en promotions vanuit één clone van de repository.</p>
    </div>
    {#if status}<span class="pill">vdp {status.version}</span>{/if}
  </div>

  {#if !status}
    <p class="muted">{hub.error ?? 'Verbinden met de release hub…'}</p>
  {:else}
    <div class="grid-2">
      <section class="card">
        <div class="spread">
          <h2>Repository</h2>
          {#if status.repo.cloned}<span class="pill keep">cloned</span>{:else}<span class="pill warn">niet gecloned</span>{/if}
        </div>
        {#if status.repo.cloned}
          <dl class="facts">
            <dt>Origin</dt><dd class="mono">{status.repo.origin_url ?? '—'}</dd>
            <dt>Clone</dt><dd class="mono">{status.repo.dir}</dd>
            <dt>HEAD</dt><dd class="mono">{short(status.repo.head)}</dd>
            <dt>Gefetcht</dt><dd>{status.repo.last_fetch ? `${ago(status.repo.last_fetch)} (${date(status.repo.last_fetch)})` : 'nooit'}</dd>
          </dl>
          {#if status.repo.health.length}
            <div class="notice warn health">
              <strong>De clone heeft aandacht nodig</strong>
              <ul>
                {#each status.repo.health as problem (problem.code)}
                  <li>{problem.detail}</li>
                {/each}
              </ul>
              <p class="hint">
                Repair breekt af wat nog bezig was, verwijdert een verouderde lock en reset de clone naar origin.
                Re-clone begint opnieuw. Geen van beide raakt origin aan.
              </p>
              <div class="row">
                {#if status.repo.health.some((p) => p.code !== 'broken')}
                  <button onclick={() => start(api.repair)} disabled={!!status.active_job}>Repareer de clone</button>
                {/if}
                <button class:danger={status.repo.health.some((p) => p.code === 'broken')} onclick={() => (recloning = true)} disabled={!!status.active_job}>Re-clone…</button>
              </div>
            </div>
          {/if}
          <div class="row">
            <button class="primary" onclick={() => start(api.sync)} disabled={!!status.active_job}>Sync met origin</button>
          </div>
        {:else}
          <p class="muted">Clone de repository waaruit de releases gemaakt worden naar <code>{status.repo.dir}</code>.</p>
          <div class="row">
            {#each presets as preset (preset.url)}
              <button class="small" class:selected={url === preset.url} onclick={() => (url = preset.url)} title={preset.description}>{preset.name}</button>
            {/each}
          </div>
          <label>
            Repository-URL
            <input bind:value={url} placeholder="git@git.example.com:vdp/dbt-vdp.git" />
          </label>
          <div class="row">
            <button class="primary" onclick={() => start(() => api.clone({ url }))} disabled={!url || !!status.active_job}>Clone</button>
          </div>
        {/if}
        {#if repoError}<p class="notice error">{repoError}</p>{/if}
        {#if repoJob}<JobLog jobId={repoJob} ondone={loadJobs} />{/if}
      </section>

      <section class="card">
        <h2>Wie released er</h2>
        {#if status.auth === 'gitlab'}
          {#if status.user}
            <p>
              Aangemeld als <strong>{status.user.name}</strong> <span class="muted">&lt;{status.user.email}&gt;</span>.
              Commits worden als jou gemaakt en gepusht.
            </p>
            {#if status.server_user}
              <p class="muted">
                De hub meldde zichzelf aan met de GitLab-token uit de server-secrets (<code>GITLAB_PAT</code>): niemand
                hoeft een token in te geven, en wie deze hub bereikt werkt als deze persoon.
              </p>
            {/if}
            {#if status.user.can_release}
              <p class="notice ok">Je mag releasen, patchen en promoten.</p>
            {:else}
              <div class="notice warn">
                <strong>Je mag kijken, niet releasen:</strong>
                <ul>
                  {#each status.user.reasons as reason (reason)}<li>{reason}</li>{/each}
                </ul>
              </div>
            {/if}
          {/if}
        {:else}
        <p class="muted">Reverts, cherry-picks en merges worden gecommit met deze identiteit (opgeslagen in de git config van de clone).</p>
        <form class="identity" onsubmit={saveIdentity}>
          <label>Naam <input bind:value={name} autocomplete="name" required /></label>
          <label>E-mail <input type="email" bind:value={email} autocomplete="email" required /></label>
          <div class="row">
            <button class="primary" type="submit" disabled={!status.repo.cloned}>Identiteit opslaan</button>
            {#if !status.repo.cloned}<span class="hint">Clone eerst.</span>{/if}
          </div>
        </form>
        {#if identityNote}
          <p class="notice" class:ok={identityNote.ok} class:error={!identityNote.ok}>{identityNote.text}</p>
        {:else if status.identity && status.identity_inherited}
          <p class="notice ok">
            Overgenomen van wie de hub startte (git config --global): commits worden gemaakt als
            {status.identity.name} &lt;{status.identity.email}&gt;. Sla op om de clone een eigen identiteit te geven.
          </p>
        {:else if !status.identity && status.repo.cloned}
          <p class="notice warn">Nog geen identiteit: releases, patches en promotions worden geweigerd tot ze ingesteld is.</p>
        {/if}
        {/if}

        <h2>Integraties</h2>
        <Credentials
          jira={status.jira}
          smtp={status.smtp}
          account={(status.auth === 'gitlab' ? status.user?.email : status.identity?.email) || null}
          onChange={() => void hub.refresh()}
        />
        <p class="hint">
          Credentials blijven op de server: uit de secrets (dotenv, Vault of de omgeving), of hier ingesteld als die ze
          niet hebben. De browser krijgt ze nooit terug. Het Jira- en SMTP-account zijn dezelfde persoon als de
          git-identiteit: staat in de secrets enkel het token of wachtwoord, dan is het account dat e-mailadres.
        </p>
      </section>
    </div>

    <section class="actions">
      {#each actions as action (action.href)}
        <a class="card action" href={action.href} aria-disabled={!status.repo.cloned}>
          <h2>{action.title}</h2>
          <p class="muted">{action.text}</p>
        </a>
      {/each}
    </section>

    <section class="card">
      <div class="spread">
        <h2>Recente jobs</h2>
        <button class="small ghost" onclick={loadJobs}>Vernieuwen</button>
      </div>
      {#if jobs.length === 0}
        <p class="muted">Nog geen jobs in deze sessie.</p>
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
        {#if shownJob}<JobLog jobId={shownJob} />{/if}
      {/if}
    </section>
  {/if}
</div>

<ConfirmDialog
  bind:open={recloning}
  title="De repository opnieuw clonen?"
  confirmLabel="Verwijder de clone en clone opnieuw"
  danger
  onconfirm={() => {
    recloning = false;
    void start(() => api.reclone(status?.repo.origin_url ?? undefined));
  }}
>
  <p>
    De clone van de hub in <code>{status?.repo.dir}</code> wordt verwijderd en opnieuw gecloned vanaf origin. Er
    verandert niets op origin; werk dat bezig is in de clone (een onafgewerkte release) gaat verloren.
  </p>
</ConfirmDialog>

<style>
  .health ul {
    margin: 0.3rem 0;
    padding-left: 1.2rem;
  }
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
  .identity {
    display: grid;
    gap: 0.6rem;
  }
  .actions {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 230px), 1fr));
    gap: 1rem;
  }
  .action {
    text-decoration: none;
    color: inherit;
    transition:
      border-color 120ms ease,
      transform 120ms ease;
  }
  .action:hover {
    border-color: var(--primary);
    transform: translateY(-1px);
  }
  .action[aria-disabled='true'] {
    opacity: 0.6;
    pointer-events: none;
  }
  .action h2 {
    color: var(--primary);
  }
  button.selected {
    border-color: var(--primary);
    background: var(--info-bg);
  }
</style>
