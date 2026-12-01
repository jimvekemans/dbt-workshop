<script lang="ts">
  import { jobsApi, message, type Scope } from '$lib/api/client';
  import type { JobStep, Suggestion } from '$lib/api/types';
  import type { Job } from '$lib/api/client';
  import ConflictResolver from './ConflictResolver.svelte';
  import { clockTime } from '$lib/format';
  import { hub } from '$lib/status.svelte';

  let {
    jobId,
    scope = 'dbt',
    ondone,
    onsuggestion,
  }: {
    jobId: string;
    /** Which side's job (dbt or VaultSpeed). */
    scope?: Scope;
    ondone?: (job: Job) => void;
    /** A conflict suggestion was chosen (the page changes the selection). */
    onsuggestion?: (suggestion: Suggestion, job: Job) => void;
  } = $props();

  const statusLabel: Record<string, string> = {
    running: 'bezig',
    waiting: 'wacht',
    interrupted: 'onderbroken',
    done: 'klaar',
    failed: 'mislukt',
  };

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

  // Follow the newest line while the user is at the bottom.
  $effect(() => {
    void steps.length;
    const el = log;
    if (el && el.scrollHeight - el.scrollTop - el.clientHeight < 80) {
      el.scrollTop = el.scrollHeight;
    }
  });
</script>

<section class="job" aria-live="polite" aria-busy={job?.status === 'running'}>
  <header class="spread">
    <h3>{job?.title ?? 'Starten…'}</h3>
    {#if job}
      <span
        class="pill"
        class:info={job.status === 'running'}
        class:keep={job.status === 'done'}
        class:revert={job.status === 'failed'}
        class:warn={job.status === 'waiting' || job.status === 'interrupted'}
      >
        {#if job.status === 'running'}<span class="spinner" aria-hidden="true"></span>{/if}
        {statusLabel[job.status] ?? job.status}
      </span>
    {/if}
  </header>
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
  .log {
    list-style: none;
    margin: 0;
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
