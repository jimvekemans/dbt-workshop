<script lang="ts">
  import type { Snippet } from 'svelte';

  let {
    open = $bindable(false),
    title,
    confirmLabel = 'Bevestigen',
    danger = false,
    busy = false,
    blocked = false,
    onconfirm,
    children,
  }: {
    open?: boolean;
    title: string;
    confirmLabel?: string;
    danger?: boolean;
    busy?: boolean;
    /** The confirm button stays disabled (something still needs ticking). */
    blocked?: boolean;
    onconfirm: () => void;
    children: Snippet;
  } = $props();

  let dialog = $state<HTMLDialogElement>();
  let cancel = $state<HTMLButtonElement>();

  $effect(() => {
    if (!dialog) return;
    if (open && !dialog.open) {
      dialog.showModal();
      // The safe choice gets the focus, not whatever comes first inside the content (a <summary>, a checkbox).
      cancel?.focus();
    }
    if (!open && dialog.open) dialog.close();
  });
</script>

<dialog bind:this={dialog} class:danger onclose={() => (open = false)} aria-labelledby="confirm-title">
  <form method="dialog" class="body">
    <h2 id="confirm-title">{title}</h2>
    <div class="content">{@render children()}</div>
    <div class="actions">
      <button type="submit" class="ghost cancel" bind:this={cancel} disabled={busy}>Annuleren</button>
      <button
        type="button"
        class={danger ? 'danger' : 'primary'}
        disabled={busy || blocked}
        onclick={onconfirm}
      >
        {confirmLabel}
      </button>
    </div>
  </form>
</dialog>

<style>
  dialog {
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    padding: 0;
    width: min(680px, calc(100vw - 2rem));
    max-height: calc(100vh - 3rem);
    background: var(--surface);
    color: var(--text);
    box-shadow: var(--shadow-lg);
  }
  dialog.danger {
    border: 2px solid var(--revert);
  }
  dialog.danger h2 {
    color: var(--revert);
  }
  .cancel {
    border-color: var(--border-strong);
  }
  dialog::backdrop {
    background: rgb(15 20 27 / 0.55);
  }
  .body {
    display: grid;
    gap: 1rem;
    padding: 1.25rem;
  }
  .content {
    display: grid;
    gap: 0.75rem;
    max-height: 60vh;
    overflow: auto;
  }
  .actions {
    display: flex;
    justify-content: flex-end;
    gap: 0.5rem;
  }
</style>
