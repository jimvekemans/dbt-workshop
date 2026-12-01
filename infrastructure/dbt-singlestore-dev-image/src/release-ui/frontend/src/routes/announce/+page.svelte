<script lang="ts">
  import { page } from '$app/state';
  import { api, ApiFailure, message } from '$lib/api/client';
  import type { AnalysisSummary, Announcement, AnnouncementSent } from '$lib/api/types';
  import ConfirmDialog from '$lib/components/ConfirmDialog.svelte';
  import ProblemCard from '$lib/components/ProblemCard.svelte';
  import Stepper from '$lib/components/Stepper.svelte';
  import Tabs from '$lib/components/Tabs.svelte';
  import { date, plural } from '$lib/format';
  import { serviceState } from '$lib/labels';
  import { dbtPath } from '$lib/paths';
  import { hub } from '$lib/status.svelte';

  type Problem = { message: string; code?: string; status?: number };

  let analyses = $state<AnalysisSummary[]>([]);
  let id = $state(page.url.searchParams.get('analysis') ?? '');
  let branch = $state('');
  let recipients = $state('');
  let announcement = $state<Announcement | null>(null);
  let sent = $state<AnnouncementSent | null>(null);
  let problem = $state<Problem | null>(null);
  let sending = $state(false);
  let tab = $state('html');
  let loaded = $state(false);
  let confirming = $state(false);
  // Releases already mailed from this page, so a second send says so.
  let announced = $state<string[]>([]);

  const fail = (e: unknown): Problem =>
    e instanceof ApiFailure ? { message: e.message, code: e.code, status: e.status } : { message: message(e) };

  // The newest ticketoverzicht first: it is the one preselected.
  const ordered = $derived([...analyses].sort((a, b) => b.created - a.created));
  const newestId = $derived(ordered[0]?.id ?? '');

  $effect(() => {
    api
      .analyses()
      .then((list) => {
        analyses = list;
        const newest = [...list].sort((a, b) => b.created - a.created)[0];
        if (!id && newest) id = newest.id;
        loaded = true;
      })
      .catch((e) => (problem = fail(e)));
  });

  $effect(() => {
    if (!recipients && hub.status) recipients = hub.status.defaults.recipients.join(', ');
  });

  const current = $derived(analyses.find((a) => a.id === id));
  $effect(() => {
    if (current) branch = current.branch;
  });

  $effect(() => {
    const analysis = id;
    const name = branch;
    announcement = null;
    sent = null;
    if (!analysis) return;
    api
      .announcement(analysis, name)
      .then((a) => (announcement = a))
      .catch((e) => (problem = fail(e)));
  });

  const list = $derived(
    recipients
      .split(/[\s,;]+/)
      .map((r) => r.trim())
      .filter(Boolean),
  );

  const kindText = (a: AnalysisSummary) => (a.kind === 'patch' ? 'Patch' : 'Nieuwe release');
  // What goes along: for a release the selection is what is left out, for a patch what is added.
  const goesAlong = (a: AnalysisSummary) => (a.kind === 'patch' ? a.selected : a.tickets - a.selected);
  const optionText = (a: AnalysisSummary) =>
    `${kindText(a)} ${a.fix_version} · ${a.branch} · gemaakt op ${date(a.created)} · ${plural(goesAlong(a), 'ticket')} ${goesAlong(a) === 1 ? 'gaat' : 'gaan'} mee${a.id === newestId ? ' · nieuwste' : ''}`;

  // A release's overview is not rewritten by a later patch: its mail still lists the patched tickets as left out.
  const laterPatch = $derived(
    current && current.kind !== 'patch'
      ? analyses.some((a) => a.kind === 'patch' && a.branch === current.branch && a.created > current.created)
      : false,
  );
  let copied = $state(false);
  async function copyText() {
    if (!announcement) return;
    await navigator.clipboard.writeText(`${announcement.subject}\n\n${announcement.text}`);
    copied = true;
  }
  $effect(() => {
    void announcement;
    copied = false;
  });

  const totals = $derived({
    included: announcement?.sections.reduce((n, s) => n + s.included.length, 0) ?? 0,
    excluded: announcement?.sections.reduce((n, s) => n + s.excluded.length, 0) ?? 0,
  });
  const smtp = $derived(hub.status ? serviceState(hub.status.smtp, 'smtp') : null);
  const canSend = $derived(!!hub.status?.smtp.ready);
  const key = $derived(`${id}|${branch}`);
  const alreadyAnnounced = $derived(announced.includes(key));

  async function send() {
    confirming = false;
    sending = true;
    problem = null;
    const sentKey = key;
    try {
      sent = await api.announce({ analysis_id: id, branch, recipients: list });
      if (sent.delivery.mode === 'sent' && !announced.includes(sentKey)) announced = [...announced, sentKey];
    } catch (e) {
      problem = fail(e);
    } finally {
      sending = false;
    }
  }
</script>

<div class="page">
  <div>
    <h1>Aankondiging</h1>
    <Stepper {...dbtPath('announce', hub.status)} />
    <p class="muted">
      De aankondiging is de release-mail: één mail per VDP-release, met een sectie per technologie. Voorlopig heeft
      enkel dbt een sectie; de andere technologieën volgen. Het heeft pas zin als de release gemaakt is en normaal gezien
      al live staat.
    </p>
  </div>

  {#if !loaded}
    {#if problem}
      <ProblemCard message={problem.message} code={problem.code} status={problem.status} />
    {:else}
      <p class="card muted">Laden…</p>
    {/if}
  {:else if analyses.length === 0}
    <div class="card">
      <p class="muted">
        Nog niets om aan te kondigen: de dbt-sectie komt uit een ticketoverzicht. Maak eerst een
        <a href="/dbt/release/new">nieuwe release</a> of een <a href="/dbt/release/patch">patch</a>.
      </p>
      {#if problem}<ProblemCard message={problem.message} code={problem.code} status={problem.status} />{/if}
    </div>
  {:else}
    <div class="stack">
      <section class="card">
        <fieldset>
          <legend><span class="kind">dbt</span></legend>
          <label>
            Ticketoverzicht
            <select bind:value={id}>
              {#each ordered as a (a.id)}
                <option value={a.id}>{optionText(a)}</option>
              {/each}
            </select>
            <span class="hint">
              Het nieuwste ticketoverzicht staat vooraf gekozen. De release (DROP) van de mail is die van dit
              ticketoverzicht; wat daar meegaat staat in de mail. Of er van een ticketoverzicht echt een release gemaakt
              is, zie je hier niet: controleer dat bij de stappen hierboven.
            </span>
          </label>
          {#if current?.kind === 'patch'}
            <p class="notice">
              Dit is het ticketoverzicht van een patch: de mail gaat alleen over de tickets die de patch toevoegt, niet
              over de hele release. Voor de hele release kies je het ticketoverzicht "Nieuwe release" van dezelfde DROP.
            </p>
          {:else if laterPatch}
            <p class="notice warn">
              Na dit ticketoverzicht is er een patch gemaakt op {current?.branch}. Tickets die de patch toevoegde, staan
              in deze mail nog bij de tickets die niet meegaan. Kondig de patch apart aan: kies daarvoor het
              ticketoverzicht van de patch.
            </p>
          {/if}
          {#if current}
            <p class="fact">
              <span class="muted">Release branch (staat vast, volgt het ticketoverzicht)</span>
              <code>{current.branch}</code>
            </p>
            <details class="tech">
              <summary>Technische details</summary>
              <p class="mono">ticketoverzicht: {current.id}</p>
            </details>
          {/if}
        </fieldset>
        <p class="hint">Secties voor de andere technologieën volgen later.</p>
        <label>
          Ontvangers
          <textarea rows="3" bind:value={recipients} placeholder="bv. team@example.com, collega@example.com"></textarea>
          <span class="hint">
            Vooraf staat de standaardlijst van de hub. Scheid adressen met een komma. {plural(list.length, 'adres', 'adressen')}.
          </span>
        </label>

        {#if !canSend && smtp}
          <div class="notice warn">
            <p>
              {smtp.text}.
              {#if hub.status?.smtp.check === 'refused'}
                De mailserver heeft de ingestelde gegevens geweigerd.
              {/if}
              <a href="/dbt#integraties">Mail verbinden</a>
            </p>
            {#if smtp.detail}
              <details class="tech">
                <summary>Melding</summary>
                <pre>{smtp.detail}</pre>
              </details>
            {/if}
          </div>
        {:else}
          <p class="hint">
            Verzenden stuurt de mail naar alle ontvangers. Een verzonden mail kan je niet terughalen.
          </p>
          {#if alreadyAnnounced}
            <p class="notice warn">Deze release is in deze sessie al aangekondigd.</p>
          {/if}
          <button
            class:primary={!alreadyAnnounced}
            onclick={() => (confirming = true)}
            disabled={!announcement || list.length === 0 || sending}
          >
            {sending ? 'Verzenden…' : alreadyAnnounced ? 'Opnieuw verzenden…' : 'Aankondiging verzenden…'}
          </button>
        {/if}

        {#if problem}<ProblemCard message={problem.message} code={problem.code} status={problem.status} />{/if}
        {#if sent}
          {#if sent.delivery.mode === 'sent'}
            <p class="notice ok">Verzonden naar {sent.delivery.recipients.join(', ')}.</p>
          {:else}
            <div class="notice warn">
              <p>Niet verzonden: de mail is niet verbonden, dus er is enkel een voorbeeld gemaakt.</p>
              <details class="tech">
                <summary>Melding</summary>
                <pre>{sent.delivery.reason}</pre>
              </details>
            </div>
          {/if}
        {/if}
      </section>

      <section class="card preview">
        {#if announcement}
          <div class="spread">
            <h2>{announcement.subject}</h2>
            <Tabs
              tabs={[
                { id: 'html', label: 'Opgemaakt' },
                { id: 'text', label: 'Tekst' },
              ]}
              bind:active={tab}
              label="Weergave van de mail"
            />
          </div>
          <p class="hint">De mail zelf is in het Engels: zo kennen de ontvangers hem.</p>
          <ul class="sections">
            {#each announcement.sections as section (section.technology)}
              <li>
                <span class="kind">{section.title}</span>
                <code>{section.branch}</code>
                <span class="muted">{section.included.length} gaan mee · {section.excluded.length} gaan niet mee</span>
              </li>
            {/each}
          </ul>
          <div id="panel-html" role="tabpanel" aria-labelledby="tab-html" hidden={tab !== 'html'}>
            <div class="frame">
              <iframe title="Voorbeeld van de aankondiging" srcdoc={announcement.html} sandbox=""></iframe>
            </div>
          </div>
          <div id="panel-text" role="tabpanel" aria-labelledby="tab-text" hidden={tab !== 'text'}>
            <p class="row">
              <button class="small" onclick={copyText}>Kopieer onderwerp en tekst</button>
              <span class="hint" role="status">
                {copied ? 'Gekopieerd: plak het in een mail.' : 'Zonder verbonden mail kan je de tekst zo zelf versturen.'}
              </span>
            </p>
            <pre class="plain">{announcement.text}</pre>
          </div>
        {:else if problem}
          <p class="muted">Er is geen voorbeeld van de mail.</p>
        {:else}
          <p class="muted">Voorbeeld maken…</p>
        {/if}
      </section>
    </div>
  {/if}
</div>

<ConfirmDialog
  bind:open={confirming}
  title={alreadyAnnounced ? 'Aankondiging opnieuw verzenden?' : 'Aankondiging verzenden?'}
  confirmLabel={alreadyAnnounced ? 'Opnieuw verzenden' : 'Verzenden'}
  danger={alreadyAnnounced}
  onconfirm={send}
>
  <p>
    De mail over release <strong>{announcement?.release ?? current?.fix_version ?? ''}</strong> gaat nu naar
    {plural(list.length, 'ontvanger', 'ontvangers')}. Een verzonden mail kan je niet terughalen.
  </p>
  <p>
    In de mail: {plural(totals.included, 'ticket')} gaan mee en {plural(totals.excluded, 'ticket')} gaan niet mee.
  </p>
  {#if alreadyAnnounced}
    <p class="notice warn">Deze release is in deze sessie al aangekondigd. De ontvangers krijgen de mail dan nog een keer.</p>
  {/if}
  <p>Ontvangers:</p>
  <ul>
    {#each list as r (r)}<li>{r}</li>{/each}
  </ul>
</ConfirmDialog>

<style>
  .stack {
    display: grid;
    gap: 1rem;
  }
  .fact {
    display: grid;
    gap: 0.15rem;
    margin: 0;
  }
  .frame {
    overflow-x: auto;
    border: 1px solid var(--border);
    border-radius: var(--radius);
  }
  .preview h2 {
    overflow-wrap: anywhere;
  }
  fieldset {
    border: 1px solid var(--border);
    border-radius: var(--radius);
    display: grid;
    gap: 0.6rem;
    padding: 0.7rem 0.8rem;
    margin: 0;
    min-width: 0;
  }
  legend {
    padding: 0 0.3rem;
  }
  .kind {
    font-size: 0.75rem;
    font-weight: 700;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--info);
    background: var(--info-bg);
    border-radius: 999px;
    padding: 0.15rem 0.6rem;
  }
  .sections {
    list-style: none;
    margin: 0;
    padding: 0;
    display: grid;
    gap: 0.3rem;
  }
  .sections li {
    display: flex;
    gap: 0.5rem;
    align-items: baseline;
    flex-wrap: wrap;
  }
  iframe {
    display: block;
    width: 100%;
    min-width: 820px;
    height: 70vh;
    border: 0;
    background: var(--surface-2);
  }
  pre.plain {
    margin: 0;
    padding: 0.75rem;
    max-height: 70vh;
    overflow: auto;
    background: var(--surface-2);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    font-size: 0.82rem;
    white-space: pre-wrap;
  }
</style>
