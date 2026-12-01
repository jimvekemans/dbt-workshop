<script lang="ts">
  // DROP steps in the release DAG, for a new release only: ask whether this DROP needs steps of its own, show the
  // DAG as the release branch has it in an editor, and commit the edit on the release branch (pushed, bound to the
  // branch head that was loaded), so it is part of the release when it is promoted to main.
  import { api, message, type Job } from '$lib/api/client';
  import type { DagEdit, ReleaseDag } from '$lib/api/types';
  import { plural, short } from '$lib/format';
  import { lineDiff } from '$lib/linediff';
  import { hub } from '$lib/status.svelte';
  import CodeEditor from './CodeEditor.svelte';
  import ConfirmDialog from './ConfirmDialog.svelte';
  import DiffText from './DiffText.svelte';
  import JobLog from './JobLog.svelte';

  let {
    branch,
    context = 'release',
    onanswered,
  }: {
    /** The release branch. */
    branch: string;
    /** Where it is shown: right after cutting the release (asks yes or no), or before promoting it. */
    context?: 'release' | 'promote';
    /** The question is answered: `changed` when an edit was committed and pushed. */
    onanswered?: (changed: boolean) => void;
  } = $props();

  type Phase = 'ask' | 'edit' | 'skipped' | 'done';

  let phase = $state<Phase>('ask');
  let dag = $state<ReleaseDag | null>(null);
  let content = $state('');
  let commitMessage = $state('');
  let loading = $state(false);
  let error = $state<string | null>(null);
  let confirming = $state(false);
  let job = $state<string | null>(null);
  let running = $state(false);
  let edit = $state<DagEdit | null>(null);

  const path = $derived(dag?.path ?? hub.status?.defaults.release_dag ?? 'de DAG');
  const prefix = $derived(hub.status?.defaults.branch_prefix ?? 'release/');
  const drop = $derived(branch.startsWith(prefix) ? branch.slice(prefix.length) : branch);
  const original = $derived(dag?.content ?? '');
  const changes = $derived(lineDiff(original, content));
  const changed = $derived(changes.added + changes.removed > 0);
  const readOnly = $derived(hub.status?.user ? !hub.status.user.can_release : false);
  const locked = $derived(!!dag && !dag.editable);
  const busy = $derived(running || !!hub.status?.active_job);

  async function load() {
    loading = true;
    error = null;
    try {
      dag = await api.releaseDag(branch);
      content = dag.content ?? '';
    } catch (e) {
      error = message(e);
    } finally {
      loading = false;
    }
  }

  function open() {
    phase = 'edit';
    edit = null;
    job = null;
    void load();
  }

  function skip() {
    phase = 'skipped';
    onanswered?.(false);
  }

  async function commit() {
    if (!dag) return;
    error = null;
    try {
      const started = await api.saveReleaseDag(branch, {
        content,
        expect: dag.head,
        ...(commitMessage.trim() ? { message: commitMessage.trim() } : {}),
      });
      running = true;
      job = started.id;
    } catch (e) {
      error = message(e);
    } finally {
      confirming = false;
    }
  }

  function finished(done: Job) {
    running = false;
    if (done.result?.type === 'dag') {
      edit = done.result.edit;
      phase = 'done';
      onanswered?.(edit.pushed);
    } else if (done.error) {
      error = done.error;
    }
  }
</script>

<section class="card dag">
  <div class="spread">
    <h2>DROP-stappen in de release-DAG</h2>
    <code class="muted">{path}</code>
  </div>

  {#if phase === 'ask'}
    <p>
      {#if context === 'release'}
        Heeft <strong>{drop}</strong> eigen stappen nodig in de <code>dbt_release</code> DAG, bijvoorbeeld een full
        refresh, een run-operation of een onderhoudsstap die enkel bij deze DROP hoort?
      {:else}
        <strong>{drop}</strong> is een nieuwe release die nog niet op main staat. Heeft ze eigen stappen nodig in de
        <code>dbt_release</code> DAG? Leg ze vast vóór je promoot.
      {/if}
    </p>
    <p class="muted">
      Je bewerkt de DAG zoals ze op <code>{branch}</code> staat. De wijziging wordt daar gecommit en gepusht, en gaat
      zo mee naar main bij de promotie. De source branch wordt niet aangeraakt.
    </p>
    <div class="row">
      <button class="primary" onclick={open}>{context === 'release' ? 'Ja, de DAG bewerken…' : 'De DAG bewerken…'}</button>
      {#if context === 'release'}
        <button onclick={skip}>Nee, de DAG blijft zoals ze is</button>
      {/if}
    </div>
  {:else if phase === 'skipped'}
    <p class="muted">
      Geen DROP-stappen voor {drop}: de DAG blijft zoals ze op <code>{branch}</code> staat.
      <button class="small ghost" onclick={open}>Toch bewerken…</button>
    </p>
  {:else if phase === 'done' && edit}
    <p class="notice ok">
      {#if edit.pushed}
        De DAG is gecommit op <code>{edit.branch}</code> (<code>{short(edit.commit)}</code>) en gepusht: de stappen
        gaan mee naar main bij de promotie.
      {:else}
        De DAG op <code>{edit.branch}</code> was al zo: er is niets gecommit.
      {/if}
    </p>
    <div class="row">
      <button class="small" onclick={open}>Nog iets wijzigen…</button>
    </div>
  {:else}
    {#if loading}
      <p class="muted">De DAG van {branch} laden…</p>
    {/if}
    {#if dag}
      {#if locked}
        <p class="notice warn">Enkel-lezen: {dag.reason}</p>
      {:else if dag.content === null}
        <p class="notice warn"><code>{dag.path}</code> bestaat nog niet op {branch}: opslaan maakt het bestand aan.</p>
      {:else}
        <p class="muted">
          Zoals op <code>{branch}</code> bij <code>{short(dag.head)}</code>. Pas bijvoorbeeld de lijst
          <code>RELEASE_STATEMENTS</code> aan; de stappen lopen in die volgorde.
        </p>
      {/if}
      <CodeEditor bind:value={content} language={dag.path.endsWith('.py') ? 'python' : 'text'} readonly={locked} tall label={`Inhoud van ${dag.path} op ${branch}`} />
      {#if !locked}
        <label>
          Commit message
          <input bind:value={commitMessage} placeholder={`Release DAG steps ${drop}`} disabled={busy} />
          <span class="hint">Leeg laten kan. Zet er geen ticketnummer in: de analyses lezen dat als een ticketwijziging.</span>
        </label>
        <div class="row">
          <button class="primary" onclick={() => (confirming = true)} disabled={!changed || busy || readOnly || !content.trim()}>
            Committen op {branch} en pushen…
          </button>
          <button onclick={() => (content = original)} disabled={!changed || busy}>Wijzigingen ongedaan maken</button>
          <button class="ghost" onclick={() => void load()} disabled={busy || loading} title="Haalt de DAG opnieuw op van de release branch; je wijzigingen hier gaan verloren">Opnieuw laden</button>
          {#if context === 'release' && !job}
            <button class="ghost" onclick={skip} disabled={busy}>Toch geen DROP-stappen</button>
          {/if}
          <span class="hint">
            {#if changed}
              {plural(changes.added, 'lijn', 'lijnen')} toegevoegd, {changes.removed} verwijderd
            {:else}
              Nog niets gewijzigd
            {/if}
            {#if readOnly}· je account mag niet releasen{/if}
          </span>
        </div>
      {/if}
    {/if}
    {#if error}
      <p class="notice error">{error}</p>
    {/if}
    {#if job}
      <JobLog jobId={job} ondone={finished} />
    {/if}
  {/if}
</section>

<ConfirmDialog
  bind:open={confirming}
  title={`${path} committen op ${branch}?`}
  confirmLabel="Committen en pushen"
  onconfirm={commit}
>
  <p>
    Eén commit op <code>{branch}</code> met enkel dit bestand ({plural(changes.added, 'lijn', 'lijnen')} toegevoegd,
    {changes.removed} verwijderd), gepusht als de branch nog op <code>{short(dag?.head)}</code> staat.
  </p>
  <div class="review">
    <DiffText diff={changes.diff} />
  </div>
</ConfirmDialog>

<style>
  .dag h2 {
    margin: 0;
  }
  .dag code.muted {
    overflow-wrap: anywhere;
  }
  .review {
    max-height: 50vh;
    overflow: auto;
  }
</style>
