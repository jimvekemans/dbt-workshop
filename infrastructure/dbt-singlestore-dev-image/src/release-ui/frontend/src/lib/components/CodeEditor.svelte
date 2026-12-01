<script lang="ts">
  // A small code editor (CodeMirror 6): SQL highlighting for .sql files, Python for the release DAG (its grammar is
  // loaded on demand, so only the page that edits Python downloads it), plain text otherwise.
  import { sql } from '@codemirror/lang-sql';
  import { Compartment, EditorState } from '@codemirror/state';
  import { EditorView, basicSetup } from 'codemirror';
  import { untrack } from 'svelte';

  let {
    value = $bindable(''),
    language = 'sql',
    readonly = false,
    tall = false,
    label,
  }: {
    value?: string;
    language?: 'sql' | 'python' | 'text';
    readonly?: boolean;
    /** Room for a whole file (a DAG) instead of a snippet. */
    tall?: boolean;
    label: string;
  } = $props();

  let host = $state<HTMLDivElement>();
  let view: EditorView | null = null;

  $effect(() => {
    if (!host) return;
    // Where the Python grammar goes once it has arrived; until then (or when it fails to load) the text is plain.
    const lazyLanguage = new Compartment();
    const editor = new EditorView({
      parent: host,
      state: EditorState.create({
        // Read without tracking: typing sets `value`, and that must not build the editor anew (the cursor and the
        // focus would be lost on every key). A value from outside is applied by the effect below.
        doc: untrack(() => value),
        extensions: [
          basicSetup,
          ...(language === 'sql' ? [sql()] : []),
          lazyLanguage.of([]),
          EditorState.readOnly.of(readonly),
          EditorView.contentAttributes.of({ 'aria-label': label }),
          EditorView.updateListener.of((update) => {
            if (update.docChanged) value = update.state.doc.toString();
          }),
        ],
      }),
    });
    view = editor;
    let destroyed = false;
    if (language === 'python') {
      import('@codemirror/lang-python')
        .then(({ python }) => {
          if (!destroyed) editor.dispatch({ effects: lazyLanguage.reconfigure(python()) });
        })
        .catch(() => undefined);
    }
    return () => {
      destroyed = true;
      editor.destroy();
      view = null;
    };
  });

  // A new value from outside (another file loaded) replaces the document.
  $effect(() => {
    const next = value;
    if (view && view.state.doc.toString() !== next) {
      view.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: next } });
    }
  });
</script>

<div class="editor" class:tall bind:this={host}></div>

<style>
  .editor {
    border: 1px solid var(--border-strong);
    border-radius: var(--radius);
    overflow: hidden;
    background: var(--surface);
    font-size: 0.85rem;
  }
  .editor :global(.cm-editor) {
    max-height: 420px;
    min-height: 160px;
  }
  .editor.tall :global(.cm-editor) {
    max-height: min(70vh, 720px);
  }
  .editor :global(.cm-scroller) {
    font-family: var(--mono);
  }
  .editor :global(.cm-editor.cm-focused) {
    outline: 2px solid var(--focus);
  }
</style>
