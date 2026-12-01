<script lang="ts">
  import { api, message } from '$lib/api/client';
  import type { Job } from '$lib/api/client';
  import ConfirmDialog from '$lib/components/ConfirmDialog.svelte';
  import Credentials from '$lib/components/Credentials.svelte';
  import JobLog from '$lib/components/JobLog.svelte';
  import ProblemCard from '$lib/components/ProblemCard.svelte';
  import Stepper from '$lib/components/Stepper.svelte';
  import { REPOSITORIES } from '$lib/config/repos';
  import { ago, date, short } from '$lib/format';
  import { healthLabel, jobIsExample, jobKindLabel, jobStatusLabel } from '$lib/labels';
  import { dbtPath } from '$lib/paths';
  import { hub } from '$lib/status.svelte';

  const status = $derived(hub.status);

  let url = $state('');
  let repoJob = $state<string | null>(null);
  let repoError = $state<string | null>(null);

  let name = $state('');
  let email = $state('');
  let identityNote = $state<{ ok: boolean; text: string } | null>(null);
  let identityLoaded = false;
  /** The email just saved: the Jira and mail forms use it at once, before the status is read again. */
  let savedEmail = $state<string | null>(null);

  let jobs = $state<Job[]>([]);
  let recloning = $state(false);
  let shownJob = $state<string | null>(null);

  const presets = $derived.by(() => {
    const all = [...REPOSITORIES];
    const configured = status?.defaults.repo_url;
    if (configured && !all.some((r) => r.url === configured)) {
      all.unshift({ name: 'ingesteld door de beheerder', url: configured, description: 'De repository uit de instellingen van de hub ([release_hub].repo_url)' });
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
      savedEmail = saved.email;
      identityNote = { ok: true, text: `Wijzigingen worden gemaakt op naam van ${saved.name} <${saved.email}>.` };
      await hub.refresh();
    } catch (e) {
      identityNote = { ok: false, text: message(e) };
    }
  }

  const actions = [
    { href: '/dbt/release/new', title: 'Tickets kiezen en release maken', text: 'Maak de release branch van een DROP: kies welke tickets meegaan en zet het resultaat op GitLab.' },
    { href: '/dbt/release/patch', title: 'Een patch maken', text: 'Voeg tickets toe aan een release die al op GitLab staat, bijvoorbeeld een emergency drop (EDROP).' },
    { href: '/dbt/release/promote', title: 'Release live zetten', text: 'Zet een release branch live op main, de productielijn (promote).' },
    { href: '/announce', title: 'Aankondiging maken', text: 'Mail de aankondiging van de release: één mail per VDP-release, met dbt als onderdeel.' },
  ];

  const cloned = $derived(status?.repo.cloned ?? false);
  const identityDone = $derived(
    status ? (status.auth === 'gitlab' ? !!status.user : !!status.identity || !!savedEmail) : false,
  );
  const integrationsDone = $derived(!!status && status.jira.ready && status.smtp.ready);
  const account = $derived(
    (status?.auth === 'gitlab' ? status.user?.email : (status?.identity?.email ?? savedEmail)) || null,
  );
  const configured = $derived(!!status?.defaults.repo_url);
  const busy = $derived(!!status?.active_job);
  const repoActions = $derived({
    sync: () => void start(api.sync),
    clone: () => void start(() => api.clone({ url })),
    repair: () => void start(api.repair),
    reclone: () => (recloning = true),
  });
</script>

<div class="page">
  <div class="spread">
    <div>
      <h1>Release hub: dbt</h1>
      <p class="muted">
        Hier maak je dbt-releases en patches, zet je ze live op main (de productielijn) en kondig je ze aan. Je werkt met
        één werkkopie van de repository op de server van de hub.
      </p>
    </div>
    {#if status}<span class="pill">vdp {status.version}</span>{/if}
  </div>

  {#if !status}
    <p class="muted">{hub.error ?? 'Verbinden met de release hub…'}</p>
  {:else}
    <Stepper {...dbtPath('prepare', status)} />

    <section aria-labelledby="doen">
      <h2 id="doen">Wat wil je doen?</h2>
      {#if !cloned || !identityDone}
        <p class="notice warn">
          Rond eerst de <a href="#voorbereiding">voorbereiding</a> af
          ({#if !cloned}haal de werkkopie op{/if}{#if !cloned && !identityDone}{' en '}{/if}{#if !identityDone}zeg wie je bent{/if}):
          zonder dat kan de hub niets voor je doen.
        </p>
      {/if}
      <div class="actions">
        {#each actions as action (action.href)}
          <a class="card action" href={action.href} aria-disabled={!cloned} tabindex={cloned ? undefined : -1}>
            <h3>{action.title}</h3>
            <p class="muted">{action.text}</p>
          </a>
        {/each}
      </div>
    </section>

    <section id="voorbereiding" aria-labelledby="voorbereiding-titel">
      <h2 id="voorbereiding-titel">Voorbereiding</h2>
      <p class="muted">Drie dingen die je één keer regelt. Wat nog niet klaar is, staat met een open vakje.</p>
      <div class="grid-2">
        <section class="card" id="werkkopie">
          <div class="spread">
            <h3><span class="mark" class:done={cloned} aria-hidden="true">{cloned ? '✓' : '1'}</span> De werkkopie ophalen</h3>
            {#if cloned}<span class="pill keep">opgehaald</span>{:else}<span class="pill warn">nog niet opgehaald</span>{/if}
          </div>
          <p class="muted">
            De werkkopie is een kopie van de dbt-repository op de server van de hub. Daarin maakt de hub je releases,
            voordat ze naar GitLab gaan.
          </p>
          {#if cloned}
            <p>
              {status.repo.last_fetch ? `Laatst vernieuwd ${ago(status.repo.last_fetch)}.` : 'Nog niet vernieuwd vanaf GitLab.'}
            </p>
            {#if status.repo.health.length}
              <div class="notice warn health">
                <strong>De werkkopie heeft aandacht nodig</strong>
                <ul>
                  {#each status.repo.health as problem (problem.code)}
                    <li>{healthLabel(problem.code)}</li>
                  {/each}
                </ul>
                <p class="hint">Probeer eerst "Werkkopie herstellen" (onder Technische details). Helpt dat niet, vraag het aan een ontwikkelaar.</p>
              </div>
            {/if}
            <div class="row">
              <button class="primary" onclick={() => start(api.sync)} disabled={busy}>Vernieuwen vanaf GitLab</button>
              {#if busy}<span class="hint">Er loopt al een taak: wacht tot die klaar is.</span>{/if}
            </div>
            <details class="tech" open={status.repo.health.length > 0}>
              <summary>Technische details en herstel</summary>
              <dl class="facts">
                <dt>GitLab</dt><dd class="mono">{status.repo.origin_url ?? '—'}</dd>
                <dt>Map</dt><dd class="mono">{status.repo.dir}</dd>
                <dt>HEAD</dt><dd class="mono">{short(status.repo.head)}</dd>
                <dt>Laatst vernieuwd</dt><dd>{status.repo.last_fetch ? `${ago(status.repo.last_fetch)} (${date(status.repo.last_fetch)})` : 'nooit'}</dd>
              </dl>
              {#each status.repo.health as problem (problem.code)}
                <p>{problem.detail}</p>
              {/each}
              <p>
                Werkkopie herstellen breekt af wat nog bezig was, verwijdert een verouderde vergrendeling en zet de
                werkkopie terug naar wat op GitLab staat. Opnieuw ophalen begint helemaal opnieuw. Geen van beide
                verandert iets op GitLab.
              </p>
              <div class="row">
                {#if status.repo.health.some((p) => p.code !== 'broken')}
                  <button onclick={() => start(api.repair)} disabled={busy}>Werkkopie herstellen</button>
                {/if}
                <button class:danger={status.repo.health.some((p) => p.code === 'broken')} onclick={() => (recloning = true)} disabled={busy}>Werkkopie opnieuw ophalen…</button>
              </div>
            </details>
          {:else}
            {#if configured}
              <p>Dit is al ingesteld door de beheerder: je hoeft alleen op de knop te drukken.</p>
            {/if}
            <div class="row">
              <button class="primary" onclick={() => start(() => api.clone({ url }))} disabled={!url || busy}>Werkkopie ophalen</button>
              {#if !url}<span class="hint">Er is nog geen repository ingesteld: vul hieronder een adres in.</span>{/if}
              {#if busy}<span class="hint">Er loopt al een taak: wacht tot die klaar is.</span>{/if}
            </div>
            <details class="advanced" open={!configured}>
              <summary>Geavanceerd: een andere repository</summary>
              <p class="hint">Alleen invullen als een ontwikkelaar dat vraagt.</p>
              <div class="row">
                {#each presets as preset (preset.url)}
                  <button class="small" class:selected={url === preset.url} onclick={() => (url = preset.url)} title={preset.description}>{preset.name}</button>
                {/each}
              </div>
              <label>
                Adres van de repository
                <input bind:value={url} placeholder="bv. git@git.example.com:vdp/dbt-vdp.git" />
              </label>
              <p class="hint">De werkkopie komt in <code>{status.repo.dir}</code> op de server.</p>
            </details>
          {/if}
          {#if repoError}<ProblemCard message={repoError} actions={repoActions} />{/if}
          {#if repoJob}<JobLog jobId={repoJob} ondone={loadJobs} />{/if}
        </section>

        <div class="stack">
          <section class="card" id="identiteit">
            <div class="spread">
              <h3><span class="mark" class:done={identityDone} aria-hidden="true">{identityDone ? '✓' : '2'}</span> Zeggen wie je bent</h3>
              {#if identityDone}<span class="pill keep">ingesteld</span>{:else}<span class="pill warn">nog niet ingesteld</span>{/if}
            </div>
            <p class="muted">Je naam en e-mailadres komen op elke wijziging die de hub voor jou maakt.</p>
            {#if status.auth === 'gitlab'}
              {#if status.user}
                <p>
                  Aangemeld als <strong>{status.user.name}</strong> <span class="muted">&lt;{status.user.email}&gt;</span>.
                  Wijzigingen worden op jouw naam gemaakt en naar GitLab gestuurd.
                </p>
                {#if status.server_user}
                  <p class="muted">
                    De hub is aangemeld met een token dat de beheerder op de server heeft gezet: niemand hoeft zelf een
                    token in te geven, en wie deze hub bereikt werkt als deze persoon.
                  </p>
                {/if}
                {#if status.user.can_release}
                  <p class="notice ok">Je mag releases maken, patchen en live zetten.</p>
                {:else}
                  <div class="notice warn">
                    <strong>Je mag kijken, maar geen releases maken.</strong>
                    <p>Vraag een beheerder om je schrijfrechten op main en de release branches in GitLab.</p>
                    <details class="tech">
                      <summary>Technische details</summary>
                      <ul>
                        {#each status.user.reasons as reason (reason)}<li>{reason}</li>{/each}
                      </ul>
                    </details>
                  </div>
                {/if}
              {/if}
            {:else}
              <form class="identity" onsubmit={saveIdentity}>
                <label>Naam <input bind:value={name} autocomplete="name" required placeholder="bv. Voornaam Achternaam" /></label>
                <label>E-mail <input type="email" bind:value={email} autocomplete="email" required placeholder="bv. voornaam@example.com" /></label>
                <div class="row">
                  <button class="primary" type="submit" disabled={!cloned}>Identiteit opslaan</button>
                  {#if !cloned}<span class="hint">Haal eerst de werkkopie op (stap 1).</span>{/if}
                </div>
              </form>
              {#if identityNote}
                <p class="notice" class:ok={identityNote.ok} class:error={!identityNote.ok}>{identityNote.text}</p>
              {:else if status.identity && status.identity_inherited}
                <p class="notice ok">
                  Overgenomen van wie de hub startte: wijzigingen worden gemaakt op naam van {status.identity.name}
                  &lt;{status.identity.email}&gt;. Sla op om de werkkopie een eigen identiteit te geven.
                </p>
              {:else if !status.identity && cloned}
                <p class="notice warn">Nog geen identiteit: releases, patches en live zetten worden geweigerd tot je ze instelt.</p>
              {/if}
            {/if}
          </section>

          <section class="card" id="integraties">
            <div class="spread">
              <h3><span class="mark" class:done={integrationsDone} aria-hidden="true">{integrationsDone ? '✓' : '3'}</span> Jira en mail verbinden</h3>
              {#if integrationsDone}<span class="pill keep">verbonden</span>{:else}<span class="pill warn">niet alles verbonden</span>{/if}
            </div>
            <Credentials
              jira={status.jira}
              smtp={status.smtp}
              {account}
              onChange={() => void hub.refresh()}
            />
            <ul class="consequences">
              <li class:lost={!status.jira.ready}>Zonder Jira kan de hub niet zien welke tickets bij een DROP horen: je kiest ze dan zelf.</li>
              <li class:lost={!status.smtp.ready}>Zonder mail kan je de aankondiging alleen bekijken, niet versturen.</li>
            </ul>
            <p class="hint">
              Inloggegevens blijven op de server: ze komen uit de instellingen van de beheerder, of je geeft ze hier in als
              die ze niet hebben. De browser krijgt ze nooit terug. Het Jira- en mailaccount zijn hetzelfde als je
              identiteit (stap 2): staat er op de server alleen een token of wachtwoord, dan hoort dat bij jouw e-mailadres.
            </p>
          </section>
        </div>
      </div>
    </section>

    <section class="card">
      <div class="spread">
        <h2>Recente taken</h2>
        <button class="small ghost" onclick={loadJobs}>Lijst vernieuwen</button>
      </div>
      {#if jobs.length === 0}
        <p class="muted">Nog geen taken in deze sessie.</p>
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
                  <td><button class="small ghost" onclick={() => (shownJob = shownJob === job.id ? null : job.id)}>{shownJob === job.id ? 'Verberg' : 'Logboek'}</button></td>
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
  title="De werkkopie opnieuw ophalen?"
  confirmLabel="Verwijder de werkkopie en haal ze opnieuw op"
  danger
  onconfirm={() => {
    recloning = false;
    void start(() => api.reclone(status?.repo.origin_url ?? undefined));
  }}
>
  <p>
    De werkkopie van de hub wordt verwijderd en opnieuw opgehaald van GitLab. Er verandert niets op GitLab; werk dat
    bezig is in de werkkopie (een onafgewerkte release) gaat verloren.
  </p>
  <details class="tech">
    <summary>Technische details</summary>
    <p>Map: <code>{status?.repo.dir}</code></p>
  </details>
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
  .stack {
    display: grid;
    gap: 1rem;
    align-content: start;
  }
  .mark {
    display: inline-grid;
    place-items: center;
    width: 1.5rem;
    height: 1.5rem;
    border-radius: 50%;
    border: 2px solid var(--border-strong);
    font-size: 0.85rem;
    margin-right: 0.3rem;
  }
  .mark.done {
    background: var(--keep);
    border-color: var(--keep);
    color: var(--surface);
  }
  .consequences {
    margin: 0;
    padding-left: 1.2rem;
    color: var(--muted);
    font-size: 0.9rem;
  }
  .consequences .lost {
    color: var(--warn);
    font-weight: 500;
  }
  .advanced summary {
    cursor: pointer;
    color: var(--muted);
  }
  .advanced {
    display: grid;
    gap: 0.5rem;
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
  .action h3 {
    color: var(--primary);
  }
  button.selected {
    border-color: var(--primary);
    background: var(--info-bg);
  }
</style>
