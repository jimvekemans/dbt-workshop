<script lang="ts">
  import type { TicketEntry } from '$lib/api/types';
  import { commitDate, readableSubject } from '$lib/format';
  import { ticketKindLabel } from '$lib/labels';
  import { classificationReason, classificationText } from '$lib/steps';

  let {
    ticket,
    action,
    onmove,
    disabled = false,
  }: {
    ticket: TicketEntry;
    /** The label of the move button; none: the card cannot move. */
    action?: string;
    onmove?: () => void;
    disabled?: boolean;
  } = $props();

  const latest = $derived(ticket.merges.at(-1) ?? ticket.reverted_on_compare);
  const jira = $derived(ticket.jira);
  const classification = $derived(ticket.classification);
  // The Dutch reason a ticket has no Jira data; the server's own text goes into the technical details.
  const noJira = $derived(ticket.jira_error ? jiraReason(ticket.jira_error) : null);

  function jiraReason(raw: string): string {
    if (/refused|unauthori[sz]ed|401|403/i.test(raw)) return 'Jira weigert de token';
    if (/not configured|no .*token|credentials/i.test(raw)) return 'Jira is niet verbonden';
    if (/not found|404/i.test(raw)) return 'Dit ticket bestaat niet in Jira';
    return 'Jira gaf geen gegevens voor dit ticket';
  }
</script>

<article
  class="ticket"
  draggable={action !== undefined && !disabled}
  ondragstart={(e) => {
    e.dataTransfer?.setData('text/plain', ticket.id);
    if (e.dataTransfer) e.dataTransfer.effectAllowed = 'move';
  }}
>
  <header class="spread">
    <h3>
      {#if jira?.url}
        <a href={jira.url} target="_blank" rel="noreferrer">{ticket.id}</a>
      {:else}
        <span class="mono">{ticket.id}</span>
      {/if}
    </h3>
    {#if action}
      <button class="small" onclick={onmove} {disabled}>{action}</button>
    {/if}
  </header>

  <p class="summary" title={jira?.summary ? undefined : latest?.subject}>
    {jira?.summary || (latest ? readableSubject(latest.subject) : '') || 'Geen samenvatting'}
  </p>

  <div class="badges">
    {#if ticket.emergency}<span class="pill emergency" title="Emergency drops zitten er altijd bij">EDROP</span>{/if}
    {#if ticket.kind === 'branch'}
      <span class="pill warn" title="Samengevoegd zonder ticketnummer: het gaat mee tenzij je het weglaat">{ticketKindLabel.branch}</span>
    {:else if ticket.kind !== 'jira'}<span class="pill info">{ticketKindLabel[ticket.kind]}</span>{/if}
    {#if classification.kind === 'no_fix_version'}
      <span class="pill warn" title="Dit ticket heeft in Jira geen fix version van een DROP">geen fix version</span>
    {:else}
      <span
        class="pill"
        class:keep={classification.kind === 'keep'}
        class:revert={classification.kind === 'revert'}
        title={classificationReason(classification)}>{classificationText(classification)}</span
      >
    {/if}
    {#if ticket.reverted_on_compare}<span class="pill revert" title="Dit ticket werd eerder weggelaten op de branch waarmee vergeleken wordt: {ticket.reverted_on_compare.subject}">eerder weggelaten</span>{/if}
    {#if ticket.reenabled_on_compare}<span class="pill keep" title={ticket.reenabled_on_compare.subject}>daar alsnog meegenomen</span>{/if}
    {#if ticket.already_on_compare}<span class="pill keep">zit er al in</span>{/if}
    {#if ticket.also_mentions.length}<span class="pill" title="Andere tickets die in de samenvoeging of de commits vermeld worden">ook {ticket.also_mentions.join(', ')}</span>{/if}
    {#if noJira}<span class="pill warn" title={noJira}>geen Jira-gegevens</span>{/if}
  </div>

  <dl class="meta">
    {#if jira?.status}<div><dt>Status</dt><dd>{jira.status}</dd></div>{/if}
    {#if jira?.assignee}<div><dt>Toegewezen aan</dt><dd>{jira.assignee}</dd></div>{/if}
    {#if jira?.components.length}<div><dt>Componenten</dt><dd>{jira.components.join(', ')}</dd></div>{/if}
    {#if jira?.sprint}<div><dt>Sprint</dt><dd>{jira.sprint}</dd></div>{/if}
    {#if latest}<div><dt>{ticket.merges.length ? 'Samengevoegd door' : 'Weggelaten door'}</dt><dd>{latest.author} · {commitDate(latest.timestamp)}</dd></div>{/if}
  </dl>

  {#if noJira}
    <p class="hint">{noJira}: de hub kan niet zien of dit ticket bij de DROP hoort.</p>
  {/if}

  {#if ticket.merges.length > 0 || ticket.jira_error}
    <details class="tech">
      <summary>Technische details</summary>
      {#if ticket.jira_error}<p>{ticket.jira_error}</p>{/if}
      {#if ticket.merges.length > 0}
        <ul class="merges">
          {#each ticket.merges as merge (merge.hash)}
            <li><code>{merge.short}</code> {merge.subject}</li>
          {/each}
        </ul>
      {/if}
    </details>
  {/if}
</article>

<style>
  .ticket {
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    padding: 0.7rem 0.8rem;
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 0.45rem;
    box-shadow: var(--shadow);
  }
  .ticket .hint {
    overflow-wrap: anywhere;
  }
  .ticket[draggable='true'] {
    cursor: grab;
  }
  h3 a {
    text-decoration: none;
  }
  .summary {
    overflow-wrap: anywhere;
  }
  .badges .pill {
    white-space: normal;
  }
  .badges {
    display: flex;
    flex-wrap: wrap;
    gap: 0.3rem;
  }
  .meta {
    margin: 0;
    display: flex;
    flex-wrap: wrap;
    gap: 0.15rem 1rem;
    font-size: 0.82rem;
  }
  .meta div {
    display: flex;
    gap: 0.3rem;
  }
  dt {
    color: var(--subtle);
  }
  dd {
    margin: 0;
    color: var(--muted);
  }
  .merges {
    margin: 0;
    padding-left: 1rem;
    font-size: 0.82rem;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
</style>
