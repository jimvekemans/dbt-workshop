<script lang="ts">
  import { api, message } from '$lib/api/client';
  import { hub } from '$lib/status.svelte';
  import ProblemCard from './ProblemCard.svelte';

  /** Shown on request (the hub is signed in by itself, someone wants their own token): a way back. */
  let { oncancel }: { oncancel?: () => void } = $props();

  let token = $state('');
  let error = $state<string | null>(null);
  let busy = $state(false);

  /** GitLab's address, read from the repository URL the hub is set up with (ssh or https form); null when unknown. */
  const gitlab = $derived.by(() => {
    const url = hub.status?.defaults.repo_url ?? '';
    const host = /^[\w.-]+@([^:/]+)[:/]/.exec(url)?.[1] ?? /^https?:\/\/(?:[^@/]+@)?([^/:]+)/.exec(url)?.[1];
    return host ? `https://${host}/-/user_settings/personal_access_tokens` : null;
  });

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    busy = true;
    error = null;
    try {
      await api.signIn(token);
      token = '';
      await hub.refresh();
      oncancel?.();
    } catch (e) {
      error = message(e);
    } finally {
      busy = false;
    }
  }
</script>

<div class="page">
  <form class="card signin" onsubmit={submit}>
    <h1>Aanmelden</h1>
    {#if hub.status?.server_sign_in}
      <div class="notice warn">
        De hub kon zichzelf niet aanmelden met het GitLab-token van de server. Vraag een ontwikkelaar het token te
        vervangen, of meld je hieronder aan met je eigen token.
        <details class="tech">
          <summary>Technische details</summary>
          <p>De server-secrets (<code>GITLAB_PAT</code>) gaven: {hub.status.server_sign_in}</p>
        </details>
      </div>
    {/if}
    <p class="muted">
      Je meldt je aan met een persoonlijk toegangstoken van GitLab. Wijzigingen die de hub maakt, komen dan op jouw naam
      op GitLab. Je hebt daarvoor het recht nodig om naar main en de release branches te schrijven.
    </p>
    <ol class="steps">
      <li>
        Open GitLab{#if gitlab}
          (<a href={gitlab} target="_blank" rel="noopener noreferrer">direct naar de pagina voor tokens</a>){/if}: klik op je
        avatar en kies "Edit profile", daarna "Access tokens".
      </li>
      <li>Kies "Add new token", geef het een naam en een vervaldatum.</li>
      <li>Vink de rechten <code>read_api</code> en <code>write_repository</code> aan.</li>
      <li>Maak het token aan en plak het hieronder. Je ziet het in GitLab maar één keer.</li>
    </ol>
    <p class="hint">Het token blijft alleen in het geheugen van de release hub, tot je afmeldt of de hub herstart.</p>
    <label>
      Persoonlijk toegangstoken
      <input type="password" autocomplete="off" bind:value={token} required />
    </label>
    <div class="row">
      <button class="primary" type="submit" disabled={!token || busy}>{busy ? 'Controleren…' : 'Aanmelden'}</button>
      {#if oncancel}<button type="button" class="ghost" onclick={oncancel} disabled={busy}>Annuleren</button>{/if}
    </div>
    {#if error}<ProblemCard message={error} />{/if}
  </form>
</div>

<style>
  .steps {
    margin: 0;
    padding-left: 1.3rem;
    display: grid;
    gap: 0.3rem;
  }
  .signin {
    max-width: 520px;
    margin: 2rem auto;
  }
</style>
