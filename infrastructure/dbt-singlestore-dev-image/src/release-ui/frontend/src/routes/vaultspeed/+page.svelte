<script lang="ts">
  import { message, vs } from '$lib/api/client';
  import type { ZipRow } from '$lib/api/types';
  import type { Job } from '$lib/api/client';
  import ConfirmDialog from '$lib/components/ConfirmDialog.svelte';
  import JobLog from '$lib/components/JobLog.svelte';
  import ProblemCard from '$lib/components/ProblemCard.svelte';
  import Stepper from '$lib/components/Stepper.svelte';
  import { healthLabel, jobIsExample, jobKindLabel, jobStatusLabel, serviceState, zipStateLabel } from '$lib/labels';
  import { vaultspeedPath } from '$lib/paths';
  import { capRows, ROW_CAP } from '$lib/caprows';
  import { ago, commitDate, date, plural } from '$lib/format';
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
  let jiraBusy = $state(false);
  let jiraNote = $state<string | null>(null);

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

  async function askJira() {
    jiraBusy = true;
    jiraNote = null;
    const result = await vaultspeed.load(true);
    jiraBusy = false;
    if (!result) return;
    const tickets = result.zips.flatMap((z) => z.tickets);
    const failed = tickets.filter((t) => t.error).length;
    jiraNote = failed
      ? `Jira antwoordde voor ${tickets.length - failed} van ${tickets.length} tickets. Voor ${failed} gaf Jira geen antwoord (zie het vraagteken in de tabel).`
      : `Jira antwoordde voor ${tickets.length} tickets.`;
  }

  const jira = $derived(hub.status ? serviceState(hub.status.jira, 'jira') : null);
  const withoutBranch = $derived((status?.zips ?? []).filter((z) => !z.branch).length);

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

  const labels = zipStateLabel;
</script>

<div class="page">
  <Stepper {...vaultspeedPath('prepare', hub.status)} />
  <div class="spread">
    <div>
      <h1>VaultSpeed</h1>
      <p class="muted">
        Hier haal je de werkkopie van de VaultSpeed repository op en zie je welke zips op welke omgeving staan. Daarna stel je
        een release samen en stuur je die naar de omgevingen. <code>{summary?.main ?? 'main'}</code> is het neutrale skelet;
        elke omgeving draagt haar eigen uitgerolde zips bovenop dat skelet.
      </p>
      {#if summary}
        <p class="hint">
          Een zip branch (<code>{summary.zip_prefix}…</code>) maakt VaultSpeed zelf aan per generatie. Een release branch
          (<code>{summary.release_prefix}…</code>: bij VaultSpeed heet de release branch zo) stel je hier samen uit zips.
          Het is dus omgekeerd aan de dbt-kant. Meer uitleg staat in de <a href="/woordenlijst#vaultspeed">woordenlijst</a>.
        </p>
      {/if}
    </div>
    {#if cloned}
      <div class="row">
        <button onclick={askJira} disabled={vaultspeed.loading || jiraBusy}>
          {jiraBusy ? 'Jira wordt gevraagd…' : 'Vraag het opnieuw aan Jira'}
        </button>
        <a class="button primary" href="/vaultspeed/release">Release samenstellen…</a>
      </div>
    {/if}
  </div>

  {#if jira && !jira.ok}
    <div class="notice warn">
      <strong>{jira.text}</strong>
      <p>
        Zonder Jira zie je bij de zips geen fix version, en stelt de hub geen zips voor bij een release. Verbind Jira bij
        <a href="/dbt#integraties">de integraties</a>.
      </p>
      {#if jira.detail}<details class="tech"><summary>Melding</summary><pre>{jira.detail}</pre></details>{/if}
    </div>
  {/if}
  {#if jiraNote}<p class="notice ok" role="status">{jiraNote}</p>{/if}

  {#if !summary}
    <p class="muted">{hub.error ?? 'Verbinden met de release hub…'}</p>
  {:else}
    <div class="grid-2">
      <section class="card" id="werkkopie">
        <div class="spread">
          <h2>Werkkopie van de repository</h2>
          {#if cloned}<span class="pill keep">opgehaald</span>{:else}<span class="pill warn">nog niet opgehaald</span>{/if}
        </div>
        {#if cloned}
          <p class="muted">
            De hub werkt op een eigen kopie van de VaultSpeed repository. Laatst vernieuwd vanaf GitLab:
            {summary.repo.last_fetch ? `${ago(summary.repo.last_fetch)} (${date(summary.repo.last_fetch)})` : 'nog nooit'}.
          </p>
          {#if summary.repo.health.length}
            <div class="notice warn">
              <strong>De werkkopie heeft aandacht nodig</strong>
              <ul>
                {#each summary.repo.health as problem (problem.code)}<li>{healthLabel(problem.code)}</li>{/each}
              </ul>
              <details class="tech">
                <summary>Technische details</summary>
                <ul>
                  {#each summary.repo.health as problem (problem.code)}<li>{problem.detail}</li>{/each}
                </ul>
              </details>
              <p class="hint">
                Herstellen laat de werkkopie weer bruikbaar worden en wijzigt niets op GitLab. Opnieuw ophalen verwijdert de
                werkkopie en haalt ze vers op.
              </p>
              <div class="row">
                {#if summary.repo.health.some((p) => p.code !== 'broken')}
                  <button onclick={() => start(vs.repair)} disabled={!!summary.active_job || !canMaintain}>Werkkopie herstellen</button>
                {/if}
                <button onclick={() => (recloning = true)} disabled={!!summary.active_job || !canMaintain}>Werkkopie opnieuw ophalen…</button>
              </div>
              {#if !canMaintain}<p class="hint">Je mag deze repository niet wijzigen, daarom staan de knoppen uit.</p>{/if}
            </div>
          {/if}
          <div class="row">
            <button class="primary" onclick={() => start(vs.sync)} disabled={!!summary.active_job}>Vernieuwen vanaf GitLab</button>
            {#if summary.active_job}<span class="hint">Er loopt al een taak: wacht tot die klaar is.</span>{/if}
          </div>
          <details class="tech">
            <summary>Technische details</summary>
            <dl class="facts">
              <dt>GitLab (origin)</dt><dd class="mono">{summary.repo.origin_url ?? '—'}</dd>
              <dt>Map van de werkkopie</dt><dd class="mono">{summary.repo.dir}</dd>
            </dl>
          </details>
        {:else}
          <p>
            De hub heeft nog geen werkkopie van de VaultSpeed repository. Haal ze eerst op: daarna zie je de zips en kan je een
            release samenstellen. Dit wijzigt niets op GitLab.
          </p>
          <div class="row">
            <button class="primary" onclick={() => start(() => vs.clone({ url }))} disabled={!url || !!summary.active_job || !canMaintain}>Werkkopie ophalen</button>
            {#if !canMaintain}<span class="hint">Je mag deze repository niet wijzigen, daarom staat de knop uit.</span>{/if}
            {#if summary.active_job}<span class="hint">Er loopt al een taak: wacht tot die klaar is.</span>{/if}
          </div>
          <details class="tech">
            <summary>Technische details</summary>
            <label>Adres van de repository op GitLab <input bind:value={url} class="mono" /></label>
            <p class="hint">De werkkopie komt in <code>{summary.repo.dir}</code>.</p>
          </details>
        {/if}
        {#if repoError}
          <ProblemCard
            message={repoError}
            actions={{
              repair: () => void start(vs.repair),
              reclone: () => (recloning = true),
              sync: () => void start(vs.sync),
              clone: cloned ? undefined : () => void start(() => vs.clone({ url })),
            }}
          />
        {/if}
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
          <p class="muted">Van laag naar hoog: de release gaat de omgevingen in deze volgorde door.</p>
          <ol class="envs">
            {#each status.environments as env (env.name)}
              <li>
                <div class="spread">
                  <strong>{env.name}</strong>
                  <span class="row">
                    {#if env.automatic}<span class="pill info">automatisch</span>{/if}
                    {#if env.direct_zips}<span class="pill">rechtstreekse zips</span>{/if}
                    {#if env.staged.length}<span class="pill warn" title={env.staged.join(', ')}>{env.staged.length} klaargezet</span>{/if}
                    {#if env.pml.length}<span class="pill warn" title={env.pml.join(', ')}>{env.pml.length} PML</span>{/if}
                  </span>
                </div>
                <span class="muted commit">
                  Laatste wijziging: {env.head.subject} · {env.head.author}, {commitDate(env.head.timestamp)}
                  <code class="tech-inline">{env.head.short}</code>
                </span>
              </li>
            {/each}
          </ol>
          <ul class="legend">
            <li><span class="pill info">automatisch</span> CI voedt deze omgeving zelf: elke zip branch wordt er vanzelf samengevoegd.</li>
            <li><span class="pill">rechtstreekse zips</span> deze omgeving mag losse zip branches krijgen. De andere omgevingen krijgen enkel release branches.</li>
            <li><span class="pill warn">N klaargezet</span> zips die al op de omgeving staan, maar waarvan de uitrol (deploy) van CI nog niet klaar is.</li>
            <li><span class="pill warn">N PML</span> PML scripts die op de volgende uitrol wachten.</li>
          </ul>
          <div class="row">
            <a class="button" href="/vaultspeed/merge">Naar een omgeving sturen…</a>
            <a class="button ghost" href="/vaultspeed/cleanup">Branches opruimen…</a>
            <a class="button ghost" href="/vaultspeed/branches">Een branch herstellen (voor ontwikkelaars)…</a>
          </div>
        {:else if cloned}
          <p class="muted">{vaultspeed.error ?? 'De branches worden gelezen…'}</p>
        {:else}
          <p class="muted">Haal eerst de werkkopie op.</p>
        {/if}
      </section>
    </div>

    {#if status}
      <section class="card">
        <div class="spread">
          <h2>Releases</h2>
          <span class="muted">{plural(status.releases.length, 'release branch', 'release branches')} onder <code>{summary.release_prefix}</code></span>
        </div>
        {#if status.releases.length === 0}
          <p class="muted">Nog geen release branch. <a href="/vaultspeed/release">Stel de eerste samen.</a></p>
        {:else}
          <p class="hint">
            Elke rij is een release branch. "In" zegt op welke omgevingen ze al staat. Uitbreiden voegt zips toe aan de release;
            Naar een omgeving sturen zet ze op een omgeving.
          </p>
          <div class="table-scroll">
            <table>
              <thead><tr><th>Release branch</th><th>Zips</th><th>PML</th><th>Staat al op</th><th>Laatste wijziging</th><th></th></tr></thead>
              <tbody>
                {#each status.releases as release (release.branch)}
                  {@const drop = release.branch.slice(summary.release_prefix.length)}
                  <tr>
                    <td class="mono">{release.branch}</td>
                    <td>{release.zips.length}</td>
                    <td>{release.pml.length}</td>
                    <td>
                      {#each release.merged_into as env (env)}<span class="pill keep">{env}</span> {/each}
                      {#if release.merged_into.length === 0}<span class="muted">nog nergens</span>{/if}
                    </td>
                    <td class="muted">{release.head.subject} · {commitDate(release.head.timestamp)}</td>
                    <td class="row">
                      {#if DROP.test(drop)}
                        <a class="button small" href={`/vaultspeed/release?drop=${encodeURIComponent(drop)}`}>Uitbreiden</a>
                      {/if}
                      <a class="button small" href={`/vaultspeed/merge?source=${encodeURIComponent(release.branch)}`}>Naar een omgeving sturen…</a>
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
            <input type="search" placeholder="Zoek op zip, ticket, fix version of release" bind:value={filter} aria-label="Zoek in de zips" />
            <label class="inline">
              <input type="checkbox" bind:checked={onlyBranches} /> Verberg zips waarvan VaultSpeed de zip branch verwijderd heeft ({withoutBranch})
            </label>
          </div>
        </div>
        <p class="muted">
          Per zip zie je de tickets en wat er op elke omgeving mee gebeurd is. De zip branch (<code>{summary.zip_prefix}…</code>)
          is de branch die VaultSpeed zelf aanmaakt per generatie.
        </p>
        <p class="hint" role="status">
          {rows.length} van {status.zips.length} zips getoond{#if rows.length < status.zips.length}: je filter verbergt de andere{/if}.
        </p>
        <details>
          <summary>Hoe lees ik deze tabel?</summary>
          <ul class="legend">
            <li><span class="pill keep">{labels.deployed}</span> de eigen deploy van de omgeving heeft de zip uitgerold en gearchiveerd. Zips die <code>{summary.main}</code> meedraagt tellen niet mee.</li>
            <li><span class="pill warn">{labels.staged}</span> de zip is op de omgeving samengevoegd en wacht op de uitrol van CI.</li>
            <li><span class="pill revert">{labels.errors}</span> de uitrol liet foutenbestanden achter en de zip is niet uitgerold. Hij blijft klaargezet en de volgende uitrol probeert opnieuw. Is hij nadien wel uitgerold, dan staat hij als uitgerold.</li>
            <li><span class="muted">—</span> de zip staat niet op die omgeving.</li>
            <li><span class="muted">?</span> naast een ticket: Jira kon dit ticket niet beantwoorden, dus ontbreekt de fix version. Hou de muis erboven voor de reden.</li>
            <li><span class="pill">2026_DROP25</span> naast een ticket: de fix version van het ticket in Jira.</li>
            <li><span class="pill info">release</span> in de laatste kolom: de release branches waar de zip al in zit.</li>
            <li><span class="muted">(geen branch)</span> VaultSpeed heeft de zip branch verwijderd. De zip zelf staat nog in de omgevingen.</li>
            <li>Tickets komen uit de <code>Comment:</code>-regels in de zip. Hou de muis boven een status voor de details.</li>
          </ul>
        </details>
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
                    {#if !zip.branch}<span class="muted" title="VaultSpeed heeft de zip branch verwijderd"> (geen branch)</span>{/if}
                    {#if zip.vs_release}<div class="hint">{zip.vs_release}</div>{/if}
                  </td>
                  <td>
                    {#each zip.tickets as ticket (ticket.key)}
                      <div title={ticket.error ?? ticket.summary}>
                        <span class="mono">{ticket.key}</span>
                        {#each ticket.fix_versions as fix (fix)}<span class="pill">{fix}</span> {/each}
                        {#if ticket.error}<span class="muted" aria-hidden="true">?</span><span class="sr-only">Jira gaf geen antwoord</span>{/if}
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
                <tr><td colspan={3 + status.environments.length} class="muted">
                  {status.zips.length ? 'Geen zips passen bij je filter.' : 'Geen zips gevonden.'}
                </td></tr>
              {/each}
            </tbody>
          </table>
        </div>
        {#if rows.length > limit}
          <button class="ghost" onclick={() => (limit += 60)}>Toon meer ({rows.length - limit} resterend)</button>
        {/if}
      </section>
    {:else if vaultspeed.error}
      <ProblemCard message={vaultspeed.error} actions={{ sync: () => void start(vs.sync), repair: () => void start(vs.repair) }} />
    {/if}

    <section class="card">
      <div class="spread">
        <h2>Recente taken</h2>
        <button class="small ghost" onclick={loadJobs}>Vernieuwen</button>
      </div>
      {#if jobs.length === 0}
        <p class="muted">Nog geen taken voor VaultSpeed.</p>
      {:else}
        <div class="table-scroll">
          <table>
            <thead><tr><th>Taak</th><th>Toestand</th><th>Gestart</th><th></th></tr></thead>
            <tbody>
              {#each jobs.slice(0, 12) as job (job.id)}
                <tr>
                  <td title={job.title}>{jobKindLabel(job.kind)}{jobIsExample(job) ? ' (voorbeeld)' : ''}</td>
                  <td><span class="pill" class:keep={job.status === 'done'} class:revert={job.status === 'failed'} class:info={job.status === 'running'} class:warn={job.status === 'waiting' || job.status === 'interrupted'}>{jobStatusLabel(job.status)}</span></td>
                  <td class="muted">{date(job.started)}</td>
                  <td><button class="small ghost" onclick={() => (shownJob = shownJob === job.id ? null : job.id)}>{shownJob === job.id ? 'Verberg verloop' : 'Toon verloop'}</button></td>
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
  title="De werkkopie opnieuw ophalen?"
  confirmLabel="Verwijder de werkkopie en haal ze opnieuw op"
  danger
  onconfirm={() => {
    recloning = false;
    void start(() => vs.reclone(summary?.repo.origin_url ?? undefined));
  }}
>
  <p>De werkkopie van de hub wordt verwijderd en vers opgehaald vanaf GitLab. Er verandert niets op GitLab.</p>
  <details class="tech"><summary>Technische details</summary><p>Map: <code>{summary?.repo.dir}</code></p></details>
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
  .legend {
    margin: 0;
    padding-left: 1.2rem;
    display: grid;
    gap: 0.3rem;
    font-size: 0.85rem;
    color: var(--muted);
  }
  .tech-inline {
    font-size: 0.8rem;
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
