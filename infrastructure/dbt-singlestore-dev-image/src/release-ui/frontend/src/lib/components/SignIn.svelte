<script lang="ts">
  import { api, message } from '$lib/api/client';
  import { hub } from '$lib/status.svelte';

  /** Shown on request (the hub is signed in by itself, someone wants their own token): a way back. */
  let { oncancel }: { oncancel?: () => void } = $props();

  let token = $state('');
  let error = $state<string | null>(null);
  let busy = $state(false);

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
      <p class="notice warn">
        De hub kon zichzelf niet aanmelden met de GitLab-token uit de server-secrets (<code>GITLAB_PAT</code>):
        {hub.status.server_sign_in}. Vervang de token in de secrets en herstart de hub, of meld je hieronder aan met je
        eigen token.
      </p>
    {/if}
    <p class="muted">
      Gebruik een persoonlijke GitLab access token met de scopes <code>read_api</code> en <code>write_repository</code>.
      Releases worden als jijzelf gepusht, dus enkel wie mag force-pushen naar main en de release branches kan releasen.
      De token blijft enkel in het geheugen van de release hub, tot je afmeldt of de hub herstart.
    </p>
    <label>
      Persoonlijke access token
      <input type="password" autocomplete="off" bind:value={token} required />
    </label>
    <div class="row">
      <button class="primary" type="submit" disabled={!token || busy}>{busy ? 'Controleren…' : 'Aanmelden'}</button>
      {#if oncancel}<button type="button" class="ghost" onclick={oncancel} disabled={busy}>Annuleren</button>{/if}
    </div>
    {#if error}<p class="notice error">{error}</p>{/if}
  </form>
</div>

<style>
  .signin {
    max-width: 520px;
    margin: 2rem auto;
  }
</style>
