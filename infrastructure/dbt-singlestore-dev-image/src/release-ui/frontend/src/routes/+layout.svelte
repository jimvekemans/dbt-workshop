<script lang="ts">
  import '../app.css';
  import { page } from '$app/state';
  import { api, onUnauthorized } from '$lib/api/client';
  import SignIn from '$lib/components/SignIn.svelte';
  import { hub } from '$lib/status.svelte';

  onUnauthorized(() => void hub.refresh());

  async function signOut() {
    await api.signOut().catch(() => undefined);
    await hub.refresh();
  }

  let { children } = $props();

  // The hub signed in by itself (a GitLab token in the server's secrets): signing in with a token of one's own stays
  // possible, on request.
  let ownSignIn = $state(false);

  const status = $derived(hub.status);

  const dbtLinks = [
    { href: '/dbt', label: 'dbt hub' },
    { href: '/dbt/release/new', label: 'Nieuwe release' },
    { href: '/dbt/release/patch', label: 'Patch release' },
    { href: '/dbt/release/promote', label: 'Promote' },
  ];
  // The announcement covers the whole VDP release (a section per technology), so it is not a page of one side.
  const announceLink = { href: '/announce', label: 'Announcement' };
  const vsLinks = [
    { href: '/vaultspeed', label: 'VaultSpeed hub' },
    { href: '/vaultspeed/release', label: 'Bouw een release' },
    { href: '/vaultspeed/merge', label: 'Naar een omgeving' },
    { href: '/vaultspeed/branches', label: 'Branch fixen of resetten' },
    { href: '/vaultspeed/cleanup', label: 'Opruimen' },
  ];
  const side = $derived(
    page.url.pathname.startsWith('/vaultspeed') ? 'vaultspeed' : page.url.pathname.startsWith('/dbt') ? 'dbt' : 'home',
  );
  const links = $derived(
    side === 'vaultspeed'
      ? [{ href: '/', label: 'Home' }, ...vsLinks, announceLink]
      : side === 'dbt'
        ? [{ href: '/', label: 'Home' }, ...dbtLinks, announceLink]
        : [
            ...(page.url.pathname === '/' ? [] : [{ href: '/', label: 'Home' }]),
            { href: '/dbt', label: 'dbt' },
            { href: '/vaultspeed', label: 'VaultSpeed' },
            announceLink,
          ],
  );
  const readOnly = $derived(
    !status?.user
      ? false
      : side === 'vaultspeed'
        ? !(status.user.vaultspeed ?? []).some((r) => r.push)
        : !status.user.can_release,
  );
  const running = $derived(
    side === 'vaultspeed' ? status?.vaultspeed?.active_job : side === 'dbt' ? status?.active_job : null,
  );

  $effect(() => {
    void hub.refresh();
    const timer = setInterval(() => void hub.refresh(), 15000);
    return () => clearInterval(timer);
  });

</script>

<header class="top">
  <div class="inner bar">
    <a class="brand" href="/">
      <img src="/favicon.svg" alt="" width="28" height="28" />
      <span>Release Manager</span>
    </a>
    <div class="indicators">
      {#if status?.user}
        <span class="user" title={readOnly ? status.user.reasons.join('\n') || 'Geen push-rechten hier' : 'Mag releasen'}>
          {status.user.name}{readOnly ? ' (read only)' : ''}
          {#if status.server_user}
            <span
              class="via"
              title="De hub is zelf aangemeld met de GitLab-token uit de server-secrets (GITLAB_PAT): niemand hoeft een token in te geven, en iedereen die deze hub bereikt werkt als {status.user.name}."
            >via server-token</span>
            <button
              class="small ghost signout"
              onclick={() => (ownSignIn = true)}
              title="Meld je aan met je eigen GitLab-token in plaats van die van de server">Eigen token…</button>
          {:else}
            <button class="small ghost signout" onclick={signOut}>Afmelden</button>
          {/if}
        </span>
      {/if}
      {#if status && side === 'vaultspeed' && status.vaultspeed}
        <span class="dot" class:on={status.vaultspeed.repo.cloned} title={status.vaultspeed.repo.cloned ? `Clone: ${status.vaultspeed.repo.dir}` : 'Niet gecloned'}>repo</span>
        <span class="dot" class:on={status.jira.ready} title={status.jira.detail ?? 'Jira geconfigureerd'}>Jira</span>
      {:else if status}
        <span class="dot" class:on={status.repo.cloned} title={status.repo.cloned ? `Clone: ${status.repo.dir}` : 'Niet gecloned'}>repo</span>
        <span class="dot" class:on={status.jira.ready} title={status.jira.detail ?? 'Jira geconfigureerd'}>Jira</span>
        <span class="dot" class:on={status.smtp.ready} title={status.smtp.detail ?? 'SMTP geconfigureerd'}>SMTP</span>
      {/if}
    </div>
  </div>
  <!-- The tabs have a row of their own: next to the brand and the indicators they did not fit and wrapped one by one. -->
  <nav aria-label="Hoofdmenu">
    <div class="inner tabs">
      {#each links as link (link.href)}
        <a href={link.href} aria-current={page.url.pathname === link.href ? 'page' : undefined}>{link.label}</a>
      {/each}
    </div>
  </nav>
</header>

{#if hub.error}
  <div class="banner error" role="alert">{hub.error}</div>
{:else if running}
  <div class="banner" role="status">
    Bezig: <strong>{running.title}</strong> — andere git-acties op deze repository wachten tot dit klaar is.
  </div>
{/if}

<main>
  {#if status?.auth === 'gitlab' && !status.user}
    <SignIn />
  {:else if ownSignIn && status?.server_user}
    <SignIn oncancel={() => (ownSignIn = false)} />
  {:else}
    {@render children()}
  {/if}
</main>

<footer class="flanders">
  <div class="inner">
    <span>Release Manager · INTEL-team · VDAB</span>
    <a href="https://www.vlaanderen.be/" target="_blank" rel="noopener noreferrer">
      <img src="https://cdn.vdab.be/img/logos/vlaanderen-logo.svg" alt="" height="28" />
      Dit is een officiële website van de Vlaamse overheid
    </a>
  </div>
</footer>

<style>
  :global(body) {
    min-height: 100vh;
    display: flex;
    flex-direction: column;
  }
  main {
    flex: 1;
  }
  .top {
    background: var(--brand);
    color: #fff;
  }
  .inner {
    max-width: 1300px;
    margin: 0 auto;
    padding: 0 1.5rem;
    display: flex;
    align-items: stretch;
    gap: 1.5rem;
    flex-wrap: wrap;
  }
  .bar {
    align-items: center;
    justify-content: space-between;
    row-gap: 0;
  }
  .brand {
    display: flex;
    align-items: center;
    gap: 0.6rem;
    color: #fff;
    text-decoration: none;
    font-weight: 700;
    font-size: 1.25rem;
    letter-spacing: -0.01em;
    padding: 0.6rem 0;
  }
  .brand img {
    border-radius: 0.35rem;
  }
  /* One row of tabs, whatever the side: it scrolls sideways on a narrow window instead of wrapping. The dark line below
     the header is the nav's inset shadow, so the current tab's white underline can cover it without leaving the row. */
  nav {
    background: rgb(0 68 117 / 0.22);
    box-shadow: inset 0 -4px 0 var(--brand-dark);
  }
  .tabs {
    flex-wrap: nowrap;
    gap: 0;
    /* A tab's text lines up with the brand above it. */
    padding: 0 0.5rem;
    overflow-x: auto;
    scrollbar-width: none;
  }
  .tabs::-webkit-scrollbar {
    display: none;
  }
  nav a {
    color: #fff;
    text-decoration: none;
    padding: 0.55rem 1rem calc(0.55rem - 4px);
    display: flex;
    align-items: center;
    border-bottom: 4px solid transparent;
    font-weight: 500;
    white-space: nowrap;
    flex: none;
  }
  nav a:hover {
    background: rgb(0 68 117 / 0.35);
  }
  nav a[aria-current='page'] {
    background: rgb(0 68 117 / 0.45);
    border-bottom-color: #fff;
    font-weight: 700;
  }
  .indicators {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.2rem 0.9rem;
    padding: 0.3rem 0;
    font-size: 0.85rem;
    color: #fff;
  }
  .user {
    display: inline-flex;
    align-items: center;
    gap: 0.3rem;
    color: #fff;
  }
  .via {
    font-size: 0.75rem;
    border: 1px solid rgb(255 255 255 / 0.6);
    border-radius: 999px;
    padding: 0.05rem 0.5rem;
    cursor: help;
  }
  .signout {
    color: #fff;
    border-color: transparent;
  }
  .signout:hover:not(:disabled) {
    background: rgb(0 68 117 / 0.45);
  }
  .dot::before {
    content: '';
    display: inline-block;
    width: 0.55rem;
    height: 0.55rem;
    border-radius: 50%;
    margin-right: 0.35rem;
    background: #ff8a8a;
    box-shadow: 0 0 0 2px rgb(255 255 255 / 0.85);
  }
  .dot.on::before {
    background: #7eba19;
  }
  .banner {
    background: var(--info-bg);
    color: var(--info);
    text-align: center;
    padding: 0.5rem 1rem;
    font-size: 0.9rem;
  }
  .banner.error {
    background: var(--revert-bg);
    color: var(--revert);
  }
  .flanders {
    background: var(--surface);
    border-top: 1px solid var(--border);
    font-size: 0.85rem;
    color: var(--muted);
  }
  .flanders .inner {
    padding-top: 0.9rem;
    padding-bottom: 0.9rem;
    align-items: center;
    justify-content: space-between;
  }
  .flanders a {
    display: inline-flex;
    align-items: center;
    gap: 0.6rem;
    color: var(--muted);
    text-decoration: none;
  }
  .flanders a:hover {
    text-decoration: underline;
  }
</style>
