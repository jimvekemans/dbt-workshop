<script lang="ts">
  // A unified diff with old/new line numbers, additions and removals colored.
  let { diff, truncated = false }: { diff: string; truncated?: boolean } = $props();

  type Line = { kind: 'add' | 'del' | 'ctx' | 'hunk' | 'meta'; text: string; old?: number; new?: number };

  const lines = $derived.by(() => {
    const out: Line[] = [];
    let oldLine = 0;
    let newLine = 0;
    let inHunk = false;
    for (const text of diff.replace(/\n$/, '').split('\n')) {
      const hunk = /^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@/.exec(text);
      if (hunk) {
        oldLine = Number(hunk[1]);
        newLine = Number(hunk[2]);
        inHunk = true;
        out.push({ kind: 'hunk', text });
      } else if (!inHunk || text.startsWith('diff --git')) {
        inHunk = false;
        out.push({ kind: 'meta', text });
      } else if (text.startsWith('+')) {
        out.push({ kind: 'add', text: text.slice(1), new: newLine++ });
      } else if (text.startsWith('-')) {
        out.push({ kind: 'del', text: text.slice(1), old: oldLine++ });
      } else if (text.startsWith('\\')) {
        out.push({ kind: 'meta', text });
      } else {
        out.push({ kind: 'ctx', text: text.slice(1), old: oldLine++, new: newLine++ });
      }
    }
    // The header lines (diff --git, index, ---/+++) say nothing the table does not.
    return out.filter((l) => l.kind !== 'meta' || l.text.startsWith('\\') || l.text.startsWith('Binary'));
  });
</script>

{#if lines.length === 0}
  <p class="muted empty">Geen verschil in tekst (enkel de mode, of er is niets gewijzigd).</p>
{:else}
  <div class="diff" role="table" aria-label="Diff">
    {#each lines as line, i (i)}
      <div class="line {line.kind}" role="row">
        <span class="num" role="cell">{line.old ?? ''}</span>
        <span class="num" role="cell">{line.new ?? ''}</span>
        <span class="sign" role="cell" aria-hidden="true">{line.kind === 'add' ? '+' : line.kind === 'del' ? '−' : ''}</span>
        <span class="text" role="cell">{line.text}</span>
      </div>
    {/each}
  </div>
{/if}
{#if truncated}<p class="hint">De diff is afgekapt op 256 KB.</p>{/if}

<style>
  .diff {
    font-family: var(--mono);
    font-size: 0.8rem;
    line-height: 1.45;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    overflow: auto;
    max-height: 32rem;
    background: var(--surface);
  }
  .line {
    display: grid;
    grid-template-columns: 3.2rem 3.2rem 1.2rem minmax(0, max-content);
    min-width: max-content;
  }
  .num {
    color: var(--subtle);
    text-align: right;
    padding-right: 0.5rem;
    user-select: none;
    border-right: 1px solid var(--border);
  }
  .num + .num {
    border-right: none;
  }
  .sign {
    text-align: center;
    user-select: none;
  }
  .text {
    white-space: pre;
    padding-right: 1rem;
  }
  .add {
    background: var(--keep-bg);
  }
  .add .sign,
  .add .text {
    color: var(--keep);
  }
  .del {
    background: var(--revert-bg);
  }
  .del .sign,
  .del .text {
    color: var(--revert);
  }
  .hunk {
    background: var(--info-bg);
    color: var(--info);
  }
  .hunk .text,
  .meta .text {
    grid-column: 1 / -1;
  }
  .hunk .num,
  .hunk .sign,
  .meta .num,
  .meta .sign {
    display: none;
  }
  .hunk .text {
    padding: 0.1rem 0.6rem;
  }
  .meta {
    color: var(--muted);
    font-style: italic;
  }
  .meta .text {
    padding: 0.1rem 0.6rem;
  }
  .empty {
    margin: 0;
  }
  @media (max-width: 640px) {
    .line {
      grid-template-columns: 2.4rem 2.4rem 1rem minmax(0, max-content);
    }
  }
</style>
