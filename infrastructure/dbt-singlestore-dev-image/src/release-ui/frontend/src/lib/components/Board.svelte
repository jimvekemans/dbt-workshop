<script lang="ts">
  import { api, message } from '$lib/api/client';
  import type { AnalysisView, TicketEntry } from '$lib/api/types';
  import { commitDate, plural, short } from '$lib/format';
  import { hub } from '$lib/status.svelte';
  import { haystack, needsAttention } from '$lib/steps';
  import Lane from './Lane.svelte';
  import ProblemCard from './ProblemCard.svelte';
  import TicketCard from './TicketCard.svelte';

  let { view = $bindable() }: { view: AnalysisView } = $props();

  const release = $derived(view.analysis.request.kind === 'release');
  const selected = $derived(new Set(view.selection));

  let text = $state('');
  let status = $state('');
  let component = $state('');
  let assignee = $state('');
  let attention = $state(false);
  let saving = $state(false);
  let error = $state<string | null>(null);

  const tickets = $derived(view.analysis.tickets);
  const options = $derived({
    status: [...new Set(tickets.map((t) => t.jira?.status).filter((s): s is string => !!s))].sort(),
    component: [...new Set(tickets.flatMap((t) => t.jira?.components ?? []))].sort(),
    assignee: [...new Set(tickets.map((t) => t.jira?.assignee).filter((s): s is string => !!s))].sort(),
  });

  function visible(t: TicketEntry) {
    const needle = text.trim().toLowerCase();
    return (
      (!needle || haystack(t).includes(needle)) &&
      (!status || t.jira?.status === status) &&
      (!component || (t.jira?.components ?? []).includes(component)) &&
      (!assignee || t.jira?.assignee === assignee) &&
      (!attention || needsAttention(t))
    );
  }

  const selectable = $derived(tickets.filter((t) => t.selectable));
  const chosen = $derived(selectable.filter((t) => selected.has(t.id)));
  const others = $derived(selectable.filter((t) => !selected.has(t.id)));
  const fixed = $derived(tickets.filter((t) => !t.selectable));
  const flagged = $derived(selectable.filter(needsAttention).length);
  const changed = $derived(
    selectable.some((t) => t.selected_by_default !== selected.has(t.id)),
  );

  async function save(selection: string[]) {
    saving = true;
    error = null;
    try {
      view = await api.select(view.id, selection, view.version);
    } catch (e) {
      error = message(e);
    } finally {
      saving = false;
    }
  }

  function set(id: string, on: boolean) {
    if (selected.has(id) === on) return;
    const next = new Set(selected);
    if (on) next.add(id);
    else next.delete(id);
    void save([...next]);
  }

  const reset = () =>
    save(selectable.filter((t) => t.selected_by_default).map((t) => t.id));

  const anyJira = $derived(tickets.some((t) => t.jira));
  const jiraReady = $derived(hub.status?.jira.ready ?? true);

  // Left lane: what ends up on the branch. Release: not reverted. Patch: added.
  const left = $derived(release ? others : chosen);
  const right = $derived(release ? chosen : others);
</script>

<div class="board">
  {#if view.stale}
    <p class="notice warn">
      Er is op GitLab iets veranderd sinds dit ticketoverzicht werd gemaakt: uitvoeren wordt geweigerd. Maak het
      ticketoverzicht opnieuw.
    </p>
  {/if}
  {#if error}
    <ProblemCard
      message={error}
      actions={{
        reload: async () => {
          view = await api.analysis(view.id);
          error = null;
        },
      }}
    />
  {/if}

  {#if view.analysis.dev_violations.length}
    <section class="violations" role="alert">
      <strong>
        Op {view.analysis.request.source} zijn {plural(view.analysis.dev_violations.length, 'wijziging', 'wijzigingen')} weggelaten of
        teruggedraaid: dat mag nooit voorkomen.
      </strong>
      <p>
        {view.analysis.request.source} is de geteste omgeving waar de ontwikkelaars samenkomen. De hub houdt er
        rekening mee (de release bevat wat daar echt in zit), maar de ontwikkelaars moeten dit daar zelf oplossen, nooit
        met de release-hulpmiddelen. Vraag het aan een ontwikkelaar.
      </p>
      <ul>
        {#each view.analysis.dev_violations as v (v.commit.hash)}
          <li>
            {v.reapply ? 'Zet opnieuw aan' : 'Laat weg'}: {v.tickets.join(', ')}
            <span class="muted">· {v.commit.author}, {commitDate(v.commit.timestamp)}</span>
            <details class="tech">
              <summary>Technische details</summary>
              <code>{v.commit.short}</code>
              {v.reapply ? 'past opnieuw toe' : 'reverts'}
              {v.via.via === 'direct'
                ? 'rechtstreeks gecommit'
                : v.via.via === 'revert_merge'
                  ? `gemerged vanuit een revert-branch (${v.via.merge.slice(0, 8)})`
                  : `meegebracht door merge van ${v.via.from}`}
            </details>
          </li>
        {/each}
      </ul>
    </section>
  {/if}

  {#if view.analysis.release_only.length}
    <details class="card" open>
      <summary>
        <strong>Fixes die niet op {view.analysis.request.source} staan</strong>
        <span class="muted">· {plural(view.analysis.release_only.length, 'wijziging', 'wijzigingen')} die enkel {view.analysis.request.compare} heeft</span>
      </summary>
      <p class="hint">
        {release
          ? 'Rechtstreeks op main of op een release branch gemaakt. Een nieuwe release live zetten overschrijft main en zou ze kwijtraken: vraag de ontwikkelaars ze eerst naar dev te brengen.'
          : 'Rechtstreeks op deze release branch gemaakt. Vraag de ontwikkelaars ze naar dev te brengen, zodat de volgende release ze behoudt.'}
      </p>
      <ul class="plain">
        {#each view.analysis.release_only as fix (fix.commit.hash)}
          <li>{fix.commit.subject} <span class="muted">· {fix.commit.author}, {commitDate(fix.commit.timestamp)} · <code>{fix.commit.short}</code></span></li>
        {/each}
      </ul>
    </details>
  {/if}

  {#if release && !jiraReady}
    <p class="notice warn">
      Jira is niet verbonden, dus de hub weet niet bij welke DROP een ticket hoort. <a href="/dbt#integraties">Verbind Jira</a>
      of kies zelf welke tickets meegaan.
    </p>
  {:else if release && tickets.length > 0 && !anyJira}
    <p class="notice warn">
      Geen enkel ticket heeft Jira-gegevens, dus de hub weet niet bij welke DROP ze horen. Controleer de koppeling met
      Jira (<a href="/dbt#integraties">Jira en mail verbinden</a>) of kies zelf welke tickets meegaan.
    </p>
  {/if}

  <p class="tally" class:alarm={release && selectable.length > 0 && left.length === 0} role="status">
    {#if release}
      <strong>{plural(left.length, 'ticket')} gaan mee</strong>, {right.length} gaan niet mee.
    {:else}
      <strong>{plural(left.length, 'ticket')} worden toegevoegd aan de patch</strong>, {right.length} niet.
    {/if}
    {#if fixed.length > 0}<span class="muted"> Nog {fixed.length} {release ? 'horen niet bij deze release' : 'staan er al in'}.</span>{/if}
  </p>

  <div class="filters card">
    <label class="search">
      <span class="sr-only">Zoek tickets</span>
      <input type="search" placeholder="Zoek op ticket, samenvatting, auteur of component" bind:value={text} />
    </label>
    <label>
      <span class="sr-only">Status</span>
      <select bind:value={status}>
        <option value="">Elke status</option>
        {#each options.status as s (s)}<option>{s}</option>{/each}
      </select>
    </label>
    <label>
      <span class="sr-only">Component</span>
      <select bind:value={component}>
        <option value="">Elke component</option>
        {#each options.component as c (c)}<option>{c}</option>{/each}
      </select>
    </label>
    <label>
      <span class="sr-only">Toegewezen aan</span>
      <select bind:value={assignee}>
        <option value="">Iedereen</option>
        {#each options.assignee as a (a)}<option>{a}</option>{/each}
      </select>
    </label>
    <label class="inline" title="Tickets zonder fix version, zonder Jira-gegevens of zonder ticketnummer">
      <input type="checkbox" bind:checked={attention} />
      Aandacht nodig ({flagged})
    </label>
    <button class="small" onclick={reset} disabled={!changed || saving}>Beginstand herstellen</button>
  </div>
  <p class="hint">
    Aandacht nodig: tickets zonder fix version, zonder Jira-gegevens of zonder ticketnummer.
    {#if !changed}Beginstand herstellen kan pas als je iets hebt verschoven.{/if}
  </p>

  <div class="lanes" aria-busy={saving}>
    <Lane
      title={release ? 'Gaat mee in de release' : 'Toegevoegd aan de patch'}
      hint={release
        ? 'Deze tickets staan op dev en gaan mee. Sleep een kaart naar rechts (of gebruik de knop) om ze weg te laten.'
        : 'Deze tickets komen op de release branch, oudste wijziging eerst.'}
      count={left.length}
      tone="keep"
      ondropticket={(id) => set(id, !release)}
    >
      {#each left.filter(visible) as ticket (ticket.id)}
        <TicketCard
          {ticket}
          action="Weglaten →"
          onmove={() => set(ticket.id, release)}
          disabled={saving}
        />
      {:else}
        <p class="muted empty">Niets hier{text || status || component || assignee || attention ? ' voor deze filters' : ''}.</p>
      {/each}
    </Lane>
    <Lane
      title={release ? 'Gaat niet mee' : 'Niet toegevoegd'}
      hint={release
        ? 'Deze tickets worden uit de release gehaald, nieuwste wijziging eerst.'
        : 'Deze wijzigingen krijgt de release branch niet. Sleep een kaart naar links om ze toe te voegen.'}
      count={right.length}
      tone="revert"
      ondropticket={(id) => set(id, release)}
    >
      {#each right.filter(visible) as ticket (ticket.id)}
        <TicketCard
          {ticket}
          action={release ? '← Meenemen' : '← Toevoegen'}
          onmove={() => set(ticket.id, !release)}
          disabled={saving}
        />
      {:else}
        <p class="muted empty">Niets hier{text || status || component || assignee || attention ? ' voor deze filters' : ''}.</p>
      {/each}
    </Lane>
  </div>

  {#if fixed.length > 0}
    <details class="card">
      <summary>
        <strong>{release ? 'Geen deel van deze release' : 'Staat al op de release branch'}</strong>
        <span class="muted">· {plural(fixed.length, 'ticket')}</span>
      </summary>
      <p class="hint">
        {release
          ? `Tickets waarvan sinds de vorige release niets op ${view.analysis.request.source} is bijgekomen: ze zijn alleen weggelaten op ${view.analysis.request.compare}. Die weglating wordt overgenomen als hun fix version dat vraagt.`
          : 'Al op de release branch aanwezig; er valt niets toe te voegen.'}
      </p>
      <div class="fixed">
        {#each fixed.filter(visible) as ticket (ticket.id)}
          <TicketCard {ticket} />
        {/each}
      </div>
    </details>
  {/if}

  {#if view.analysis.uncoupled.length > 0}
    <details class="card">
      <summary>
        <strong>Wijzigingen zonder ticket</strong>
        <span class="muted">· {plural(view.analysis.uncoupled.length, 'wijziging', 'wijzigingen')} die rechtstreeks gemaakt {view.analysis.uncoupled.length === 1 ? 'is' : 'zijn'}</span>
      </summary>
      <p class="hint">Wijzigingen die rechtstreeks op {view.analysis.request.source} zijn gemaakt, zonder ticket: ze gaan altijd mee met de release en kunnen niet per ticket worden weggelaten.</p>
      <div class="table-scroll">
        <table>
          <thead><tr><th>Onderwerp</th><th>Auteur</th><th>Datum</th><th>Commit</th></tr></thead>
          <tbody>
            {#each view.analysis.uncoupled as commit (commit.hash)}
              <tr>
                <td>{commit.subject}</td>
                <td>{commit.author}</td>
                <td class="nowrap">{commitDate(commit.timestamp)}</td>
                <td><code>{commit.short}</code></td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
    </details>
  {/if}

  {#if view.analysis.compare_reverts.length > 0}
    <details class="card">
      <summary>
        <strong>Weglatingen op {view.analysis.request.compare}</strong>
        <span class="muted">· {plural(view.analysis.compare_reverts.length, 'wijziging', 'wijzigingen')} die {view.analysis.request.source} niet heeft</span>
      </summary>
      <div class="table-scroll">
        <table>
          <thead><tr><th>Tickets</th><th>Onderwerp</th><th>Datum</th><th>Commit</th></tr></thead>
          <tbody>
            {#each view.analysis.compare_reverts as revert (revert.commit.hash)}
              <tr>
                <td>{revert.tickets.join(', ')}</td>
                <td>{revert.commit.subject}</td>
                <td class="nowrap">{commitDate(revert.commit.timestamp)}</td>
                <td><code>{short(revert.commit.hash)}</code></td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
    </details>
  {/if}
</div>

<style>
  .board {
    display: grid;
    gap: 1rem;
  }
  .filters {
    display: grid;
    grid-template-columns: minmax(220px, 2fr) repeat(3, minmax(140px, 1fr)) auto auto;
    align-items: center;
    gap: 0.6rem;
    padding: 0.75rem;
  }
  @media (max-width: 1000px) {
    .filters {
      grid-template-columns: 1fr 1fr;
    }
    .search {
      grid-column: 1 / -1;
    }
  }
  .lanes {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 380px), 1fr));
    gap: 1rem;
    align-items: start;
  }
  .empty {
    padding: 1rem 0.25rem;
  }
  summary {
    cursor: pointer;
  }
  .fixed {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(min(100%, 320px), 1fr));
    gap: 0.55rem;
  }
  .tally {
    margin: 0;
    padding: 0.6rem 0.85rem;
    border-radius: var(--radius);
    background: var(--surface-2);
    border: 1px solid var(--border);
  }
  .tally.alarm {
    background: var(--revert-bg);
    color: var(--revert);
    border-color: var(--revert-border);
  }
  .nowrap {
    white-space: nowrap;
  }
  .violations {
    display: grid;
    gap: 0.4rem;
    padding: 0.8rem 1rem;
    border-radius: var(--radius-lg);
    background: var(--revert-bg);
    border: 2px solid var(--revert);
  }
  .violations strong {
    color: var(--revert);
  }
  .violations ul,
  .plain {
    margin: 0;
    padding-left: 1.2rem;
    overflow-wrap: anywhere;
  }
</style>
