<script lang="ts">
  import type { Outcome } from '$lib/api/types';
  import { short } from '$lib/format';
  import { stepOutcomeLabel, stepText } from '$lib/labels';

  let { outcome }: { outcome: Outcome } = $props();
</script>

<div class="outcome">
  <div class="row">
    <span class="pill info mono">{outcome.branch}</span>
    {#if outcome.dry_run}
      <span class="pill">voorbeeld: er is niets gewijzigd</span>
    {:else}
      <span class="pill" class:keep={outcome.pushed}>{outcome.pushed ? 'staat op GitLab' : 'nog niet naar GitLab gestuurd'}</span>
      {#if outcome.validated}<span class="pill keep">gecontroleerd met dbt</span>{/if}
    {/if}
  </div>
  {#if outcome.steps.length === 0}
    <p class="muted">Geen stappen nodig: de branch is de bron zoals hij is.</p>
  {:else}
    <ol class="steps">
      {#each outcome.steps as [step, result], i (i)}
        <li>
          <span class="what">{stepText(step)}</span>
          <span
            class="pill"
            class:keep={result === 'applied'}
            class:warn={result === 'resolved'}
            class:info={result === 'planned'}
            title={result === 'resolved' ? 'Open de technische details van de taak voor de bestanden' : undefined}
          >{stepOutcomeLabel[result]}</span>
        </li>
      {/each}
    </ol>
    <details class="tech">
      <summary>Technische details: de wijzigingen per stap</summary>
      <ul class="commits">
        {#each outcome.steps as [step], i (i)}
          <li><code>{short(step.commit)}</code> <span>{step.subject}</span></li>
        {/each}
      </ul>
    </details>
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
    display: flex;
    gap: 0.6rem;
    align-items: baseline;
    justify-content: space-between;
    flex-wrap: wrap;
  }
  .commits {
    margin: 0.4rem 0 0;
    padding-left: 1.2rem;
    display: grid;
    gap: 0.2rem;
    overflow-wrap: anywhere;
  }
</style>
