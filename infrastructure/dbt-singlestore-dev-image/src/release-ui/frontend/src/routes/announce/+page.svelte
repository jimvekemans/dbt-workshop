<script lang="ts">
  import { page } from '$app/state';
  import { api, message } from '$lib/api/client';
  import type { AnalysisSummary, Announcement, AnnouncementSent } from '$lib/api/types';
  import { date } from '$lib/format';
  import { hub } from '$lib/status.svelte';

  let analyses = $state<AnalysisSummary[]>([]);
  let id = $state(page.url.searchParams.get('analysis') ?? '');
  let branch = $state('');
  let recipients = $state('');
  let announcement = $state<Announcement | null>(null);
  let sent = $state<AnnouncementSent | null>(null);
  let error = $state<string | null>(null);
  let sending = $state(false);
  let tab = $state<'html' | 'text'>('html');
  let loaded = $state(false);

  $effect(() => {
    api
      .analyses()
      .then((list) => {
        analyses = list;
        if (!id && list[0]) id = list[0].id;
        loaded = true;
      })
      .catch((e) => (error = message(e)));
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
      .catch((e) => (error = message(e)));
  });

  const list = $derived(
    recipients
      .split(/[\s,;]+/)
      .map((r) => r.trim())
      .filter(Boolean),
  );

  async function send() {
    sending = true;
    error = null;
    try {
      sent = await api.announce({ analysis_id: id, branch, recipients: list });
    } catch (e) {
      error = message(e);
    } finally {
      sending = false;
    }
  }
</script>

<div class="page">
  <div>
    <h1>Release announcement</h1>
    <p class="muted">
      Eén mail per VDP-release, met een sectie per technologie. Voorlopig heeft enkel dbt een sectie; de andere
      technologieën volgen.
    </p>
  </div>

  {#if !loaded}
    <p class="card muted">{error ?? 'Laden…'}</p>
  {:else if analyses.length === 0}
    <div class="card">
      <p class="muted">
        Nog niets om aan te kondigen: de dbt-sectie komt uit een analyse. Analyseer eerst een
        <a href="/dbt/release/new">nieuwe release</a> of een <a href="/dbt/release/patch">patch</a>.
      </p>
      {#if error}<p class="notice error">{error}</p>{/if}
    </div>
  {:else}
    <div class="layout">
      <section class="card">
        <fieldset>
          <legend><span class="kind">dbt</span></legend>
          <label>
            Analyse
            <select bind:value={id}>
              {#each analyses as a (a.id)}
                <option value={a.id}>{a.kind} {a.fix_version} · {a.branch} · {date(a.created)} ({a.id})</option>
              {/each}
            </select>
            <span class="hint">De release (DROP) van de mail is die van deze analyse; haar selectie bepaalt wat inbegrepen is.</span>
          </label>
          <label>
            Release branch
            <input class="mono" bind:value={branch} />
          </label>
        </fieldset>
        <p class="hint">Secties voor de andere technologieën volgen later.</p>
        <label>
          Ontvangers
          <textarea rows="3" bind:value={recipients} placeholder="team@example.com, …"></textarea>
          <span class="hint">{list.length} {list.length === 1 ? 'adres' : 'adressen'}</span>
        </label>
        {#if hub.status && !hub.status.smtp.ready}
          <p class="notice warn">
            {#if hub.status.smtp.check === 'refused'}
              De mailserver weigert de SMTP-credentials ({hub.status.smtp.detail}): verzenden zal mislukken.
            {:else}
              SMTP is niet geconfigureerd ({hub.status.smtp.detail}): verzenden toont enkel het voorbeeld.
            {/if}
          </p>
        {/if}
        <button class="primary" onclick={send} disabled={!announcement || list.length === 0 || sending}>
          {sending ? 'Verzenden…' : 'Announcement verzenden'}
        </button>
        {#if error}<p class="notice error">{error}</p>{/if}
        {#if sent}
          {#if sent.delivery.mode === 'sent'}
            <p class="notice ok">Verzonden naar {sent.delivery.recipients.join(', ')}.</p>
          {:else}
            <p class="notice warn">Niet verzonden: {sent.delivery.reason}.</p>
          {/if}
        {/if}
      </section>

      <section class="card preview">
        {#if announcement}
          <div class="spread">
            <h2>{announcement.subject}</h2>
            <div class="row" role="tablist">
              <button class="small" role="tab" aria-selected={tab === 'html'} class:primary={tab === 'html'} onclick={() => (tab = 'html')}>HTML</button>
              <button class="small" role="tab" aria-selected={tab === 'text'} class:primary={tab === 'text'} onclick={() => (tab = 'text')}>Tekst</button>
            </div>
          </div>
          <ul class="sections">
            {#each announcement.sections as section (section.technology)}
              <li>
                <span class="kind">{section.title}</span>
                <code>{section.branch}</code>
                <span class="muted">{section.included.length} inbegrepen · {section.excluded.length} uitgesloten</span>
              </li>
            {/each}
          </ul>
          {#if tab === 'html'}
            <iframe title="Voorbeeld van de announcement" srcdoc={announcement.html} sandbox=""></iframe>
          {:else}
            <pre>{announcement.text}</pre>
          {/if}
        {:else}
          <p class="muted">Renderen…</p>
        {/if}
      </section>
    </div>
  {/if}
</div>

<style>
  .layout {
    display: grid;
    grid-template-columns: minmax(280px, 360px) 1fr;
    gap: 1rem;
    align-items: start;
  }
  @media (max-width: 900px) {
    .layout {
      grid-template-columns: 1fr;
    }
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
    width: 100%;
    height: 70vh;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--surface-2);
  }
  pre {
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
