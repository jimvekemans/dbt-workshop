<script lang="ts">
  // Voorbeeld (dry run) → confirm → execute, for a release or a patch of a stored analysis. The execution is
  // bound to what the preview saw on origin; anything that would be lost needs an explicit tick. A release branch
  // that exists on origin is refused by the preview exactly as by the run unless it is recreated (`force`): the
  // choice is made before the preview, and the run sends the choice the preview was made with.
  import type { Snippet } from 'svelte';
  import { api, message, type Job } from '$lib/api/client';
  import type {
    AnalysisView,
    OnConflictChoice,
    Outcome,
    StrategyChoice,
    Suggestion,
  } from '$lib/api/types';
  import { plural } from '$lib/format';
  import { hub } from '$lib/status.svelte';
  import ChangesView from './ChangesView.svelte';
  import ConfirmDialog from './ConfirmDialog.svelte';
  import JobLog from './JobLog.svelte';
  import OutcomeView from './OutcomeView.svelte';
  import ProblemCard from './ProblemCard.svelte';

  let {
    view = $bindable(),
    ondone,
    onanalyse,
    next,
  }: {
    view: AnalysisView;
    ondone?: (outcome: Outcome) => void;
    /** Starts a new analysis (the page knows how). */
    onanalyse?: () => void;
    /** The next steps, shown right under the result notice once the branch is on GitLab. */
    next?: Snippet<[Outcome]>;
  } = $props();

  const release = $derived(view.analysis.request.kind === 'release');
  let branch = $state('');
  let force = $state(false);
  let acceptLosses = $state(false);
  let onConflict = $state<OnConflictChoice>('pause');
  let strategy = $state<StrategyChoice>('theirs_hunks');
  let exists = $state(false);
  let previewJob = $state<string | null>(null);
  let runJob = $state<string | null>(null);
  let planned = $state<Outcome | null>(null);
  /** The `force` the shown preview was made with: the run must ask for the same. */
  let previewedForce = $state(false);
  let result = $state<Outcome | null>(null);
  let failure = $state<string | null>(null);
  let notice = $state<string | null>(null);
  let confirming = $state(false);
  let repairJob = $state<string | null>(null);
  /** The board the shown preview was made for; a changed board needs a new voorbeeld. */
  let previewedVersion = $state<number | null>(null);
  /** How many tickets went along (release) or were added (patch) in the run that gave `result`. */
  let resultCount = $state(0);

  $effect(() => {
    branch = view.branch;
  });

  $effect(() => {
    if (!release) return;
    const name = branch;
    api
      .releaseBranches()
      .then((branches) => (exists = branches.some((b) => b.name === name)))
      .catch(() => (exists = false));
  });

  const outcomeOf = (job: Job) =>
    job.result?.type === 'release' || job.result?.type === 'patch' ? job.result.outcome : null;

  const selectable = $derived(view.analysis.tickets.filter((t) => t.selectable));
  /** Release: the tickets that stay in. Patch: the tickets that are added. */
  const along = $derived(release ? selectable.length - view.selection.filter((id) => selectable.some((t) => t.id === id)).length : view.selection.length);
  const nothingAlong = $derived(release && selectable.length > 0 && along === 0);
  const canReopen = $derived(!!planned && !confirming && !runJob && previewedVersion === view.version);
  const losses = $derived(planned?.losses ?? []);
  const canConfirm = $derived(losses.length === 0 || acceptLosses);
  const readOnly = $derived(hub.status?.user ? !hub.status.user.can_release : false);

  async function start(dryRun: boolean) {
    failure = null;
    notice = null;
    try {
      const options = { on_conflict: onConflict, strategy };
      const job = release
        ? await api.release({
            analysis_id: view.id,
            branch,
            dry_run: dryRun,
            force: dryRun ? force : previewedForce,
            ...(dryRun ? {} : { expect: planned?.origin ?? undefined, accept_losses: acceptLosses }),
            ...options,
          })
        : await api.patch({ analysis_id: view.id, dry_run: dryRun, ...options });
      if (dryRun) {
        planned = null;
        acceptLosses = false;
        previewedForce = force;
        previewedVersion = view.version;
        runJob = null;
        result = null;
        previewJob = job.id;
      } else {
        confirming = false;
        result = null;
        resultCount = along;
        runJob = job.id;
      }
    } catch (e) {
      failure = message(e);
      confirming = false;
    }
  }

  /** A conflict suggestion: stop this run, change the board, and preview again. */
  async function suggest(suggestion: Suggestion, job: Job) {
    try {
      await api.resolve(job.id, { action: 'abort', choices: {} });
      const selection = new Set(view.selection);
      if (suggestion.action === 'keep_instead') selection.delete(suggestion.ticket);
      else selection.add(suggestion.ticket);
      view = await api.select(view.id, [...selection], view.version);
      notice = `De taak is gestopt en er is niets naar GitLab gestuurd. Op het bord ${suggestion.action === 'keep_instead' ? `gaat ${suggestion.ticket} nu mee` : release ? `wordt ${suggestion.ticket} nu weggelaten` : `wordt ${suggestion.ticket} nu toegevoegd`}. Maak opnieuw een voorbeeld.`;
      runJob = null;
    } catch (e) {
      failure = message(e);
    }
  }

  async function repair() {
    try {
      repairJob = (await api.repair()).id;
    } catch (e) {
      failure = message(e);
    }
  }

  const problemActions = $derived({
    preview: () => start(true),
    analyse: onanalyse,
    repair,
    recreate: release
      ? () => {
          force = true;
          void start(true);
        }
      : undefined,
    reload: async () => {
      view = await api.analysis(view.id);
    },
  });
</script>

<section class="card">
  <div class="spread">
    <h2>{release ? 'De release aanmaken' : 'De patch toepassen'}</h2>
    <span class="muted">
      {release ? `${plural(along, 'ticket')} gaan mee` : `${plural(view.selection.length, 'ticket')} toegevoegd`}
    </span>
  </div>
  {#if release}
    <!-- Not a field: the branch is the prefix plus the fix version of the analysis. -->
    <p>
      Dit maakt de release branch <code>{branch}</code> aan vanaf {view.analysis.request.source} en laat de tickets weg
      die niet meegaan. De branch komt op GitLab te staan; {view.analysis.request.source} zelf verandert niet. Je ziet
      eerst een voorbeeld: pas na jouw bevestiging gebeurt er iets.
    </p>
    <details class="tech">
      <summary>Technische details: wat er in git gebeurt</summary>
      <p>
        Voor fix version {view.analysis.request.fix_version}: de branch wordt gemaakt vanaf {view.analysis.request.source}
        en per ticket dat niet meegaat wordt een revert gecommit. Daarna wordt de changelog herschreven en de branch
        gepusht met een lease op de hash die het voorbeeld zag.
      </p>
    </details>
    {#if exists}
      <details class="options" open={force}>
        <summary>Opnieuw aanmaken (overschrijft wat er op GitLab staat)</summary>
        <p class="notice warn">
          <code>{branch}</code> staat al op GitLab. Zonder het vinkje hieronder weigert het voorbeeld. Kies je ervoor, dan
          overschrijft de hub wat er nu op GitLab staat.
        </p>
        <label class="inline">
          <input type="checkbox" bind:checked={force} />
          {branch} opnieuw aanmaken en overschrijven (wat alleen daar staat gaat verloren)
        </label>
      </details>
    {/if}
  {:else}
    <p>
      Dit past de gekozen tickets toe op <code>{view.branch}</code> en stuurt het resultaat naar GitLab. main (de
      productielijn) verandert niet; dat gebeurt pas als je de patch live zet. Je ziet eerst een voorbeeld.
    </p>
    <details class="tech">
      <summary>Technische details: wat er in git gebeurt</summary>
      <p>
        Checkt <code>{view.branch}</code> uit zoals die op GitLab staat, activeert weggelaten tickets opnieuw, cherry-pickt
        de merges van de andere (<code>-m 1</code>), herschrijft de changelog en pusht (met een lease).
      </p>
    </details>
  {/if}
  <details class="options">
    <summary>Bij een botsing: {onConflict === 'pause' ? 'stoppen en het me vragen' : 'automatisch oplossen'}{strategy === 'strict' ? ', streng' : ''}</summary>
    <p class="hint">
      Een botsing (conflict) is wanneer twee wijzigingen hetzelfde stuk van een bestand raken en de hub niet zelf kan
      kiezen. De veilige keuze staat al aan.
    </p>
    <fieldset>
      <label class="inline"><input type="radio" bind:group={onConflict} value="pause" /> Stoppen en het me vragen (aanbevolen): de taak wacht en er gaat niets naar GitLab tot jij kiest</label>
      <label class="inline"><input type="radio" bind:group={onConflict} value="theirs" /> Automatisch oplossen in het voordeel van {release ? 'de weglating' : 'de toegevoegde wijziging'}; wat de hub koos staat in het logboek</label>
      <label class="inline"><input type="checkbox" checked={strategy === 'strict'} onchange={(e) => (strategy = e.currentTarget.checked ? 'strict' : 'theirs_hunks')} /> Streng: ook stoppen als dezelfde regels in beide wijzigingen zijn aangepast (standaard neemt de hub dan {release ? 'de weglating' : 'de wijziging'})</label>
    </fieldset>
  </details>
  <div class="row">
    <button class="primary" onclick={() => start(true)} disabled={view.stale || !branch || readOnly}>Voorbeeld maken…</button>
    {#if canReopen}<button onclick={() => (confirming = true)}>Bevestiging opnieuw openen</button>{/if}
    {#if view.stale}<span class="hint">Het ticketoverzicht is verouderd: maak het opnieuw.</span>{/if}
    {#if readOnly}<span class="hint">Je account mag geen releases maken.</span>{/if}
    {#if !branch && !view.stale}<span class="hint">Er is nog geen branch gekozen.</span>{/if}
  </div>
  {#if notice}<p class="notice">{notice}</p>{/if}
  {#if failure}<ProblemCard message={failure} actions={problemActions} />{/if}
  {#if previewJob && !runJob}
    <JobLog
      jobId={previewJob}
      example
      ondone={(job) => {
        planned = outcomeOf(job);
        if (planned) confirming = true;
        else if (job.error) failure = job.error;
      }}
    />
  {/if}
  {#if runJob}
    <JobLog
      jobId={runJob}
      onsuggestion={suggest}
      ondone={(job) => {
        result = outcomeOf(job);
        if (result) ondone?.(result);
        else if (job.error) failure = job.error;
      }}
    />
  {/if}
  {#if repairJob}<JobLog jobId={repairJob} />{/if}
  {#if result}
    {#if result.pushed}
      <div class="result" role="status">
        <strong>
          {release
            ? `${result.branch} staat op GitLab met ${plural(resultCount, 'ticket')}`
            : `${result.branch} is bijgewerkt op GitLab met ${plural(resultCount, 'ticket')} extra`}
        </strong>
        {#if next}{@render next(result)}{/if}
      </div>
    {:else}
      <div class="notice warn" role="status">{result.branch} is niet naar GitLab gestuurd.</div>
    {/if}
    <OutcomeView outcome={result} />
    {#if result.pushed}
      <ChangesView
        scope="dbt"
        from={release ? view.analysis.compare_head : (result.origin?.head ?? view.analysis.compare_head)}
        to={`origin/${result.branch}`}
        title={release ? `${result.branch} vergeleken met ${view.analysis.request.compare}` : `Wat de patch wijzigde op ${result.branch}`}
        intro="Bij elk bestand staan de commits die het wijzigden en hun auteurs."
      />
    {/if}
    {#if result.changelog}
      <details class="tech">
        <summary>Technische details: {result.changelog.path}</summary>
        <pre class="changelog">{result.changelog.content}</pre>
      </details>
    {/if}
  {/if}
</section>

<ConfirmDialog
  bind:open={confirming}
  title={release ? `Release ${branch} aanmaken op GitLab?` : `${view.branch} patchen?`}
  confirmLabel={release ? (previewedForce ? 'Opnieuw aanmaken en overschrijven' : 'Release aanmaken') : 'Patch toepassen'}
  danger={(release && previewedForce) || losses.length > 0 || nothingAlong}
  blocked={!canConfirm}
  onconfirm={() => start(false)}
>
  {#if planned}
    {#if nothingAlong}
      <p class="notice error">
        <strong>Deze release bevat geen enkel ticket: alle {plural(selectable.length, 'ticket')} worden weggelaten.</strong>
        Sluit dit venster en kijk op het bord of dat de bedoeling is.
      </p>
    {/if}
    <p>
      {release
        ? `${branch} wordt aangemaakt en op GitLab gezet, zonder de tickets die niet meegaan.`
        : `${view.branch} krijgt de gekozen tickets erbij en wordt op GitLab bijgewerkt.`}
      Dit is wat er gebeurt:
    </p>
    <OutcomeView outcome={planned} />
    <details class="tech">
      <summary>Technische details: wat er in git gebeurt</summary>
      <p>
        {release
          ? `De branch wordt gemaakt vanaf ${view.analysis.request.source} op ${view.analysis.source_head.slice(0, 8)}.`
          : `Op ${view.branch} bij ${view.analysis.compare_head.slice(0, 8)}.`}
      </p>
    </details>
    {#if losses.length}
      <div class="notice error">
        <strong>Opnieuw aanmaken gooit {plural(losses.length, 'wijziging')} weg die alleen op de bestaande {branch} staan.</strong>
        <p>Vraag de ontwikkelaars ze eerst naar dev te brengen, of ga ermee akkoord dat ze verloren gaan.</p>
        <details class="tech">
          <summary>Technische details: welke wijzigingen</summary>
          <ul>
            {#each losses as lost (lost.commit.hash)}
              <li><code>{lost.commit.short}</code> {lost.commit.subject} <span class="muted">({lost.commit.author})</span></li>
            {/each}
          </ul>
        </details>
        <label class="inline"><input type="checkbox" bind:checked={acceptLosses} /> Ik ga ermee akkoord dat deze wijzigingen verloren gaan</label>
      </div>
    {/if}
    {#if planned.changelog}
      <details class="tech">
        <summary>Technische details: {planned.changelog.path} (de laatste commit van de branch)</summary>
        <pre class="changelog">{planned.changelog.content}</pre>
      </details>
    {/if}
    {#if release && previewedForce && planned.origin?.head}
      <p class="notice warn">De bestaande {branch} op GitLab wordt overschreven, maar alleen als ze nog precies zo staat als in het voorbeeld.</p>
    {/if}
  {/if}
</ConfirmDialog>

<style>
  .result {
    display: grid;
    gap: 0.6rem;
    padding: 1rem 1.1rem;
    border-radius: var(--radius-lg);
    background: var(--keep-bg);
    border: 2px solid var(--keep-border);
    color: var(--text);
  }
  .result > strong {
    font-size: 1.2rem;
    color: var(--keep);
    overflow-wrap: anywhere;
  }
  .options summary {
    cursor: pointer;
    color: var(--muted);
  }
  fieldset {
    border: none;
    padding: 0.4rem 0 0;
    margin: 0;
    display: grid;
    gap: 0.3rem;
  }
  input[type='radio'] {
    width: auto;
    min-height: 0;
  }
  .changelog {
    max-height: 320px;
    overflow: auto;
    font-size: 0.78rem;
    background: var(--surface-2);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    padding: 0.5rem;
    white-space: pre-wrap;
  }
  ul {
    margin: 0.3rem 0;
    padding-left: 1.2rem;
  }
</style>
