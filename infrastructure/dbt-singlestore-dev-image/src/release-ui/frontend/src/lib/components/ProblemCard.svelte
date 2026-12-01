<script lang="ts">
  import { classify, type ProblemAction } from '$lib/problems';

  let {
    message,
    code,
    status,
    actions = {},
  }: {
    message: string;
    /** An `ApiFailure`'s code and HTTP status, when the page has them: they decide for messages the text does not explain. */
    code?: string;
    status?: number;
    /** What the page can do about it; buttons only show for actions it offers. */
    actions?: Partial<Record<ProblemAction, () => void>>;
  } = $props();

  const problem = $derived(classify(message, { code, status }));
  const labels: Record<ProblemAction, string> = {
    preview: 'Voorbeeld opnieuw maken',
    analyse: 'Ticketoverzicht opnieuw maken',
    repair: 'Werkkopie herstellen',
    reclone: 'Werkkopie opnieuw ophalen…',
    signin: 'Opnieuw aanmelden',
    reload: 'Bord opnieuw laden',
    recreate: 'Opnieuw aanmaken…',
    sync: 'Vernieuwen vanaf GitLab',
    clone: 'Werkkopie ophalen',
  };
  const offered = $derived(problem.actions.filter((a) => actions[a]));
</script>

<div class="problem" role="alert">
  <strong>{problem.title}</strong>
  <p>{problem.hint}</p>
  <details>
    <summary>Melding</summary>
    <pre>{message}</pre>
  </details>
  {#if offered.length}
    <div class="row">
      {#each offered as action (action)}
        <button class="small" onclick={() => actions[action]?.()}>{labels[action]}</button>
      {/each}
    </div>
  {/if}
</div>

<style>
  .problem {
    display: grid;
    gap: 0.4rem;
    padding: 0.75rem 0.9rem;
    border-radius: var(--radius);
    background: var(--revert-bg);
    border: 1px solid var(--revert-border);
  }
  strong {
    color: var(--revert);
  }
  pre {
    margin: 0.3rem 0 0;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    font-size: 0.8rem;
    color: var(--muted);
  }
  summary {
    cursor: pointer;
    font-size: 0.85rem;
    color: var(--muted);
  }
  p {
    color: var(--text);
  }
</style>
