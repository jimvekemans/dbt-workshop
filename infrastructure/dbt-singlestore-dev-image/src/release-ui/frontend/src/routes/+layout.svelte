<script lang="ts">
  import '../app.css';
  import { page } from '$app/state';
  import { api, onUnauthorized } from '$lib/api/client';
  import SignIn from '$lib/components/SignIn.svelte';
  import { hub } from '$lib/status.svelte';
  import { serviceState } from '$lib/labels';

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
    { href: '/dbt', label: 'dbt: overzicht' },
    { href: '/dbt/release/new', label: 'Nieuwe release' },
    { href: '/dbt/release/patch', label: 'Patch' },
    { href: '/dbt/release/promote', label: 'Live zetten' },
  ];
  // The announcement covers the whole VDP release (a section per technology), so it is not a page of one side.
  const announceLink = { href: '/announce', label: 'Aankondiging' };
  const glossaryLink = { href: '/woordenlijst', label: 'Woordenlijst' };
  const vsLinks = [
    { href: '/vaultspeed', label: 'VaultSpeed: overzicht' },
    { href: '/vaultspeed/release', label: 'Release samenstellen' },
    { href: '/vaultspeed/merge', label: 'Naar een omgeving' },
    { href: '/vaultspeed/cleanup', label: 'Opruimen' },
    { href: '/vaultspeed/branches', label: 'Voor ontwikkelaars' },
  ];
  const side = $derived(
    page.url.pathname.startsWith('/vaultspeed') ? 'vaultspeed' : page.url.pathname.startsWith('/dbt') ? 'dbt' : 'home',
  );
  const links = $derived(
    side === 'vaultspeed'
      ? [{ href: '/', label: 'Home' }, ...vsLinks, announceLink, glossaryLink]
      : side === 'dbt'
        ? [{ href: '/', label: 'Home' }, ...dbtLinks, announceLink, glossaryLink]
        : [
            ...(page.url.pathname === '/' ? [] : [{ href: '/', label: 'Home' }]),
            { href: '/dbt', label: 'dbt' },
            { href: '/vaultspeed', label: 'VaultSpeed' },
            announceLink,
            glossaryLink,
          ],
  );

  const suffix = 'Release Manager';
  const titles: Record<string, string> = {
    '/': suffix,
    '/dbt': `Overzicht · dbt · ${suffix}`,
    '/dbt/release/new': `Nieuwe release · dbt · ${suffix}`,
    '/dbt/release/patch': `Patch · dbt · ${suffix}`,
    '/dbt/release/promote': `Live zetten · dbt · ${suffix}`,
    '/dbt/announce': `Aankondiging · ${suffix}`,
    '/announce': `Aankondiging · ${suffix}`,
    '/vaultspeed': `Overzicht · VaultSpeed · ${suffix}`,
    '/vaultspeed/release': `Release samenstellen · VaultSpeed · ${suffix}`,
    '/vaultspeed/merge': `Naar een omgeving · VaultSpeed · ${suffix}`,
    '/vaultspeed/cleanup': `Opruimen · VaultSpeed · ${suffix}`,
    '/vaultspeed/branches': `Voor ontwikkelaars · VaultSpeed · ${suffix}`,
    '/woordenlijst': `Woordenlijst · ${suffix}`,
  };
  const title = $derived(titles[page.url.pathname.replace(/(.)\/$/, '$1')] ?? suffix);

  // The three things every page needs: the work copy of this side, Jira and the mail. Each links to where it is fixed.
  const items = $derived.by(() => {
    if (!status) return [];
    const vs = side === 'vaultspeed' && status.vaultspeed ? status.vaultspeed : null;
    const cloned = vs ? vs.repo.cloned : status.repo.cloned;
    const jira = serviceState(status.jira, 'jira');
    const mail = serviceState(status.smtp, 'smtp');
    return [
      {
        key: 'werkkopie',
        label: 'werkkopie',
        href: vs ? '/vaultspeed#werkkopie' : '/dbt#werkkopie',
        ok: cloned,
        text: cloned ? 'De werkkopie is opgehaald' : 'De werkkopie is nog niet opgehaald',
        detail: null as string | null,
      },
      { key: 'jira', label: 'Jira', href: '/dbt#integraties', ...jira },
      { key: 'mail', label: 'mail', href: '/dbt#integraties', ...mail },
    ];
  });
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

<svelte:head><title>{title}</title></svelte:head>

<a class="skip" href="#inhoud">Naar de inhoud</a>

<header class="top">
  <div class="inner bar">
    <a class="brand" href="/">
      <img src="/favicon.svg" alt="" width="28" height="28" />
      <span>Release Manager</span>
    </a>
    <div class="indicators">
      {#if status?.user}
        <span class="user">
          {status.user.name}
          {#if readOnly}
            <button type="button" class="ro" title={status.user.reasons.join('\n') || undefined}>
              (alleen lezen)
              <span class="why">
                Je account mag hier niets naar GitLab sturen.
                {#if status.user.reasons.length}Technisch: {status.user.reasons.join('; ')}{/if}
              </span>
            </button>
          {/if}
          {#if status.server_user}
            <span
              class="via"
              title="De hub is zelf aangemeld met de GitLab-token uit de server-secrets (GITLAB_PAT): niemand hoeft een token in te geven, en iedereen die deze hub bereikt werkt als {status.user.name}."
            >via server-token</span>
            <button
              class="small ghost signout"
              onclick={() => (ownSignIn = true)}
              title="Meld je aan met je eigen GitLab-token in plaats van die van de server">Met eigen token aanmelden…</button>
          {:else}
            <button class="small ghost signout" onclick={signOut}>Afmelden</button>
          {/if}
        </span>
      {/if}
      {#each items as item (item.key)}
        <a class="status" href={item.href} title={item.text}>
          <span class="dot" class:on={item.ok} aria-hidden="true"></span>
          {item.label}
          <span class="sr-only">: {item.text}</span>
        </a>
      {/each}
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
    Bezig: <strong>{running.title}</strong> — andere taken op deze repository wachten tot dit klaar is.
  </div>
{/if}

<main id="inhoud" tabindex="-1">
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
  /* A darker chip behind the small text keeps it readable on the brand blue. */
  .status {
    display: inline-flex;
    align-items: center;
    gap: 0.35rem;
    color: #fff;
    text-decoration: none;
    background: rgb(0 68 117 / 0.5);
    border-radius: 999px;
    padding: 0.1rem 0.6rem;
  }
  .status:hover {
    background: rgb(0 68 117 / 0.7);
    text-decoration: underline;
  }
  .dot {
    display: inline-block;
    width: 0.55rem;
    height: 0.55rem;
    border-radius: 50%;
    background: #ff8a8a;
    box-shadow: 0 0 0 2px rgb(255 255 255 / 0.85);
  }
  .dot.on {
    background: #7eba19;
  }
  /* The reason a person is read-only shows on hover or keyboard focus; the title and screen readers have it too. */
  .ro {
    position: relative;
    cursor: help;
    min-height: 0;
    padding: 0;
    border: none;
    background: none;
    color: inherit;
    font-weight: 400;
    text-decoration: underline dotted;
    white-space: normal;
  }
  .ro:hover:not(:disabled) {
    background: none;
  }
  .ro .why {
    display: none;
    position: absolute;
    top: 100%;
    left: 0;
    z-index: 10;
    width: max-content;
    max-width: min(22rem, 80vw);
    margin-top: 0.3rem;
    padding: 0.5rem 0.7rem;
    background: var(--surface);
    color: var(--text);
    text-align: left;
    text-decoration: none;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius);
    box-shadow: var(--shadow-lg);
  }
  .ro:hover .why,
  .ro:focus .why {
    display: block;
  }
  .skip {
    position: absolute;
    left: 0.5rem;
    top: -4rem;
    z-index: 100;
    background: var(--surface);
    color: var(--link);
    padding: 0.5rem 0.9rem;
    border-radius: var(--radius);
    box-shadow: var(--shadow-lg);
  }
  .skip:focus {
    top: 0.5rem;
  }
  main:focus {
    outline: none;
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
