<script lang="ts">
  import type { Outcome } from '$lib/api/types';
  import { short } from '$lib/format';
  import { describe, outcomeLabel } from '$lib/steps';

  let { outcome }: { outcome: Outcome } = $props();
</script>

<div class="outcome">
  <div class="row">
    <span class="pill info mono">{outcome.branch}</span>
    {#if outcome.dry_run}
      <span class="pill">dry run: er is niets gewijzigd</span>
    {:else}
      <span class="pill" class:keep={outcome.pushed}>{outcome.pushed ? 'gepusht' : 'niet gepusht'}</span>
      {#if outcome.validated}<span class="pill keep">gevalideerd met dbt</span>{/if}
    {/if}
  </div>
  {#if outcome.steps.length === 0}
    <p class="muted">Geen git-stappen: de branch is de bron zoals hij is.</p>
  {:else}
    <ol class="steps">
      {#each outcome.steps as [step, result], i (i)}
        <li>
          <span>{describe(step)}</span>
          <code class="muted">{short(step.commit)}</code>
          <span class="muted subject">{step.subject}</span>
          <span
            class="pill"
            class:keep={result === 'applied'}
            class:warn={result === 'resolved'}
            class:info={result === 'planned'}
            title={result === 'resolved' ? 'Bekijk de job log voor de bestanden' : undefined}
          >{outcomeLabel[result]}</span>
        </li>
      {/each}
    </ol>
  {/if}
</div>

<style>
  .outcome {
    display: grid;
    gap: 0.6rem;
  }
  .steps {
    margin: 0;
    padding-left: 1.4rem;
    display: grid;
    gap: 0.35rem;
  }
  .steps li {
    display: grid;
    grid-template-columns: auto auto 1fr auto;
    gap: 0.6rem;
    align-items: baseline;
  }
  .subject {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 0.85rem;
  }
  @media (max-width: 640px) {
    .steps li {
      grid-template-columns: 1fr auto;
    }
    .subject,
    code {
      display: none;
    }
  }
</style>
