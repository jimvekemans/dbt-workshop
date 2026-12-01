<script lang="ts">
  import { page } from '$app/state';
  import { message, vs } from '$lib/api/client';
  import type { MergeOutcome, Pipeline, PlanPreview } from '$lib/api/types';
  import type { Job } from '$lib/api/client';
  import ChangesView from '$lib/components/ChangesView.svelte';
  import ConfirmDialog from '$lib/components/ConfirmDialog.svelte';
  import JobLog from '$lib/components/JobLog.svelte';
  import ProblemCard from '$lib/components/ProblemCard.svelte';
  import Stepper from '$lib/components/Stepper.svelte';
  import { mergeStepLabel, pipelineStatusLabel } from '$lib/labels';
  import { vaultspeedPath } from '$lib/paths';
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
  let defaultNote = $state('');
  let exampleDone = $state<HTMLElement>();

  $effect(() => {
    if (summary?.repo.cloned && !status) void vaultspeed.load();
  });
  $effect(() => {
    // Default: the first environment above LDV that does not have the first source yet.
    if (!environment && status && summary) {
      const first = status.releases.find((r) => sources.includes(r.branch));
      const pick = summary.environments.slice(1).find((e) => !first?.merged_into.includes(e));
      environment = pick ?? summary.environments[1] ?? '';
      defaultNote = first
        ? pick
          ? `${pick} is voorgeselecteerd: dat is de eerste omgeving boven ${summary.environments[0]} waar ${first.branch} nog niet op staat.`
          : `${first.branch} staat al op elke omgeving; ${environment} is voorgeselecteerd, de eerste boven ${summary.environments[0]}.`
        : `${environment} is voorgeselecteerd: de eerste omgeving boven ${summary.environments[0]}, want de laagste krijgt zijn zips vanzelf.`;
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

  // The order the environments are filled in, in words, from the configured ones (lowest first).
  const order = $derived(status?.environments ?? []);
  const nextEnvironment = $derived.by(() => {
    const at = order.findIndex((e) => e.name === result?.environment);
    return at >= 0 ? (order[at + 1]?.name ?? null) : null;
  });
  const whyNoExample = $derived(
    summary?.active_job
      ? 'Er loopt al een taak: wacht tot die klaar is.'
      : !environment
        ? 'Kies eerst een omgeving.'
        : sources.length === 0
          ? 'Kies eerst wat je naar de omgeving wilt sturen.'
          : !right.ok
            ? (right.reason ?? 'Je mag deze omgeving niet wijzigen.')
            : '',
  );

  // The same sources, one environment further: a fresh example is needed, so the results are cleared.
  function sendNext(next: string) {
    environment = next;
    planned = null;
    plan = null;
    result = null;
    pipeline = null;
    previewJob = null;
    runJob = null;
    window.scrollTo({ top: 0, behavior: 'smooth' });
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
  <Stepper {...vaultspeedPath('merge', hub.status)} />
  <div>
    <h1>Een release naar een omgeving sturen</h1>
    <p class="muted">
      Hier zet je een release branch (of, waar dat mag, losse zip branches) op een omgeving. Aan het eind staat de wijziging op
      GitLab en rolt CI ze uit op die omgeving. Eerst maak je een voorbeeld: daarmee wijzigt er niets.
    </p>
    <p class="hint">
      Een release branch (<code>{summary?.release_prefix ?? 'feature/'}…</code>: bij VaultSpeed heet de release branch zo) stel je samen op de vorige
      pagina. Een zip branch (<code>{summary?.zip_prefix ?? 'release/'}…</code>) maakt VaultSpeed zelf aan per generatie.
    </p>
  </div>

  {#if !summary?.repo.cloned}
    <p class="notice warn">Haal eerst de werkkopie van de repository op, op de <a href="/vaultspeed#werkkopie">VaultSpeed-pagina</a>.</p>
  {:else if status}
    <section class="card">
      <h2>In welke volgorde</h2>
      <p>
        {#each order as e, i (e.name)}{#if i > 0}{i === 1 ? ', daarna ' : ' en '}{/if}<strong>{e.name}</strong>{/each}.
        {#if order[0]?.automatic}
          {order[0].name} krijgt elke zip vanzelf: CI voegt ze er zelf samen. Hier stuur je dus naar
          {order
            .slice(1)
            .map((e) => e.name)
            .join(', ')}, de een na de ander, in die volgorde.
        {/if}
      </p>
      {#if defaultNote}<p class="hint">{defaultNote}</p>{/if}
    </section>

    <div class="grid-2">
      <section class="card">
        <h2>Omgeving</h2>
        <div class="envs" role="radiogroup" aria-label="Omgeving">
          {#each status.environments as e (e.name)}
            <label class="env" class:selected={environment === e.name}>
              <input type="radio" bind:group={environment} value={e.name} />
              <strong>{e.name}</strong>
              {#if e.automatic}<span class="pill info">automatisch</span>{/if}
              {#if e.direct_zips}<span class="pill">rechtstreekse zips</span>{/if}
              <span class="muted small">{e.head.subject} · {commitDate(e.head.timestamp)}</span>
            </label>
          {/each}
        </div>
        <p class="hint">
          Automatisch: CI voegt hier elke zip branch zelf samen. Rechtstreekse zips: deze omgeving mag losse zip branches krijgen,
          de andere enkel release branches.
        </p>
        {#if env?.automatic}
          <p class="notice warn">CI voegt elke zip branch al samen in {env.name}; hier iets samenvoegen heeft enkel zin om bij te benen.</p>
        {/if}
        {#if !right.ok}<p class="notice warn">{right.reason}</p>{/if}
      </section>

      <section class="card">
        <h2>Wat gaat erheen</h2>
        {#if releases.length}
          <h3>Release branches</h3>
          <p class="hint">Gebruik een release branch voor het gewone werk: een vaste set zips en PML scripts die samen op een omgeving komt.</p>
          {#each releases as release (release.branch)}
            <label class="inline source">
              <input type="checkbox" checked={sources.includes(release.branch)} onchange={() => toggle(release.branch)} />
              <span class="mono">{release.branch}</span>
              <span class="muted">{plural(release.zips.length, 'zip')}, {plural(release.pml.length, 'PML script')}</span>
              {#if release.merged_into.includes(environment)}<span class="pill keep">staat al op {environment}</span>{/if}
            </label>
          {/each}
        {:else}
          <p class="muted">Nog geen release branch. <a href="/vaultspeed/release">Stel er een samen.</a></p>
        {/if}
        {#if direct}
          <h3>Zip branches <span class="muted small">({environment} neemt ze rechtstreeks)</span></h3>
          <p class="hint">Kies een losse zip branch enkel als die zip nu al naar {environment} moet, buiten een release om.</p>
          {#each zipCandidates.slice(0, 40) as zip (zip.name)}
            <label class="inline source">
              <input type="checkbox" checked={sources.includes(zip.branch ?? '')} onchange={() => zip.branch && toggle(zip.branch)} />
              <span class="mono">{zip.branch}</span>
              <span class="muted">{zip.tickets.map((t) => t.key).join(', ')}</span>
            </label>
          {:else}
            <p class="muted">Elke zip branch staat al op {environment}.</p>
          {/each}
        {:else if environment}
          <p class="hint">{environment} neemt enkel release branches, geen losse zip branches.</p>
        {/if}
        <p class="hint">Ze worden samengevoegd in de volgorde waarin je ze aanvinkt.</p>
      </section>
    </div>

    <section class="card">
      <h2>Voorbeeld en versturen</h2>
      <label class="inline"><input type="checkbox" bind:checked={withPlan} /> Toon ook wat er op {environment || 'de omgeving'} uitgerold zou worden</label>
      <p class="hint">Dit rekent het offline uit, tegen de toestand van {environment || 'de omgeving'} in git. Er wordt niets uitgerold.</p>
      <div class="row">
        <button class="primary" onclick={preview} disabled={!!whyNoExample}>Voorbeeld…</button>
        {#if whyNoExample}<span class="hint">{whyNoExample}</span>{:else}<span class="muted">{sources.join(', ')}</span>{/if}
      </div>
      {#if error}
        <ProblemCard message={error} actions={{ preview: whyNoExample ? undefined : preview, sync: () => void vs.sync().then(() => vaultspeed.load()) }} />
      {/if}
      {#if previewJob}
        <JobLog
          jobId={previewJob}
          scope="vaultspeed"
          example
          ondone={(job) => {
            const r = outcomeOf(job);
            planned = r?.outcome ?? null;
            plan = r?.plan ?? null;
            if (!planned && job.error) error = job.error;
            if (planned) {
              confirming = true;
              queueMicrotask(() => exampleDone?.scrollIntoView({ block: 'center' }));
            }
          }}
        />
      {/if}
      {#if plan}
        <div class="plan">
          <h3>Wat er op {plan.environment} uitgerold zou worden</h3>
          <div class="table-scroll">
            <table>
              <thead><tr><th>Zip of release</th><th>Wordt uitgevoerd</th><th>Overgeslagen</th><th>DAGs</th><th>Problemen</th></tr></thead>
              <tbody>
                {#each plan.sources as source (source.source)}
                  <tr>
                    <td class="mono">{source.source}</td>
                    <td>{source.execute}</td>
                    <td>{source.skip}</td>
                    <td>{source.dags}</td>
                    <td>
                      {#each source.problems as problem, i (i)}<div class="revert-text">{problem}</div>{:else}<span class="muted">geen</span>{/each}
                    </td>
                  </tr>
                {/each}
              </tbody>
            </table>
          </div>
          <details class="tech">
            <summary>Technische details</summary>
            <p>Ledger: {plan.ledger}</p>
            <pre class="text">{plan.text}</pre>
          </details>
        </div>
      {/if}
      {#if planned && !result}
        <div class="notice ok" bind:this={exampleDone} role="status">
          <strong>Het voorbeeld is klaar: er is nog niets gewijzigd.</strong>
          <p>
            {planned.environment} zou {plural(planned.incoming_zips.length, 'zip')} en {plural(planned.incoming_pml.length, 'PML script')} krijgen.
            Volgende stap: stuur ze naar {planned.environment}. Daarna rolt CI ze uit.
          </p>
          {#if planned.warnings.length}
            <div class="notice warn">
              <strong>{plural(planned.warnings.length, 'waarschuwing', 'waarschuwingen')}</strong>
              <p>Enkel een waarschuwing: je kan toch versturen als dit de bedoeling is. Het risico is dat de zip nog niet op de vorige omgeving uitgerold is.</p>
              <ul>
                {#each planned.warnings as w (w.zip)}<li><span class="mono">{w.zip}</span> is nog niet uitgerold op {w.lower}</li>{/each}
              </ul>
              <details class="tech">
                <summary>Melding</summary>
                <ul>{#each planned.warnings as w (w.zip)}<li>{w.detail}</li>{/each}</ul>
              </details>
            </div>
          {/if}
          <div class="row">
            <button class="primary" onclick={() => (confirming = true)} disabled={!!summary.active_job}>Naar {planned.environment} sturen…</button>
          </div>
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
        <div class="notice ok big" role="status">
          <strong>{result.environment} staat op GitLab</strong>
          <p>
            {#if result.triggers_deploy}De uitrol loopt nu in GitLab CI. Dat kan even duren.{:else}Deze wijziging start geen uitrol.{/if}
          </p>
          {#if pipeline}
            <p>
              Pipeline <a href={pipeline.web_url} target="_blank" rel="noreferrer">#{pipeline.id} op GitLab</a>:
              <span class="pill" class:keep={pipeline.status === 'success'} class:revert={pipeline.status === 'failed'} class:info={['running', 'pending', 'created'].includes(pipeline.status)}>{pipelineStatusLabel(pipeline.status)}</span>
            </p>
          {:else if hub.status?.auth === 'gitlab'}
            <p class="muted">Wachten op de pipeline van GitLab…</p>
          {/if}
          <p>
            {#if nextEnvironment}
              Daarna: stuur de release naar {nextEnvironment}, als {result.environment} in orde is.
            {:else}
              Dit was de laatste omgeving.
            {/if}
          </p>
          {#if nextEnvironment}
            <div class="row">
              <button class="primary" onclick={() => sendNext(nextEnvironment)}>Naar {nextEnvironment} sturen…</button>
            </div>
          {/if}
        </div>
      {:else if result}
        <p class="notice ok" role="status">Niets nieuws: {result.environment} heeft dit al.</p>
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
          intro={`${shown.environment} op ${shown.origin_head.slice(0, 8)} vergeleken met het resultaat${result?.pushed ? ' dat verstuurd is' : ' van het voorbeeld'}. Open een zip om de entries te vergelijken.`}
        />
      </section>
    {/if}
  {:else}
    <p class="muted">{vaultspeed.error ?? 'De branches worden gelezen…'}</p>
  {/if}
</div>

<ConfirmDialog
  bind:open={confirming}
  title={`Naar ${planned?.environment ?? ''} sturen?`}
  confirmLabel={`Naar ${planned?.environment ?? ''} sturen`}
  onconfirm={execute}
>
  {#if planned}
    <p>
      {planned.environment} krijgt {plural(planned.incoming_zips.length, 'zip')} ({planned.incoming_zips.join(', ') || 'geen'}) en
      {plural(planned.incoming_pml.length, 'PML script')} ({planned.incoming_pml.join(', ') || 'geen'}). De wijziging gaat naar GitLab en
      het gebeurt alleen als {planned.environment} daar nog zo staat als in het voorbeeld.
      {#if planned.triggers_deploy}CI rolt ze daarna uit.{:else}<strong>Deze wijziging start geen uitrol.</strong>{/if}
    </p>
    <ul>
      {#each planned.steps as step (step.source)}
        <li><span class="mono">{step.source}</span>: {mergeStepLabel[step.outcome]}</li>
      {/each}
    </ul>
    {#if planned.warnings.length}
      <div class="notice warn">
        <strong>Nog niet uitgerold op de vorige omgeving:</strong>
        <ul>{#each planned.warnings as w (w.zip)}<li><span class="mono">{w.zip}</span> op {w.lower}</li>{/each}</ul>
        <span class="hint">Enkel een waarschuwing: je kan toch versturen als dit de bedoeling is.</span>
      </div>
    {/if}
    {#if plan && plan.sources.some((s) => s.problems.length)}
      <p class="notice error">Het plan toont problemen (weigeringen of fouten): de uitrol zou erop mislukken.</p>
    {/if}
    <details class="tech">
      <summary>Technische details</summary>
      <p>Enkel gepusht als {planned.environment} nog op <code>{planned.origin_head.slice(0, 8)}</code> staat (lease).</p>
      <ul>{#each planned.steps as step (step.source)}<li><code>{step.message}</code></li>{/each}</ul>
    </details>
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
  .big {
    font-size: 1.05rem;
    padding: 1rem 1.2rem;
  }
  .revert-text {
    color: var(--revert);
  }
  ul {
    margin: 0.3rem 0;
    padding-left: 1.2rem;
  }
</style>
