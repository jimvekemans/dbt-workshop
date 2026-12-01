<script lang="ts">
  type Step = { label: string; href?: string; state: 'done' | 'current' | 'todo' | 'open'; hint?: string };
  type Aside = { label: string; href: string; current?: boolean };

  let {
    label,
    steps,
    aside = [],
  }: {
    /** Names the navigation for assistive technology, e.g. "Stappen van een dbt release". */
    label: string;
    steps: Step[];
    /** Possible next to the steps, not part of the order; `current` marks the page you are on. */
    aside?: Aside[];
  } = $props();

  // `open`: a step before the current one whose state the hub does not know; nothing is claimed about it.
  const stateText = { done: 'klaar', current: 'huidige stap', todo: 'nog te doen', open: '' } as const;
</script>

<nav class="stepper" aria-label={label}>
  <ol>
    {#each steps as step, i (i)}
      <li class={step.state} aria-current={step.state === 'current' ? 'step' : undefined}>
        <span class="mark" aria-hidden="true">{step.state === 'done' ? '✓' : i + 1}</span>
        <span class="body">
          {#if step.href}<a href={step.href}>{step.label}</a>{:else}<span class="name">{step.label}</span>{/if}
          {#if stateText[step.state]}<span class="sr-only">: {stateText[step.state]}</span>{/if}
          {#if step.hint}<span class="hint">{step.hint}</span>{/if}
        </span>
      </li>
    {/each}
  </ol>
  {#if aside.length}
    <p class="aside">
      Ook mogelijk:
      {#each aside as item, i (item.href)}{#if i > 0}{' · '}{/if}<a href={item.href} aria-current={item.current ? 'page' : undefined}>{item.label}</a>{/each}
    </p>
  {/if}
</nav>

<style>
  .stepper {
    display: grid;
    gap: 0.5rem;
  }
  ol {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem 1.25rem;
  }
  li {
    display: flex;
    gap: 0.5rem;
    align-items: flex-start;
    flex: 1 1 12rem;
    min-width: 0;
  }
  .mark {
    flex: none;
    width: 1.6rem;
    height: 1.6rem;
    border-radius: 50%;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    font-size: 0.85rem;
    font-weight: 700;
    border: 2px solid var(--border-strong);
    background: var(--surface);
    color: var(--muted);
  }
  .done .mark {
    background: var(--keep);
    border-color: var(--keep);
    color: #fff;
  }
  .current .mark {
    background: var(--primary-hover);
    border-color: var(--primary-hover);
    color: #fff;
  }
  .body {
    display: grid;
    gap: 0.1rem;
    min-width: 0;
  }
  .current .body > a,
  .current .name {
    font-weight: 700;
    color: var(--heading);
  }
  .todo .name {
    color: var(--muted);
  }
  .hint {
    font-size: 0.85rem;
    color: var(--muted);
  }
  .aside {
    font-size: 0.9rem;
    color: var(--muted);
  }
  .aside a[aria-current='page'] {
    font-weight: 700;
    color: var(--heading);
    text-decoration: none;
  }
</style>
