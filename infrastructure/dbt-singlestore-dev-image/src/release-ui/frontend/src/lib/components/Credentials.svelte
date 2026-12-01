<script lang="ts">
  // Jira and SMTP: whether they work, where their credentials come from, and a form to save credentials. The form
  // is always available: what is saved here goes before the server's secrets, and removing it returns to them. A token or password the server holds without an account is used with the
  // user's email (the hub decides that too): the line then names that account.
  // Whenever credentials are put in place the hub tries them on their server (Jira: who am I; SMTP: a login, no
  // mail): the line says what the server answered, a refused token is not saved, and "Opnieuw controleren" asks again. The account of both is the email of the git identity commits are made with
  // (the hub decides it, not this form); only the API token or password is typed here. It stays on the server, is
  // cleared after every attempt and never comes back from the hub.
  import { api, message } from '$lib/api/client';
  import type { Readiness } from '$lib/api/types';

  type Service = 'jira' | 'smtp';

  let {
    jira,
    smtp,
    account,
    onChange,
  }: {
    jira: Readiness;
    smtp: Readiness;
    /** The git identity's email (the signed-in person's, else the clone's), or null when there is none yet. */
    account: string | null;
    onChange: () => void;
  } = $props();

  /** Where an Atlassian account creates its API tokens. */
  const ATLASSIAN_API_TOKENS = 'https://id.atlassian.com/manage-profile/security/api-tokens';

  const services: { id: Service; label: string; purpose: string; secret: string }[] = [
    { id: 'jira', label: 'Jira', purpose: 'fix versions, status en personen per ticket', secret: 'API-token' },
    { id: 'smtp', label: 'SMTP', purpose: 'announcements worden gemaild', secret: 'Wachtwoord' },
  ];

  const source: Record<Readiness['credentials'], string> = {
    server: 'credentials uit de server-secrets',
    saved: 'credentials opgeslagen via de UI',
    missing: 'geen credentials',
  };

  /** What the server said when the credentials were last tried on it. */
  const checked: Record<Readiness['check'], string> = {
    accepted: 'gecontroleerd: aanvaard',
    refused: 'gecontroleerd: geweigerd',
    unreachable: 'niet kunnen controleren',
    unchecked: '',
  };

  let open = $state<Service | null>(null);
  let checking = $state<Service | null>(null);
  let busy = $state(false);
  let note = $state<{ service: Service; ok: boolean; text: string } | null>(null);

  // The secret being typed: cleared after every attempt.
  let secret = $state('');

  const readiness = (service: Service) => (service === 'jira' ? jira : smtp);

  function toggle(service: Service) {
    open = open === service ? null : service;
    note = null;
    secret = '';
  }

  async function save(event: SubmitEvent, service: Service) {
    event.preventDefault();
    busy = true;
    try {
      const result =
        service === 'jira'
          ? await api.saveJiraCredentials({ token: secret })
          : await api.saveSmtpCredentials({ password: secret });
      note = {
        service,
        ok: result.ready,
        text: result.ready
          ? result.check === 'accepted'
            ? `Aanvaard en opgeslagen voor ${result.account ?? account}: de hub gebruikt ze vanaf nu.`
            : `Opgeslagen voor ${result.account ?? account}, maar niet gecontroleerd${result.detail ? ` (${result.detail})` : ''}.`
          : (result.detail ?? 'Opgeslagen.'),
      };
      open = null;
      onChange();
    } catch (e) {
      note = { service, ok: false, text: message(e) };
    } finally {
      secret = '';
      busy = false;
    }
  }

  async function check(service: Service) {
    checking = service;
    try {
      const result = await api.checkCredentials(service);
      note = {
        service,
        ok: result.check === 'accepted',
        text:
          result.check === 'accepted'
            ? 'Aanvaard: de credentials werken.'
            : result.check === 'unchecked'
              ? 'Er is niets om te controleren.'
              : (result.detail ?? 'Niet aanvaard.'),
      };
      onChange();
    } catch (e) {
      note = { service, ok: false, text: message(e) };
    } finally {
      checking = null;
    }
  }

  async function forget(service: Service) {
    busy = true;
    try {
      await api.forgetCredentials(service);
      note = { service, ok: true, text: 'De opgeslagen credentials zijn verwijderd.' };
      onChange();
    } catch (e) {
      note = { service, ok: false, text: message(e) };
    } finally {
      busy = false;
    }
  }
</script>

<ul class="integrations">
  {#each services as service (service.id)}
    {@const state = readiness(service.id)}
    <li>
      <div class="line">
        <span class="pill" class:keep={state.ready} class:warn={!state.ready}>{state.ready ? 'klaar' : 'uit'}</span>
        <strong>{service.label}</strong>
        <span class="muted">{state.detail ?? service.purpose}</span>
      </div>
      <div class="line small">
        <span class="muted">
          {source[state.credentials]}{#if state.account} voor {state.account}{/if}{#if checked[state.check]}
            · <span class:refused={state.check === 'refused'}>{checked[state.check]}</span>{/if}
        </span>
        {#if state.credentials !== 'missing'}
          <button class="link" type="button" onclick={() => check(service.id)} disabled={busy || checking !== null}>
            {checking === service.id ? 'Controleren…' : 'Opnieuw controleren'}
          </button>
        {/if}
        <!-- Always there: a token set here goes before the server's, also when the server has one. -->
        <button class="link" type="button" onclick={() => toggle(service.id)} disabled={busy}>
          {open === service.id
            ? 'Annuleren'
            : state.credentials === 'saved'
              ? 'Wijzigen'
              : state.credentials === 'server'
                ? `Eigen ${service.secret.toLowerCase()} instellen`
                : 'Instellen'}
        </button>
        {#if state.credentials === 'saved'}
          <button
            class="link"
            type="button"
            onclick={() => forget(service.id)}
            disabled={busy}
            title="Verwijdert wat hier opgeslagen is; de hub valt terug op de server-secrets, als die er zijn">Verwijderen</button>
        {/if}
      </div>

      {#if open === service.id}
        {#if account}
          <form class="credentials" onsubmit={(event) => save(event, service.id)}>
            <div class="account">
              <span class="muted">Account</span>
              <strong>{account}</strong>
              <span class="hint">je git-identiteit</span>
            </div>
            <label>
              {service.secret}
              <input type="password" bind:value={secret} autocomplete="off" required />
            </label>
            {#if state.credentials === 'server'}
              <p class="hint">
                De server-secrets hebben al credentials voor {service.label}. Wat je hier opslaat gaat voor; met
                “Verwijderen” keer je terug naar die van de server.
              </p>
            {/if}
            {#if service.id === 'jira'}
              <p class="hint">
                Nog geen API-token?
                <a href={ATLASSIAN_API_TOKENS} target="_blank" rel="noopener noreferrer">Maak er een aan bij Atlassian</a>
                (Account settings, Security, API tokens) en plak het hier.
              </p>
            {/if}
            <div class="row">
              <button class="primary" type="submit" disabled={busy}>{busy ? 'Controleren…' : 'Controleren en opslaan'}</button>
              <span class="hint">
                Wordt eerst geprobeerd bij {service.id === 'jira' ? 'Jira' : 'de mailserver'}: wat geweigerd wordt, wordt niet
                opgeslagen. Blijft op de server; de browser krijgt het niet terug.
              </span>
            </div>
          </form>
        {:else}
          <p class="notice warn">
            Stel eerst je git-identiteit in (Wie released er): het {service.label}-account is dat e-mailadres.
          </p>
        {/if}
      {/if}

      {#if note?.service === service.id}
        <p class="notice" class:ok={note.ok} class:error={!note.ok}>{note.text}</p>
      {/if}
    </li>
  {/each}
</ul>

<style>
  .integrations {
    list-style: none;
    margin: 0;
    padding: 0;
    display: grid;
    gap: 0.8rem;
  }
  .line {
    display: flex;
    gap: 0.5rem;
    align-items: baseline;
    flex-wrap: wrap;
  }
  .small {
    font-size: 0.9em;
    padding-left: 0.2rem;
  }
  .credentials {
    display: grid;
    gap: 0.6rem;
    margin-top: 0.5rem;
  }
  .account {
    display: flex;
    gap: 0.5rem;
    align-items: baseline;
    flex-wrap: wrap;
    overflow-wrap: anywhere;
  }
  .credentials .hint {
    margin: 0;
  }
  button.link {
    background: none;
    border: none;
    padding: 0;
    color: var(--primary);
    cursor: pointer;
    text-decoration: underline;
    font: inherit;
  }
  .refused {
    color: var(--revert);
    font-weight: 600;
  }
  button.link:disabled {
    opacity: 0.5;
    cursor: default;
  }
</style>
