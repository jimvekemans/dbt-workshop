<script lang="ts">
  import { page } from '$app/state';
  import { message, vs } from '$lib/api/client';
  import type { MergeOutcome, Pipeline, PlanPreview } from '$lib/api/types';
  import type { Job } from '$lib/api/client';
  import ChangesView from '$lib/components/ChangesView.svelte';
  import ConfirmDialog from '$lib/components/ConfirmDialog.svelte';
  import JobLog from '$lib/components/JobLog.svelte';
  import { commitDate, plural } from '$lib/format';
  import { hub } from '$lib/status.svelte';
  import { envState, may, vaultspeed } from '$lib/vaultspeed.svelte';

  const summary = $derived(hub.status?.vaultspeed ?? null);
  const status = $derived(vaultspeed.status);

  const initial = page.url.searchParams.get('source');
  let environment = $state('');
  let sources = $state<string[]>(initial ? [initial] : []);
  let withPlan = $state(true);
  let previewJob = $state<string | null>(null);
  let runJob = $state<string | null>(null);
  let planned = $state<MergeOutcome | null>(null);
  let plan = $state<PlanPreview | null>(null);
  let result = $state<MergeOutcome | null>(null);
  let pipeline = $state<Pipeline | null>(null);
  let confirming = $state(false);
  let error = $state<string | null>(null);
  let showText = $state(false);

  $effect(() => {
    if (summary?.repo.cloned && !status) void vaultspeed.load();
  });
  $effect(() => {
    // Default: the first environment above LDV that does not have the first source yet.
    if (!environment && status && summary) {
      const first = status.releases.find((r) => sources.includes(r.branch));
      environment =
        summary.environments.slice(1).find((e) => !first?.merged_into.includes(e)) ?? summary.environments[1] ?? '';
    }
  });

  const direct = $derived(!!summary?.direct_merge_environments.includes(environment));
  const env = $derived(status?.environments.find((e) => e.name === environment) ?? null);
  const right = $derived(may(hub.status?.auth, hub.status?.user, environment || 'x', 'push'));
  const releases = $derived(status?.releases ?? []);
  // Zip branches that are not on this environment yet (deployed or staged).
  const zipCandidates = $derived(
    direct && status
      ? status.zips.filter((z) => z.branch && envState(z, environment) === 'none')
      : [],
  );

  function toggle(branch: string) {
    sources = sources.includes(branch) ? sources.filter((s) => s !== branch) : [...sources, branch];
  }

  const outcomeOf = (job: Job) => (job.result?.type === 'vs_merge' ? job.result : null);

  async function preview() {
    error = null;
    planned = null;
    plan = null;
    result = null;
    pipeline = null;
    try {
      previewJob = (
        await vs.merge({ request: { environment, sources }, plan: withPlan, run: { dry_run: true } })
      ).id;
    } catch (e) {
      error = message(e);
    }
  }

  async function execute() {
    confirming = false;
    error = null;
    try {
      runJob = (
        await vs.merge({
          request: { environment, sources },
          expect: planned?.origin_head ?? undefined,
          expect_sources: planned?.source_heads,
        })
      ).id;
    } catch (e) {
      error = message(e);
    }
  }

  // After the push: CI's pipeline for the merge, until it ends.
  $effect(() => {
    const sha = result?.pushed ? result.head : null;
    if (!sha) return;
    let stopped = false;
    void (async () => {
      for (let i = 0; i < 240 && !stopped; i++) {
        try {
          pipeline = await vs.pipeline(sha);
        } catch {
          pipeline = null;
        }
        if (pipeline && ['success', 'failed', 'canceled', 'skipped'].includes(pipeline.status)) return;
        await new Promise((resolve) => setTimeout(resolve, 10000));
      }
    })();
    return () => {
      stopped = true;
    };
  });
</script>

<div class="page">
  <div>
    <h1>Naar een omgeving</h1>
    <p class="muted">
      Merget met het bericht dat GitLab aan een merge request geeft (<code>Merge branch '…' into '…'</code>), waarop de CI
      van het framework deployt; gepusht als jijzelf, met een lease op de omgeving zoals de preview ze zag. Niets wat
      commits van een andere omgeving bevat, kan gemerged worden.
    </p>
  </div>

  {#if !summary?.repo.cloned}
    <p class="notice warn">Clone eerst de framework repository, op de <a href="/vaultspeed">VaultSpeed hub</a>.</p>
  {:else if status}
    <div class="grid-2">
      <section class="card">
        <h2>Omgeving</h2>
        <div class="envs" role="radiogroup" aria-label="Omgeving">
          {#each status.environments as e (e.name)}
            <label class="env" class:selected={environment === e.name}>
              <input type="radio" bind:group={environment} value={e.name} />
              <strong>{e.name}</strong>
              {#if e.automatic}<span class="pill info">automatisch</span>{/if}
              <span class="muted small">{e.head.subject} · {commitDate(e.head.timestamp)}</span>
            </label>
          {/each}
        </div>
        {#if env?.automatic}
          <p class="notice warn">CI merget elke zip branch al in {env.name}; merge hier enkel om bij te benen.</p>
        {/if}
        {#if !right.ok}<p class="notice warn">{right.reason}</p>{/if}
      </section>

      <section class="card">
        <h2>Wat te mergen</h2>
        {#if releases.length}
          <h3>Release branches</h3>
          {#each releases as release (release.branch)}
            <label class="inline source">
              <input type="checkbox" checked={sources.includes(release.branch)} onchange={() => toggle(release.branch)} />
              <span class="mono">{release.branch}</span>
              <span class="muted">{plural(release.zips.length, 'zip')}, {plural(release.pml.length, 'PML')}</span>
              {#if release.merged_into.includes(environment)}<span class="pill keep">al in {environment}</span>{/if}
            </label>
          {/each}
        {:else}
          <p class="muted">Nog geen release branch. <a href="/vaultspeed/release">Bouw er een.</a></p>
        {/if}
        {#if direct}
          <h3>Zip branches <span class="muted small">({environment} neemt ze rechtstreeks)</span></h3>
          {#each zipCandidates.slice(0, 40) as zip (zip.name)}
            <label class="inline source">
              <input type="checkbox" checked={sources.includes(zip.branch ?? '')} onchange={() => zip.branch && toggle(zip.branch)} />
              <span class="mono">{zip.branch}</span>
              <span class="muted">{zip.tickets.map((t) => t.key).join(', ')}</span>
            </label>
          {:else}
            <p class="muted">Elke zip branch staat al op {environment}.</p>
          {/each}
        {/if}
        <p class="hint">Gemerged in de volgorde van aanvinken; het bericht van de laatste merge is wat CI ziet.</p>
      </section>
    </div>

    <section class="card">
      <h2>Preview en push</h2>
      <label class="inline"><input type="checkbox" bind:checked={withPlan} /> Plan ook wat CI zou deployen (offline, tegen de state van {environment || 'de omgeving'} in git)</label>
      <div class="row">
        <button class="primary" onclick={preview} disabled={!environment || sources.length === 0 || !right.ok || !!summary.active_job}>Preview…</button>
        <span class="muted">{sources.join(', ') || 'Kies wat je wilt mergen.'}</span>
      </div>
      {#if error}<p class="notice error">{error}</p>{/if}
      {#if previewJob}
        <JobLog
          jobId={previewJob}
          scope="vaultspeed"
          ondone={(job) => {
            const r = outcomeOf(job);
            planned = r?.outcome ?? null;
            plan = r?.plan ?? null;
            if (!planned && job.error) error = job.error;
          }}
        />
      {/if}
      {#if plan}
        <div class="plan">
          <h3>Wat CI zou deployen op {plan.environment} <span class="muted small">(ledger: {plan.ledger})</span></h3>
          <div class="table-scroll">
            <table>
              <thead><tr><th>Source</th><th>Uitgevoerd</th><th>Overgeslagen</th><th>DAGs</th><th>Problemen</th></tr></thead>
              <tbody>
                {#each plan.sources as source (source.source)}
                  <tr>
                    <td class="mono">{source.source}</td>
                    <td>{source.execute}</td>
                    <td>{source.skip}</td>
                    <td>{source.dags}</td>
                    <td>
                      {#each source.problems as problem, i (i)}<div class="revert-text">{problem}</div>{:else}<span class="muted">—</span>{/each}
                    </td>
                  </tr>
                {/each}
              </tbody>
            </table>
          </div>
          <button class="small ghost" onclick={() => (showText = !showText)}>{showText ? 'Verberg' : 'Toon'} het volledige plan</button>
          {#if showText}<pre class="text">{plan.text}</pre>{/if}
        </div>
      {/if}
      {#if planned && !result}
        <div class="row">
          <button class="primary" onclick={() => (confirming = true)} disabled={!!summary.active_job}>Merge en push {planned.environment}…</button>
          <span class="muted">
            {plural(planned.incoming_zips.length, 'zip')}, {plural(planned.incoming_pml.length, 'PML script')}
            {#if planned.warnings.length}· <span class="warn-text">{plural(planned.warnings.length, 'waarschuwing', 'waarschuwingen')}</span>{/if}
          </span>
        </div>
      {/if}
      {#if runJob}
        <JobLog
          jobId={runJob}
          scope="vaultspeed"
          ondone={(job) => {
            result = outcomeOf(job)?.outcome ?? null;
            if (job.error) error = job.error;
            void vaultspeed.load();
          }}
        />
      {/if}
      {#if result?.pushed}
        <div class="notice ok">
          {result.environment} is gepusht{result.triggers_deploy ? ': CI deployt het nu' : ''}.
          {#if pipeline}
            Pipeline <a href={pipeline.web_url} target="_blank" rel="noreferrer">#{pipeline.id}</a>:
            <span class="pill" class:keep={pipeline.status === 'success'} class:revert={pipeline.status === 'failed'} class:info={['running', 'pending', 'created'].includes(pipeline.status)}>{pipeline.status}</span>
          {:else if hub.status?.auth === 'gitlab'}
            <span class="muted">Wachten op de pipeline van GitLab…</span>
          {/if}
        </div>
      {:else if result}
        <p class="notice ok">Niets nieuws: {result.environment} heeft dit al.</p>
      {/if}
    </section>

    {#if (result ?? planned) && (result ?? planned)!.head !== (result ?? planned)!.origin_head}
      {@const shown = (result ?? planned)!}
      <section class="card">
        <ChangesView
          scope="vaultspeed"
          from={shown.origin_head}
          to={shown.head}
          title={`Wat ${shown.environment} krijgt`}
          intro={`${shown.environment} op ${shown.origin_head.slice(0, 8)} vergeleken met het merge-resultaat${result?.pushed ? ' (gepusht)' : ' van de preview'}. Open een zip om de entries te vergelijken.`}
        />
      </section>
    {/if}
  {:else}
    <p class="muted">{vaultspeed.error ?? 'De branches worden gelezen…'}</p>
  {/if}
</div>

<ConfirmDialog
  bind:open={confirming}
  title={`Mergen naar ${planned?.environment ?? ''}?`}
  confirmLabel={`Merge en push ${planned?.environment ?? ''}`}
  onconfirm={execute}
>
  {#if planned}
    <ul>
      {#each planned.steps as step (step.source)}
        <li><span class="mono">{step.message}</span> — {step.outcome}</li>
      {/each}
    </ul>
    <p>
      Zet klaar: {plural(planned.incoming_zips.length, 'zip')} ({planned.incoming_zips.join(', ') || 'geen'}) en
      {plural(planned.incoming_pml.length, 'PML script')} ({planned.incoming_pml.join(', ') || 'geen'}).
      {#if planned.triggers_deploy}CI deployt ze na de push.{:else}<strong>Deze push triggert geen deploy.</strong>{/if}
    </p>
    {#if planned.warnings.length}
      <div class="notice warn">
        <strong>Nog niet door de onderliggende omgeving:</strong>
        <ul>{#each planned.warnings as w (w.zip)}<li>{w.detail}</li>{/each}</ul>
        <span class="hint">Enkel een waarschuwing: merge toch als dit de bedoeling is.</span>
      </div>
    {/if}
    {#if plan && plan.sources.some((s) => s.problems.length)}
      <p class="notice error">Het plan toont problemen (weigeringen of fouten): de deploy zou erop mislukken.</p>
    {/if}
    <p class="muted">Enkel gepusht als {planned.environment} nog op {planned.origin_head.slice(0, 8)} staat.</p>
  {/if}
</ConfirmDialog>

<style>
  .envs {
    display: grid;
    gap: 0.4rem;
  }
  .env {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 0.5rem;
    padding: 0.45rem 0.6rem;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    cursor: pointer;
  }
  .env.selected {
    border-color: var(--primary);
    background: var(--info-bg);
  }
  .env input {
    width: auto;
    min-height: 0;
  }
  .source {
    display: flex;
    gap: 0.5rem;
    align-items: baseline;
    flex-wrap: wrap;
  }
  .small {
    font-size: 0.85rem;
  }
  h3 {
    margin: 0.6rem 0 0.2rem;
    font-size: 1rem;
  }
  .plan {
    display: grid;
    gap: 0.4rem;
  }
  .text {
    max-height: 360px;
    overflow: auto;
    background: var(--surface-2);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    padding: 0.6rem;
    font-size: 0.8rem;
  }
  .revert-text {
    color: var(--revert);
  }
  .warn-text {
    color: var(--warn);
  }
  ul {
    margin: 0.3rem 0;
    padding-left: 1.2rem;
  }
</style>
