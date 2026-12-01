<script lang="ts">
  import { ago } from '$lib/format';
  import { hub } from '$lib/status.svelte';
  import { serviceState } from '$lib/labels';

  const status = $derived(hub.status);
  const user = $derived(status?.user ?? null);
  const vsRights = $derived(user?.vaultspeed ?? []);
  const mail = $derived(status ? serviceState(status.smtp, 'smtp') : { ok: false, text: '', detail: null });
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
      Een VDP-release bestaat uit één release per technologie (nu dbt en VaultSpeed) plus één aankondiging voor het
      geheel. Begin bij de technologie waarvoor je een release maakt. De aankondiging komt als laatste.
    </p>
    <p class="muted">Een woord dat je niet kent? Zie de <a href="/woordenlijst">woordenlijst</a>.</p>
  </div>

  {#if !status}
    <p class="muted">{hub.error ?? 'Verbinden met de release hub…'}</p>
  {:else}
    <div class="choices">
      <a class="card choice" href="/dbt">
        <span class="kind">Eerst: per technologie · dbt</span>
        <h2>Een dbt release</h2>
        <p>
          Maak de release branch <code>{status.defaults.branch_prefix}&lt;DROP&gt;</code> aan vanaf
          <code>{status.defaults.source.replace(/^origin\//, '')}</code> (waar de ontwikkelaars samenkomen), laat tickets weg die niet mee
          mogen, maak een patch op een bestaande release en zet ze live op <code>{status.defaults.main.replace(/^origin\//, '')}</code> (de
          productielijn).
        </p>
        <ul class="facts">
          <li>
            {#if status.repo.cloned}
              <span class="pill keep">werkkopie opgehaald</span>
              {#if status.repo.last_fetch}<span class="muted">laatst vernieuwd {ago(status.repo.last_fetch)}</span>{/if}
            {:else}
              <span class="pill warn">nog niet klaar voor gebruik</span>
              <span class="muted">haal eerst de werkkopie op (één klik op de overzichtspagina)</span>
            {/if}
            {#if status.repo.health.length}
              <span class="pill warn">aandacht nodig</span>
              <span class="muted">de werkkopie moet hersteld worden</span>
            {/if}
          </li>
          {#if user}
            <li>
              {#if user.can_release}
                <span class="pill keep">je mag releasen</span>
              {:else}
                <span class="pill warn">alleen lezen</span>
                <span class="muted">je account mag op GitLab niet overschrijven op main en de release branches</span>
              {/if}
            </li>
          {/if}
          {#if status.active_job}<li><span class="pill info">bezig</span> {status.active_job.title}</li>{/if}
        </ul>
        <span class="go">Open dbt →</span>
      </a>

      {#if status.vaultspeed}
        {@const vs = status.vaultspeed}
        <a class="card choice" href="/vaultspeed">
          <span class="kind vs">Eerst: per technologie · VaultSpeed</span>
          <h2>Een VaultSpeed release</h2>
          <p>
            Verzamel zip branches en PML-scripts in een release branch (<code>{vs.release_prefix}&lt;DROP&gt;</code>:
            bij VaultSpeed heet de release branch zo) vanaf <code>{vs.main}</code>, stuur die naar
            {vs.environments.slice(1).join(', ')} en bekijk waar elke zip is uitgerold.
          </p>
          <ul class="facts">
            <li>
              {#if vs.repo.cloned}
                <span class="pill keep">werkkopie opgehaald</span>
                {#if vs.repo.last_fetch}<span class="muted">laatst vernieuwd {ago(vs.repo.last_fetch)}</span>{/if}
              {:else}
                <span class="pill warn">nog niet klaar voor gebruik</span>
                <span class="muted">haal eerst de werkkopie op (één klik op de overzichtspagina)</span>
              {/if}
              {#if vs.repo.health.length}
                <span class="pill warn">aandacht nodig</span>
                <span class="muted">de werkkopie moet hersteld worden</span>
              {/if}
            </li>
            {#if user}
              <li>
                {#if vsPush.length}
                  <span class="pill keep">je mag naar GitLab sturen</span>
                  <span class="muted">{vsPush.join(', ')}</span>
                {:else}
                  <span class="pill warn">alleen lezen</span>
                  <span class="muted">je account mag hier niets naar GitLab sturen</span>
                {/if}
              </li>
            {/if}
            {#if vs.active_job}<li><span class="pill info">bezig</span> {vs.active_job.title}</li>{/if}
          </ul>
          <span class="go">Open VaultSpeed →</span>
        </a>
      {:else}
        <div class="card choice off">
          <span class="kind vs">Per technologie · VaultSpeed</span>
          <h2>VaultSpeed releases staan uit</h2>
          <p class="muted">Een ontwikkelaar kan ze aanzetten in de instellingen van de hub.</p>
        </div>
      {/if}

      <a class="card choice" href="/announce">
        <span class="kind mail">Daarna: voor het geheel</span>
        <h2>Een aankondiging</h2>
        <p>
          Eén mail over de hele VDP-release, met een stuk per technologie. Voorlopig heeft enkel dbt een stuk: de
          tickets die meegaan en de tickets die niet meegaan. Maak ze pas als de releases klaar zijn.
        </p>
        <ul class="facts">
          <li>
            <span class="pill" class:keep={mail.ok} class:warn={!mail.ok}>{mail.ok ? 'mail verbonden' : 'enkel bekijken'}</span>
            <span class="muted">
              {mail.ok
                ? status.smtp.account
                  ? `Je kan de aankondiging versturen, als ${status.smtp.account}.`
                  : 'Je kan de aankondiging versturen.'
                : 'Je kan de aankondiging bekijken, maar niet versturen: de mail is nog niet verbonden.'}
            </span>
          </li>
          <li>
            <span class="muted">
              {status.defaults.recipients.length
                ? `${status.defaults.recipients.length} standaardontvanger${status.defaults.recipients.length === 1 ? '' : 's'}`
                : 'geen standaardontvangers ingesteld'}
            </span>
          </li>
        </ul>
        <span class="go">Open de aankondiging →</span>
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
