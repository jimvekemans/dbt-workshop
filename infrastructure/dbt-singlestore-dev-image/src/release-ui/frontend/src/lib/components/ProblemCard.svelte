<script lang="ts">
  import { classify, type ProblemAction } from '$lib/problems';

  let {
    message,
    actions = {},
  }: {
    message: string;
    /** What the page can do about it; buttons only show for actions it offers. */
    actions?: Partial<Record<ProblemAction, () => void>>;
  } = $props();

  const problem = $derived(classify(message));
  const labels: Record<ProblemAction, string> = {
    preview: 'Preview opnieuw',
    analyse: 'Analyseer opnieuw',
    repair: 'Herstel de clone',
    reclone: 'Opnieuw clonen',
    signin: 'Meld opnieuw aan',
    reload: 'Herlaad het board',
    recreate: 'Maak opnieuw aan…',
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
</style>
