<script lang="ts">
  import { api, message } from '$lib/api/client';
  import type { ReleaseBranch } from '$lib/api/types';
  import { commitDate } from '$lib/format';
  import ProblemCard from './ProblemCard.svelte';

  let {
    value = $bindable(''),
    label = 'Release branch',
    writable = false,
    preselect = false,
    onpick,
  }: {
    value?: string;
    label?: string;
    /** Only the newest two release branches can be picked (the others are read-only for the tools). */
    writable?: boolean;
    /** Pick the newest pickable release branch when nothing is chosen yet (nothing when the list is empty). */
    preselect?: boolean;
    onpick?: (branch: ReleaseBranch) => void;
  } = $props();

  let branches = $state<ReleaseBranch[]>([]);
  let error = $state<string | null>(null);
  let loading = $state(true);

  async function load() {
    loading = true;
    try {
      branches = await api.releaseBranches();
      error = null;
      if (!value && preselect) {
        // The list is newest first; `read_only` ones cannot be picked when the tools write.
        const newest = branches.find((b) => !(writable && b.role === 'read_only'));
        if (newest) value = newest.name;
      }
      const current = branches.find((b) => b.name === value);
      if (current) onpick?.(current);
    } catch (e) {
      error = message(e);
    } finally {
      loading = false;
    }
  }

  $effect(() => {
    void load();
  });

  function pick(name: string) {
    value = name;
    const branch = branches.find((b) => b.name === name);
    if (branch) onpick?.(branch);
  }
</script>

<div class="picker">
  <div class="spread">
    <span class="label">{label}</span>
    <button class="small ghost" onclick={load} disabled={loading}>Lijst vernieuwen</button>
  </div>
  {#if error}
    <ProblemCard message={error} actions={{ reload: load }} />
  {:else if loading && branches.length === 0}
    <p class="muted">De release branches laden…</p>
  {:else if branches.length === 0}
    <p class="muted">Er staan nog geen release branches op GitLab.</p>
  {:else}
    <ul role="listbox" aria-label={label}>
      {#each branches as branch (branch.name)}
        <li>
          <button
            role="option"
            aria-selected={branch.name === value}
            class:selected={branch.name === value}
            disabled={writable && branch.role === 'read_only'}
            title={writable && branch.role === 'read_only' ? 'Alleen de twee nieuwste release branches kunnen aangepast worden' : undefined}
            onclick={() => pick(branch.name)}
          >
            <span class="name mono">{branch.name}</span>
            <span class="meta">
              {#if branch.role === 'newest'}<span class="pill info">nieuwste</span>{:else if branch.role === 'previous'}<span class="pill">vorige</span>{:else}<span class="pill" title="Alleen de twee nieuwste release branches kunnen aangepast worden">niet aanpasbaar</span>{/if}
              {#if branch.promoted}<span class="pill keep" title="Deze release staat al op main">staat op main</span>{/if}
              <span class="muted">{commitDate(branch.timestamp)}</span>
            </span>
            <span class="subject muted">{branch.subject}</span>
          </button>
        </li>
      {/each}
    </ul>
    {#if writable && branches.some((b) => b.role === 'read_only')}
      <p class="hint">Alleen de twee nieuwste release branches kunnen aangepast worden; oudere zijn grijs.</p>
    {/if}
    {#if value}
      {@const chosen = branches.find((b) => b.name === value)}
      <p class="hint">
        Gekozen: <strong class="mono">{value}</strong>{#if chosen?.role === 'newest'}{' (de nieuwste)'}{/if}.
      </p>
    {/if}
  {/if}
</div>

<style>
  .picker {
    display: grid;
    gap: 0.5rem;
  }
  .label {
    font-weight: 500;
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
    display: grid;
    gap: 0.35rem;
    max-height: 340px;
    overflow: auto;
  }
  li button {
    width: 100%;
    display: grid;
    grid-template-columns: 1fr auto;
    gap: 0.1rem 0.75rem;
    text-align: left;
    padding: 0.5rem 0.75rem;
    min-height: 0;
    white-space: normal;
  }
  li button.selected {
    border-color: var(--primary);
    box-shadow: inset 3px 0 0 var(--primary);
    background: var(--info-bg);
  }
  .meta {
    display: flex;
    gap: 0.4rem;
    align-items: center;
    font-size: 0.85rem;
  }
  .subject {
    grid-column: 1 / -1;
    font-size: 0.85rem;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
