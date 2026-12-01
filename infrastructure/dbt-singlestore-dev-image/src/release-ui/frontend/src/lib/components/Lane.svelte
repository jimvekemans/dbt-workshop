<script lang="ts">
  import type { Snippet } from 'svelte';

  let {
    title,
    hint,
    count,
    tone,
    ondropticket,
    children,
  }: {
    title: string;
    hint: string;
    count: number;
    tone: 'keep' | 'revert';
    ondropticket: (id: string) => void;
    children: Snippet;
  } = $props();

  let over = $state(false);
</script>

<section
  class="lane {tone}"
  class:over
  aria-label={title}
  ondragover={(e) => {
    e.preventDefault();
    over = true;
  }}
  ondragleave={() => (over = false)}
  ondrop={(e) => {
    e.preventDefault();
    over = false;
    const id = e.dataTransfer?.getData('text/plain');
    if (id) ondropticket(id);
  }}
>
  <header>
    <div class="spread">
      <h2>{title}</h2>
      <span class="count">{count}</span>
    </div>
    <p class="hint">{hint}</p>
  </header>
  <div class="cards">
    {@render children()}
  </div>
</section>

<style>
  .lane {
    border-radius: var(--radius-lg);
    border: 1px solid var(--border);
    padding: 0.8rem;
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 0.7rem;
    align-content: start;
    min-height: 200px;
    min-width: 0;
    transition: box-shadow 120ms ease;
  }
  .lane.keep {
    background: var(--keep-bg);
    border-color: var(--keep-border);
  }
  .lane.revert {
    background: var(--revert-bg);
    border-color: var(--revert-border);
  }
  .lane.over {
    box-shadow: 0 0 0 3px var(--focus);
  }
  .keep h2 {
    color: var(--keep);
  }
  .revert h2 {
    color: var(--revert);
  }
  .count {
    font-weight: 700;
    font-size: 1.1rem;
    font-variant-numeric: tabular-nums;
  }
  .cards {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 0.55rem;
  }
</style>
