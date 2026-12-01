<script lang="ts">
  // The files a deploy changes, and how: one row per file (status, path, lines added and removed; for dbt also
  // the authors), expandable to the commits that touched it and its diff. A VaultSpeed zip opens on its entries,
  // each with its own diff. Diffs load when a row is opened.
  import { api, message, vs, type Scope } from '$lib/api/client';
  import type { ArchiveEntry, ChangedFile, FileChanges, FileDiff } from '$lib/api/types';
  import { commitDate, plural, short } from '$lib/format';
  import DiffText from './DiffText.svelte';

  let {
    scope,
    from = '',
    to = '',
    promotion = '',
    title = 'Gewijzigde bestanden',
    intro = '',
  }: {
    scope: Scope;
    /** A commit id or `origin/<branch>`: the state before. */
    from?: string;
    /** The state after (a commit or, for a patch promotion, the merge result). */
    to?: string;
    /** dbt only: what promoting this release branch would change on main (instead of from/to). */
    promotion?: string;
    title?: string;
    intro?: string;
  } = $props();

  let changes = $state<FileChanges | null>(null);
  let error = $state<string | null>(null);
  let loading = $state(false);
  let filter = $state('');
  let author = $state<string | null>(null);
  let open = $state<Record<string, boolean>>({});
  let diffs = $state<Record<string, FileDiff | string>>({});
  let entryOpen = $state<Record<string, boolean>>({});
  let entryDiffs = $state<Record<string, FileDiff | string>>({});
  let showUnchanged = $state<Record<string, boolean>>({});

  $effect(() => {
    const request = { scope, from, to, promotion };
    changes = null;
    error = null;
    open = {};
    diffs = {};
    entryOpen = {};
    entryDiffs = {};
    author = null;
    if (!request.promotion && !(request.from && request.to)) return;
    loading = true;
    const load =
      request.promotion && request.scope === 'dbt'
        ? api.promotionChanges(request.promotion)
        : request.scope === 'vaultspeed'
          ? vs.changes(request.from, request.to)
          : api.changes(request.from, request.to);
    load
      .then((c) => {
        // Only the answer to the newest request counts.
        if (request.from === from && request.to === to && request.promotion === promotion) changes = c;
      })
      .catch((e) => (error = message(e)))
      .finally(() => (loading = false));
  });

  /** Authors by the number of files they touched. */
  const authors = $derived.by(() => {
    const counts = new Map<string, number>();
    for (const file of changes?.files ?? []) for (const a of file.authors) counts.set(a, (counts.get(a) ?? 0) + 1);
    return [...counts.entries()].sort((a, b) => b[1] - a[1]);
  });

  const shown = $derived(
    (changes?.files ?? []).filter(
      (f) =>
        (!filter || f.path.toLowerCase().includes(filter.toLowerCase())) &&
        (!author || f.authors.includes(author)),
    ),
  );

  const letter: Record<string, string> = {
    added: 'A',
    modified: 'M',
    deleted: 'D',
    renamed: 'R',
    copied: 'C',
    type_changed: 'T',
    unchanged: '=',
  };

  const isArchive = (path: string) => path.toLowerCase().endsWith('.zip');

  function load(file: ChangedFile) {
    if (!changes || diffs[file.path]) return;
    const { from: a, to: b } = changes;
    const request = scope === 'vaultspeed' ? vs.changeFile(a, b, file.path) : api.changeFile(a, b, file.path);
    request.then((d) => (diffs[file.path] = d)).catch((e) => (diffs[file.path] = message(e)));
  }

  function toggle(file: ChangedFile) {
    open[file.path] = !open[file.path];
    if (open[file.path]) load(file);
  }

  function toggleEntry(file: ChangedFile, entry: ArchiveEntry) {
    const key = `${file.path}\u0000${entry.name}`;
    entryOpen[key] = !entryOpen[key];
    if (!entryOpen[key] || entryDiffs[key] || !changes) return;
    vs.changeFile(changes.from, changes.to, file.path, entry.name)
      .then((d) => (entryDiffs[key] = d))
      .catch((e) => (entryDiffs[key] = message(e)));
  }

  /** Five blocks split between additions and removals, as GitHub draws them. */
  function blocks(file: ChangedFile) {
    const add = file.additions ?? 0;
    const del = file.deletions ?? 0;
    const total = add + del;
    if (total === 0) return { add: 0, del: 0 };
    const scale = Math.min(5, total) / total;
    const a = Math.round(add * scale);
    return { add: a, del: Math.min(5, total) - a };
  }

  const size = (bytes: number | null) =>
    bytes === null ? '—' : bytes < 1024 ? `${bytes} B` : `${(bytes / 1024).toFixed(bytes < 10240 ? 1 : 0)} KB`;

  const expandAll = () => {
    for (const file of shown) {
      open[file.path] = true;
      load(file);
    }
  };
</script>

<section class="changes" aria-busy={loading}>
  <div class="spread head">
    <h3>{title}</h3>
    {#if changes}
      <span class="muted totals">
        {plural(changes.files.length, 'bestand', 'bestanden')}
        {#if changes.additions || changes.deletions}
          · <span class="add">+{changes.additions}</span> <span class="del">−{changes.deletions}</span>
        {/if}
      </span>
    {/if}
  </div>
  {#if intro}<p class="muted intro">{intro}</p>{/if}

  {#if loading}
    <p class="muted">Vergelijken…</p>
  {:else if error}
    <p class="notice error">{error}</p>
  {:else if changes}
    {#if changes.conflicts.length}
      <div class="notice warn">
        De merge geeft conflicts in {plural(changes.conflicts.length, 'bestand', 'bestanden')} (de promotion lost die zelf op, bv. de
        changelog neemt de versie van de release):
        {#each changes.conflicts as path (path)}<code>{path}</code> {/each}
      </div>
    {/if}
    {#if changes.files.length === 0}
      <p class="muted">Geen bestandswijzigingen.</p>
    {:else}
      {#if changes.with_history && authors.length}
        <div class="authors" role="group" aria-label="Filteren op auteur">
          <span class="muted">Auteurs:</span>
          {#each authors as [name, count] (name)}
            <button
              class="chip"
              class:active={author === name}
              aria-pressed={author === name}
              onclick={() => (author = author === name ? null : name)}
            >{name} <span class="muted">{count}</span></button>
          {/each}
        </div>
      {/if}
      <div class="row tools">
        {#if changes.files.length > 6}
          <input class="filter" type="search" placeholder="Paden filteren…" bind:value={filter} aria-label="Paden filteren" />
        {/if}
        <button class="link" onclick={expandAll} disabled={shown.length > 40}>Alles openen</button>
        <button class="link" onclick={() => (open = {})}>Alles sluiten</button>
        {#if shown.length !== changes.files.length}
          <span class="muted">{shown.length} van {changes.files.length} getoond</span>
        {/if}
      </div>
      <ul class="files">
        {#each shown as file (file.path)}
          {@const bar = blocks(file)}
          {@const d = diffs[file.path]}
          <li class:open={open[file.path]}>
            <button class="file" onclick={() => toggle(file)} aria-expanded={!!open[file.path]}>
              <span class="caret" aria-hidden="true">{open[file.path] ? '▾' : '▸'}</span>
              <span class="status s-{file.status}" title={file.status}>{letter[file.status] ?? '?'}</span>
              <span class="path mono">
                {#if file.old_path}<span class="muted">{file.old_path} → </span>{/if}{file.path}
              </span>
              <span class="lines mono">
                {#if file.binary}
                  <span class="muted">{isArchive(file.path) ? 'archief' : 'binair'}</span>
                {:else}
                  <span class="add">+{file.additions}</span> <span class="del">−{file.deletions}</span>
                  <span class="bar" aria-hidden="true"
                    >{#each Array(bar.add) as _, i (i)}<i class="a"></i>{/each}{#each Array(bar.del) as _, i (i)}<i class="d"></i>{/each}{#each Array(5 - bar.add - bar.del) as _, i (i)}<i></i>{/each}</span
                  >
                {/if}
              </span>
              {#if changes.with_history}
                <span class="who muted">{file.authors.join(', ') || '—'}</span>
              {/if}
            </button>
            {#if open[file.path]}
              <div class="detail">
                {#if changes.with_history && file.commits.length}
                  <ol class="commits">
                    {#each file.commits as commit (commit.hash)}
                      <li>
                        <code>{commit.short || short(commit.hash)}</code>
                        <strong>{commit.author}</strong>
                        <span class="muted">{commitDate(commit.timestamp)}</span>
                        <span class="subject">{commit.subject}</span>
                      </li>
                    {/each}
                  </ol>
                {/if}
                {#if !d}
                  <p class="muted">De diff laden…</p>
                {:else if typeof d === 'string'}
                  <p class="notice error">{d}</p>
                {:else if d.entries.length}
                  {@const changed = d.entries.filter((e) => e.status !== 'unchanged')}
                  {@const unchanged = d.entries.length - changed.length}
                  <table class="entries">
                    <colgroup><col class="c-status" /><col /><col class="c-size" /><col class="c-size" /></colgroup>
                    <thead>
                      <tr><th></th><th>Entry</th><th class="num">Voor</th><th class="num">Na</th></tr>
                    </thead>
                    <tbody>
                      {#each showUnchanged[file.path] ? d.entries : changed as entry (entry.name)}
                        {@const key = `${file.path}\u0000${entry.name}`}
                        {@const ed = entryDiffs[key]}
                        <tr>
                          <td><span class="status s-{entry.status}" title={entry.status}>{letter[entry.status] ?? '?'}</span></td>
                          <td>
                            {#if entry.status === 'unchanged'}
                              <span class="mono muted">{entry.name}</span>
                            {:else}
                              <button class="link mono" onclick={() => toggleEntry(file, entry)} aria-expanded={!!entryOpen[key]}>
                                {entryOpen[key] ? '▾' : '▸'} {entry.name}
                              </button>
                            {/if}
                          </td>
                          <td class="num mono">{size(entry.old_size)}</td>
                          <td class="num mono">{size(entry.new_size)}</td>
                        </tr>
                        {#if entryOpen[key]}
                          <tr class="entry-diff">
                            <td colspan="4">
                              {#if !ed}
                                <p class="muted">Laden…</p>
                              {:else if typeof ed === 'string'}
                                <p class="notice error">{ed}</p>
                              {:else if ed.binary}
                                <p class="muted">Een binaire entry: enkel groottes.</p>
                              {:else}
                                <DiffText diff={ed.diff} truncated={ed.truncated} />
                              {/if}
                            </td>
                          </tr>
                        {/if}
                      {/each}
                    </tbody>
                  </table>
                  {#if unchanged}
                    <button class="link" onclick={() => (showUnchanged[file.path] = !showUnchanged[file.path])}>
                      {showUnchanged[file.path] ? 'Verberg' : 'Toon'} {plural(unchanged, 'ongewijzigde entry', 'ongewijzigde entries')}
                    </button>
                  {/if}
                {:else if d.binary}
                  <p class="muted">Een binair bestand: geen lijn-diff.</p>
                {:else}
                  <DiffText diff={d.diff} truncated={d.truncated} />
                {/if}
              </div>
            {/if}
          </li>
        {/each}
      </ul>
    {/if}
  {/if}
</section>

<style>
  .changes {
    display: grid;
    gap: 0.6rem;
    min-width: 0;
  }
  .head h3 {
    margin: 0;
  }
  .intro {
    margin: 0;
  }
  .add {
    color: var(--keep);
  }
  .del {
    color: var(--revert);
  }
  .authors {
    display: flex;
    flex-wrap: wrap;
    gap: 0.35rem;
    align-items: center;
  }
  .chip {
    min-height: 0;
    padding: 0.15rem 0.6rem;
    border-radius: 999px;
    font-size: 0.85rem;
    background: var(--surface-2);
    border: 1px solid var(--border);
    color: var(--text);
  }
  .chip.active {
    background: var(--info-bg);
    border-color: var(--info);
    color: var(--info);
  }
  .tools {
    gap: 0.8rem;
  }
  .filter {
    max-width: 18rem;
  }
  button.link {
    background: none;
    border: none;
    padding: 0;
    min-height: 0;
    color: var(--focus);
    cursor: pointer;
    text-align: left;
  }
  button.link:disabled {
    color: var(--subtle);
    cursor: default;
  }
  .files {
    list-style: none;
    margin: 0;
    padding: 0;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    overflow: hidden;
  }
  .files > li + li {
    border-top: 1px solid var(--border);
  }
  .file {
    all: unset;
    box-sizing: border-box;
    width: 100%;
    display: grid;
    grid-template-columns: 1rem 1.6rem minmax(0, 1fr) auto minmax(0, 12rem);
    gap: 0.6rem;
    align-items: center;
    padding: 0.45rem 0.7rem;
    cursor: pointer;
  }
  .file:hover,
  .open > .file {
    background: var(--surface-2);
  }
  .file:focus-visible {
    outline: 2px solid var(--focus);
    outline-offset: -2px;
  }
  .caret {
    color: var(--subtle);
  }
  .status {
    display: inline-grid;
    place-items: center;
    width: 1.4rem;
    height: 1.4rem;
    border-radius: 4px;
    font: 600 0.75rem var(--mono);
    background: var(--neutral-bg);
    color: var(--muted);
  }
  .s-added {
    background: var(--keep-bg);
    color: var(--keep);
  }
  .s-modified {
    background: var(--info-bg);
    color: var(--info);
  }
  .s-deleted {
    background: var(--revert-bg);
    color: var(--revert);
  }
  .s-renamed,
  .s-copied,
  .s-type_changed {
    background: var(--warn-bg);
    color: var(--warn);
  }
  .path {
    overflow-wrap: anywhere;
    font-size: 0.85rem;
  }
  .lines {
    font-size: 0.8rem;
    white-space: nowrap;
    display: flex;
    gap: 0.35rem;
    align-items: center;
  }
  .bar {
    display: inline-flex;
    gap: 1px;
  }
  .bar i {
    width: 7px;
    height: 7px;
    border-radius: 1px;
    background: var(--border-strong);
  }
  .bar i.a {
    background: var(--keep);
  }
  .bar i.d {
    background: var(--revert);
  }
  .who {
    font-size: 0.85rem;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .detail {
    display: grid;
    gap: 0.6rem;
    padding: 0.6rem 0.7rem 0.8rem 2.2rem;
    min-width: 0;
  }
  .commits {
    list-style: none;
    margin: 0;
    padding: 0;
    display: grid;
    gap: 0.25rem;
    font-size: 0.85rem;
  }
  .commits li {
    display: grid;
    grid-template-columns: auto auto auto minmax(0, 1fr);
    gap: 0.6rem;
    align-items: baseline;
  }
  .subject {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .entries {
    width: 100%;
    border-collapse: collapse;
    font-size: 0.85rem;
    /* A long diff line must scroll inside its box, not widen the table. */
    table-layout: fixed;
  }
  .c-status {
    width: 2.2rem;
  }
  .c-size {
    width: 5.5rem;
  }
  .entries th {
    text-align: left;
    font-weight: 500;
    color: var(--muted);
    border-bottom: 1px solid var(--border);
    padding: 0.25rem 0.4rem;
  }
  .entries td {
    padding: 0.25rem 0.4rem;
    vertical-align: top;
    overflow-wrap: anywhere;
  }
  .entries .num {
    text-align: right;
    white-space: nowrap;
  }
  .entry-diff td {
    padding: 0.2rem 0 0.6rem;
  }
  @media (max-width: 640px) {
    .file {
      grid-template-columns: 1rem 1.6rem minmax(0, 1fr) auto;
    }
    .who {
      grid-column: 3 / -1;
    }
    .bar {
      display: none;
    }
    .detail {
      padding-left: 0.7rem;
    }
    .commits li {
      grid-template-columns: auto minmax(0, 1fr);
    }
    .commits .muted {
      display: none;
    }
    .c-size {
      width: 4.5rem;
    }
  }
</style>
