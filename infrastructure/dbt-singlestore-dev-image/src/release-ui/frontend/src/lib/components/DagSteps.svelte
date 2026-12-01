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
  import ProblemCard from './ProblemCard.svelte';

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
    <h2>Extra stappen in Airflow (de dbt_release DAG)</h2>
  </div>

  {#if phase === 'ask'}
    <p>
      {#if context === 'release'}
        Heeft deze release extra stappen nodig in Airflow (de <code>dbt_release</code> DAG), bijvoorbeeld een tabel die
        volledig herladen moet worden? Andere voorbeelden zijn een run-operation of een onderhoudsstap die enkel bij
        <strong>{drop}</strong> hoort.
      {:else}
        <strong>{drop}</strong> is een nieuwe release die nog niet op main staat. Heeft ze extra stappen nodig in
        Airflow (de <code>dbt_release</code> DAG), bijvoorbeeld een tabel die volledig herladen moet worden? Leg ze vast
        vóór je live zet.
      {/if}
    </p>
    <p class="muted">
      Dit gaat over de release-stappen die Airflow uitvoert bij deze DROP. De wijziging wordt op <code>{branch}</code>
      opgeslagen en gaat zo mee naar main bij het live zetten.
    </p>
    <div class="row">
      {#if context === 'release'}
        <button onclick={skip}>Nee, geen extra stappen</button>
      {/if}
      <button class="primary" onclick={open}>Ja, ik bewerk ze nu (voor ontwikkelaars)</button>
    </div>
    <p class="hint">Weet je het niet: vraag het aan een ontwikkelaar. Dit kan tot de release live staat.</p>
    <details class="tech">
      <summary>Technische details</summary>
      <p>Het bestand: <code>{path}</code>. De source branch wordt niet aangeraakt.</p>
    </details>
  {:else if phase === 'skipped'}
    <p class="muted">
      Geen extra stappen voor {drop}.
      <button class="small ghost" onclick={open}>Toch bewerken…</button>
    </p>
  {:else if phase === 'done' && edit}
    <p class="notice ok">
      {#if edit.pushed}
        De release-stappen zijn opgeslagen op <code>{edit.branch}</code> en staan op GitLab: ze gaan mee naar main bij het
        live zetten.
      {:else}
        De release-stappen op <code>{edit.branch}</code> waren al zo: er is niets opgeslagen.
      {/if}
    </p>
    <details class="tech">
      <summary>Technische details</summary>
      <p>Commit <code>{short(edit.commit)}</code> in <code>{path}</code>.</p>
    </details>
    <div class="row">
      <button class="small" onclick={open}>Nog iets wijzigen…</button>
    </div>
  {:else}
    {#if loading}
      <p class="muted">De release-stappen van {branch} laden…</p>
    {/if}
    {#if dag}
      {#if locked}
        <p class="notice warn">Je kan dit niet aanpassen: {dag.reason}</p>
      {:else if dag.content === null}
        <p class="notice warn">Op {branch} bestaat dit bestand nog niet: opslaan maakt het aan.</p>
      {:else}
        <p class="muted">
          Dit zijn de stappen zoals ze nu op <code>{branch}</code> staan. Pas bijvoorbeeld de lijst
          <code>RELEASE_STATEMENTS</code> aan; de stappen lopen in die volgorde.
        </p>
      {/if}
      <CodeEditor bind:value={content} language={dag.path.endsWith('.py') ? 'python' : 'text'} readonly={locked} tall label={`Inhoud van ${dag.path} op ${branch}`} />
      {#if !locked}
        <label>
          Omschrijving van de wijziging (optioneel)
          <input bind:value={commitMessage} placeholder={`bv. Release-stappen ${drop}`} disabled={busy} />
          <span class="hint">Zet er geen ticketnummer in: de ticketoverzichten lezen dat als een ticketwijziging.</span>
        </label>
        <div class="row">
          <button class="primary" onclick={() => (confirming = true)} disabled={!changed || busy || readOnly || !content.trim()}>
            Opslaan op {branch}…
          </button>
          <button onclick={() => (content = original)} disabled={!changed || busy}>Wijzigingen ongedaan maken</button>
          <button class="ghost" onclick={() => void load()} disabled={busy || loading}>Opnieuw laden (wijzigingen hier gaan verloren)</button>
          {#if context === 'release' && !job}
            <button class="ghost" onclick={skip} disabled={busy}>Toch geen extra stappen</button>
          {/if}
          <span class="hint">
            {#if changed}
              {plural(changes.added, 'lijn', 'lijnen')} toegevoegd, {changes.removed} verwijderd
            {:else}
              Nog niets gewijzigd
            {/if}
            {#if readOnly}· je account mag niet releasen{/if}
            {#if changed && !content.trim()}· het bestand mag niet leeg zijn{/if}
          </span>
        </div>
        <details class="tech">
          <summary>Technische details</summary>
          <p>Het bestand: <code>{dag.path}</code>{#if dag.head} · release branch op <code>{short(dag.head)}</code>{/if}</p>
        </details>
      {/if}
    {/if}
    {#if error}
      <ProblemCard message={error} actions={{ reload: () => load() }} />
    {/if}
    {#if job}
      <JobLog jobId={job} ondone={finished} />
    {/if}
  {/if}
</section>

<ConfirmDialog
  bind:open={confirming}
  title={`De release-stappen opslaan op ${branch}?`}
  confirmLabel="Opslaan en naar GitLab sturen"
  onconfirm={commit}
>
  <p>
    Alleen dit ene bestand wordt aangepast op <code>{branch}</code>: {plural(changes.added, 'lijn', 'lijnen')} erbij,
    {changes.removed} eraf. Het staat daarna op GitLab. Dit gebeurt alleen als de branch nog zo staat als toen je de
    stappen opende.
  </p>
  <details class="tech">
    <summary>Technische details</summary>
    <p>Eén commit in <code>{path}</code>, gepusht als de branch nog op <code>{short(dag?.head)}</code> staat.</p>
  </details>
  <div class="review">
    <DiffText diff={changes.diff} />
  </div>
</ConfirmDialog>

<style>
  .dag h2 {
    margin: 0;
  }
  .review {
    max-height: 50vh;
    overflow: auto;
  }
</style>
