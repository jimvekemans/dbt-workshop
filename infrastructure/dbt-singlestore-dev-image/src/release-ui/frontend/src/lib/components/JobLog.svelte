<script lang="ts">
  import { jobsApi, message, type Scope } from '$lib/api/client';
  import type { JobStep, Suggestion } from '$lib/api/types';
  import type { Job } from '$lib/api/client';
  import ConflictResolver from './ConflictResolver.svelte';
  import { clockTime } from '$lib/format';
  import { hub } from '$lib/status.svelte';
  import { jobKindLabel, jobStatusLabel } from '$lib/labels';

  let {
    jobId,
    scope = 'dbt',
    ondone,
    onsuggestion,
    example = false,
  }: {
    jobId: string;
    /** Which side's job (dbt or VaultSpeed). */
    scope?: Scope;
    ondone?: (job: Job) => void;
    /** A conflict suggestion was chosen (the page changes the selection). */
    onsuggestion?: (suggestion: Suggestion, job: Job) => void;
    /** The job is a voorbeeld (nothing is changed): the finished line says so. */
    example?: boolean;
  } = $props();

  let job = $state<Job | null>(null);
  let steps = $state<JobStep[]>([]);
  let failure = $state<string | null>(null);
  let log = $state<HTMLOListElement>();

  $effect(() => {
    const id = jobId;
    let stopped = false;
    steps = [];
    job = null;
    failure = null;
    (async () => {
      let after = 0;
      while (!stopped) {
        try {
          const current = await jobsApi(scope).job(id, after);
          if (stopped) return;
          after = current.last_seq;
          steps = [...steps, ...current.steps];
          job = current;
          if (current.status !== 'running' && current.status !== 'waiting') {
            void hub.refresh();
            ondone?.(current);
            return;
          }
        } catch (e) {
          failure = message(e);
        }
        await new Promise((resolve) => setTimeout(resolve, job?.status === 'waiting' ? 1500 : 500));
      }
    })();
    return () => {
      stopped = true;
    };
  });

  // One plain sentence for the status line; the raw steps are behind "Technische details".
  const lastStep = $derived(steps.at(-1)?.message ?? null);
  const line = $derived.by(() => {
    if (!job) return 'Starten…';
    switch (job.status) {
      case 'running':
        return lastStep ? `Bezig: ${lastStep}` : 'Bezig…';
      case 'waiting':
        return 'Wacht op jou: er is een botsing (twee wijzigingen raken hetzelfde bestand). Kies hieronder wat er moet gebeuren.';
      case 'interrupted':
        return 'Onderbroken: de hub is herstart tijdens deze taak. Start ze opnieuw.';
      case 'done':
        return example ? 'Dit was een voorbeeld: er is nog niets gewijzigd.' : 'Klaar.';
      case 'failed':
        return 'Mislukt. De technische details hieronder zeggen waarom.';
    }
    return jobStatusLabel(job.status);
  });

  // Follow the newest line while the user is at the bottom.
  $effect(() => {
    void steps.length;
    const el = log;
    if (el && el.scrollHeight - el.scrollTop - el.clientHeight < 80) {
      el.scrollTop = el.scrollHeight;
    }
  });

  // The server's title is technical ("promote release/x to main"): the heading names the kind of task instead.
  const heading = $derived.by(() => {
    const label = job ? jobKindLabel(job.kind) : '';
    return label.charAt(0).toUpperCase() + label.slice(1);
  });
</script>

<section class="job" aria-busy={job?.status === 'running'}>
  <header class="spread">
    <h3>{job ? heading : 'Starten…'}</h3>
    {#if job}
      <span
        class="pill"
        class:info={job.status === 'running'}
        class:keep={job.status === 'done'}
        class:revert={job.status === 'failed'}
        class:warn={job.status === 'waiting' || job.status === 'interrupted'}
      >
        {#if job.status === 'running'}<span class="spinner" aria-hidden="true"></span>{/if}
        {jobStatusLabel(job.status)}
      </span>
    {/if}
  </header>
  <p class="line" role="status">{line}</p>
  <details class="tech" open={job?.status === 'failed'}>
    <summary>Technische details: het logboek van deze taak</summary>
    {#if job}<p class="muted mono">{job.title}</p>{/if}
    <ol class="log" bind:this={log}>
      {#each steps as step (step.seq)}
        <li class={step.level}>
          <time class="mono">{clockTime(step.ts)}</time>
          <span>{step.message}</span>
        </li>
      {:else}
        <li class="muted">Wachten op de eerste stap…</li>
      {/each}
    </ol>
  </details>
  {#if job?.status === 'waiting' && job.pending}
    <ConflictResolver
      {jobId}
      {scope}
      report={job.pending}
      onsuggestion={onsuggestion && job ? (s) => job && onsuggestion?.(s, job) : undefined}
    />
  {/if}
  {#if failure}
    <p class="notice warn">Contact met de hub verloren: {failure}. Opnieuw proberen…</p>
  {/if}
</section>

<style>
  .job {
    display: grid;
    gap: 0.6rem;
  }
  .line {
    margin: 0;
  }
  .log {
    list-style: none;
    margin: 0.4rem 0 0;
    padding: 0.6rem 0.75rem;
    max-height: 320px;
    overflow: auto;
    background: var(--surface-2);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    font-size: 0.85rem;
    display: grid;
    gap: 0.15rem;
  }
  .log li {
    display: grid;
    grid-template-columns: auto 1fr;
    gap: 0.75rem;
    overflow-wrap: anywhere;
  }
  .log time {
    color: var(--subtle);
  }
  .log .warn {
    color: var(--warn);
  }
  .log .error {
    color: var(--revert);
    font-weight: 600;
  }
  .spinner {
    width: 0.7rem;
    height: 0.7rem;
    border-radius: 50%;
    border: 2px solid currentColor;
    border-right-color: transparent;
    animation: spin 0.8s linear infinite;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
</style>
