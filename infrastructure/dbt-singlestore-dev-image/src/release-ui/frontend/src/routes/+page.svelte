<script lang="ts">
  import { ago } from '$lib/format';
  import { hub } from '$lib/status.svelte';

  const status = $derived(hub.status);
  const user = $derived(status?.user ?? null);
  const vsRights = $derived(user?.vaultspeed ?? []);
  // Zip branches are VaultSpeed's own: the tools never write them, so they are not listed.
  const vsPush = $derived(
    vsRights
      .filter((r) => r.push && r.branch !== `${status?.vaultspeed?.zip_prefix ?? 'release/'}*`)
      .map((r) => r.branch),
  );
</script>

<div class="page home">
  <div class="intro">
    <h1>Wat ga je doen?</h1>
    <p class="muted">
      Releasen loopt via deze hub, per technologie op een eigen clone van haar repository. De announcement is er één
      voor de hele release.
    </p>
  </div>

  {#if !status}
    <p class="muted">{hub.error ?? 'Verbinden met de release hub…'}</p>
  {:else}
    <div class="choices">
      <a class="card choice" href="/dbt">
        <span class="kind">dbt</span>
        <h2>Een dbt release</h2>
        <p>
          Maak <code>{status.defaults.branch_prefix}&lt;DROP&gt;</code> aan vanaf <code>{status.defaults.source}</code>:
          reverts wat buiten scope valt, patcht en promote naar <code>{status.defaults.main}</code>.
        </p>
        <ul class="facts">
          <li>
            <span class="pill" class:keep={status.repo.cloned} class:warn={!status.repo.cloned}>
              {status.repo.cloned ? 'gecloned' : 'niet gecloned'}
            </span>
            {#if status.repo.last_fetch}<span class="muted">laatste fetch {ago(status.repo.last_fetch)}</span>{/if}
            {#if status.repo.health.length}<span class="pill warn">aandacht nodig</span>{/if}
          </li>
          {#if user}
            <li>
              {#if user.can_release}
                <span class="pill keep">je mag releasen</span>
              {:else}
                <span class="pill warn">read only</span>
                <span class="muted">{user.reasons[0]}</span>
              {/if}
            </li>
          {/if}
          {#if status.active_job}<li><span class="pill info">bezig</span> {status.active_job.title}</li>{/if}
        </ul>
        <span class="go">Open de dbt hub →</span>
      </a>

      {#if status.vaultspeed}
        {@const vs = status.vaultspeed}
        <a class="card choice" href="/vaultspeed">
          <span class="kind vs">VaultSpeed</span>
          <h2>Een VaultSpeed release</h2>
          <p>
            Verzamel generation zips en PML-scripts in <code>{vs.release_prefix}&lt;DROP&gt;</code> vanaf
            <code>{vs.main}</code>, merge die in {vs.environments.slice(1).join(', ')} en bekijk waar elke zip
            gedeployed is.
          </p>
          <ul class="facts">
            <li>
              <span class="pill" class:keep={vs.repo.cloned} class:warn={!vs.repo.cloned}>
                {vs.repo.cloned ? 'gecloned' : 'niet gecloned'}
              </span>
              {#if vs.repo.last_fetch}<span class="muted">laatste fetch {ago(vs.repo.last_fetch)}</span>{/if}
              {#if vs.repo.health.length}<span class="pill warn">aandacht nodig</span>{/if}
            </li>
            {#if user}
              <li>
                {#if vsPush.length}
                  <span class="pill keep">je mag pushen</span>
                  <span class="muted">{vsPush.join(', ')}</span>
                {:else}
                  <span class="pill warn">read only</span>
                  <span class="muted">{vsRights.find((r) => r.reason)?.reason ?? 'geen push-rechten'}</span>
                {/if}
              </li>
            {/if}
            {#if vs.active_job}<li><span class="pill info">bezig</span> {vs.active_job.title}</li>{/if}
          </ul>
          <span class="go">Open de VaultSpeed hub →</span>
        </a>
      {:else}
        <div class="card choice off">
          <span class="kind vs">VaultSpeed</span>
          <h2>VaultSpeed releases staan uit</h2>
          <p class="muted">Zet ze aan met <code>[release_hub.vaultspeed] enabled = true</code>.</p>
        </div>
      {/if}

      <a class="card choice" href="/announce">
        <span class="kind mail">Announcement</span>
        <h2>Een release announcement</h2>
        <p>
          Mail één overzicht van de VDP-release, met een sectie per technologie. Voorlopig heeft enkel dbt een sectie
          (de tickets die een analyse meeneemt en uitsluit); de andere volgen.
        </p>
        <ul class="facts">
          <li>
            <span class="pill" class:keep={status.smtp.ready} class:warn={!status.smtp.ready}>
              {status.smtp.ready ? 'mail klaar' : 'enkel voorbeeld'}
            </span>
            {#if status.smtp.ready}
              {#if status.smtp.account}<span class="muted">als {status.smtp.account}</span>{/if}
            {:else}
              <span class="muted">{status.smtp.detail ?? 'SMTP is niet geconfigureerd'}</span>
            {/if}
          </li>
          <li>
            <span class="muted">
              {status.defaults.recipients.length
                ? `${status.defaults.recipients.length} standaardontvanger${status.defaults.recipients.length === 1 ? '' : 's'}`
                : 'geen standaardontvangers ingesteld'}
            </span>
          </li>
        </ul>
        <span class="go">Open de announcement →</span>
      </a>
    </div>
  {/if}
</div>

<style>
  .home {
    max-width: 1240px;
  }
  .intro {
    text-align: center;
    margin: 1.5rem 0 0.5rem;
  }
  .intro h1 {
    font-size: 1.8rem;
  }
  .choices {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 300px), 1fr));
    gap: 1.25rem;
  }
  .choice {
    display: grid;
    align-content: start;
    gap: 0.7rem;
    text-decoration: none;
    color: inherit;
    padding: 1.4rem;
    border-width: 2px;
    transition:
      border-color 120ms ease,
      transform 120ms ease;
  }
  a.choice:hover,
  a.choice:focus-visible {
    border-color: var(--primary);
    transform: translateY(-2px);
  }
  .choice.off {
    opacity: 0.7;
  }
  .choice h2 {
    margin: 0;
    font-size: 1.35rem;
  }
  .choice p {
    margin: 0;
  }
  .kind {
    justify-self: start;
    font-size: 0.75rem;
    font-weight: 700;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--info);
    background: var(--info-bg);
    border-radius: 999px;
    padding: 0.15rem 0.6rem;
  }
  .kind.vs {
    color: var(--emergency);
    background: var(--emergency-bg);
  }
  .kind.mail {
    color: var(--keep);
    background: var(--keep-bg);
  }
  .facts {
    list-style: none;
    margin: 0;
    padding: 0;
    display: grid;
    gap: 0.35rem;
    font-size: 0.9rem;
  }
  .facts li {
    display: flex;
    gap: 0.5rem;
    align-items: baseline;
    flex-wrap: wrap;
  }
  .go {
    font-weight: 600;
    color: var(--primary);
  }
</style>
