<script lang="ts">
  import { page } from '$app/state';
  import { message, vs } from '$lib/api/client';
  import type { BuildOutcome, BuildRequest, PmlChange, ZipRow } from '$lib/api/types';
  import type { Job } from '$lib/api/client';
  import CodeEditor from '$lib/components/CodeEditor.svelte';
  import ChangesView from '$lib/components/ChangesView.svelte';
  import ConfirmDialog from '$lib/components/ConfirmDialog.svelte';
  import JobLog from '$lib/components/JobLog.svelte';
  import ProblemCard from '$lib/components/ProblemCard.svelte';
  import Stepper from '$lib/components/Stepper.svelte';
  import { mergeStepLabel, serviceState, zipStateLabel } from '$lib/labels';
  import { vaultspeedPath } from '$lib/paths';
  import { capRows, ROW_CAP } from '$lib/caprows';
  import { matcher } from '$lib/filter';
  import { commitDate, plural } from '$lib/format';
  import { MAX_PML_BYTES, MAX_SCRIPT_BYTES, pmlNameOf, pmlNameProblem } from '$lib/pml';
  import { hub } from '$lib/status.svelte';
  import { DROP, envState, envTitle, fixVersionOf, may, releaseSuggestions, vaultspeed } from '$lib/vaultspeed.svelte';

  const summary = $derived(hub.status?.vaultspeed ?? null);
  const status = $derived(vaultspeed.status);

  let drop = $state(page.url.searchParams.get('drop') ?? '');
  let chosen = $state<Record<string, boolean>>({});
  let proposedFor = $state('');
  let showAll = $state(false);
  let filter = $state('');
  // The list shows 25 rows and scrolls for the rest, unless asked for all of them at once.
  let uncapped = $state(false);

  // PML scripts: what the release branch has, and the edits made here.
  type Script = { name: string; original: string | null; content: string; removed: boolean };
  let scripts = $state<Script[]>([]);
  let scriptsFor = $state('');
  let openScript = $state<string | null>(null);
  let newName = $state('');
  let fileInput = $state<HTMLInputElement>();
  let scriptNote = $state<{ done: string[]; problems: string[] } | null>(null);

  let recreate = $state(false);
  let acceptLosses = $state(false);
  let previewJob = $state<string | null>(null);
  let runJob = $state<string | null>(null);
  let planned = $state<BuildOutcome | null>(null);
  let result = $state<BuildOutcome | null>(null);
  let confirming = $state(false);
  let error = $state<string | null>(null);
  let exampleDone = $state<HTMLElement>();

  const valid = $derived(DROP.test(drop.trim()));
  const branch = $derived(valid && summary ? `${summary.release_prefix}${drop.trim()}` : '');
  const fixVersion = $derived(valid ? fixVersionOf(drop.trim()) : '');
  const existing = $derived(status?.releases.find((r) => r.branch === branch) ?? null);
  const lowest = $derived(status?.environments[0]?.name ?? 'LDV');
  const right = $derived(
    may(hub.status?.auth, hub.status?.user, branch || `${summary?.release_prefix ?? 'feature/'}x`, recreate ? 'force' : 'push'),
  );

  $effect(() => {
    if (summary?.repo.cloned && !status) void vaultspeed.load();
  });

  // The proposals, as on the dbt side: the first one is shown in the empty field and taken over with Tab (or Enter, or
  // the arrow to the right). While no valid name is filled in, all of them are listed with their reason, narrowed by
  // what is typed.
  const suggestions = $derived(status && summary ? releaseSuggestions(status, summary.release_prefix) : []);
  const suggestion = $derived(suggestions[0] ?? null);
  const offered = $derived(
    valid ? [] : suggestions.filter((s) => s.name.toLowerCase().includes(drop.trim().toLowerCase())).slice(0, 6),
  );
  function takeSuggestion(event: KeyboardEvent) {
    if (!suggestion || drop) return;
    if (event.key === 'Tab' && !event.shiftKey) {
      // Taken over, and the focus moves on as Tab does.
      drop = suggestion.name;
    } else if (event.key === 'Enter' || event.key === 'ArrowRight') {
      event.preventDefault();
      drop = suggestion.name;
    }
  }

  const top = $derived(status?.environments.at(-1)?.name ?? 'PRD');
  // Proposed: a ticket carries the fix version, and the zip is not on the highest environment yet.
  const proposed = (zip: ZipRow) =>
    zip.tickets.some((t) => t.fix_versions.includes(fixVersion)) && envState(zip, top) !== 'deployed';
  const inRelease = (zip: ZipRow) => !!existing && existing.zips.includes(zip.name);

  // Propose by fix version once per DROP; zips already in the release are shown as such.
  $effect(() => {
    if (!status || !fixVersion || proposedFor === drop) return;
    const next: Record<string, boolean> = {};
    for (const zip of status.zips) {
      if (zip.branch && proposed(zip) && !inRelease(zip)) next[zip.name] = true;
    }
    chosen = next;
    proposedFor = drop;
  });

  // The release's own PML scripts, read from origin.
  // Keyed on the branch's head: after a push (or someone else's), the scripts are read again.
  const scriptsKey = $derived(`${branch}@${existing?.head.hash ?? 'new'}`);
  $effect(() => {
    if (!summary || !branch || scriptsFor === scriptsKey) return;
    scriptsFor = scriptsKey;
    scripts = [];
    if (!existing) return;
    void (async () => {
      try {
        const files = await vs.tree(branch, summary.pml_dir);
        const loaded: Script[] = [];
        for (const path of files) {
          const name = path.split('/').pop() ?? path;
          if (name.startsWith('.')) continue;
          const file = await vs.file(branch, path);
          loaded.push({ name, original: file.content, content: file.content ?? '', removed: false });
        }
        scripts = loaded;
      } catch (e) {
        error = message(e);
      }
    })();
  });

  // Only zips whose zip branch still exists can be merged. Without a filter: the proposed ones, the ticked ones and the
  // ones in the release (all of them with "Toon elke zip branch"). With a filter: every zip branch is searched, so a zip
  // that is not proposed can be found; once ticked it stays listed when the filter is cleared. Ticked, not "touched":
  // an unticked row that is not proposed is hidden again, so turning "Toon elke zip branch" off gives the first list back.
  const matches = $derived(matcher(filter));
  const branches = $derived((status?.zips ?? []).filter((z) => z.branch));
  const candidates = $derived(
    branches.filter((z) => showAll || filter.trim() || proposed(z) || chosen[z.name] || inRelease(z)),
  );
  const hidden = $derived(branches.length - candidates.length);
  // Tickets Jira could not tell about: they carry no fix version, so their zips are never proposed.
  const unknownTickets = $derived([
    ...new Map(branches.flatMap((z) => z.tickets.filter((t) => t.error).map((t) => [t.key, t.error ?? ''] as const))),
  ]);
  const visible = $derived(
    candidates.filter((z) => matches([z.name, z.branch ?? '', ...z.tickets.flatMap((t) => [t.key, t.summary, ...t.fix_versions])])),
  );
  // The rows the selection buttons act on: shown, and not in the release already.
  const selectable = $derived(visible.filter((z) => !inRelease(z)));
  const selected = $derived(
    (status?.zips ?? [])
      .filter((z) => z.branch && chosen[z.name] && !inRelease(z))
      .sort((a, b) => a.number - b.number),
  );
  const hiddenSelected = $derived(selected.filter((z) => !visible.includes(z)).length);
  const pmlChanges = $derived<PmlChange[]>(
    scripts
      .filter((s) => s.removed || s.content !== (s.original ?? ''))
      .map((s) => (s.removed ? { name: s.name } : { name: s.name, content: s.content })),
  );

  const selectAll = () => selectable.forEach((z) => (chosen[z.name] = true));
  const selectNone = () => selectable.forEach((z) => (chosen[z.name] = false));
  const invert = () => selectable.forEach((z) => (chosen[z.name] = !chosen[z.name]));

  // A new, empty script made here (the editor opens on it) ...
  function addScript() {
    const name = newName.trim();
    if (!name) return;
    const file = name.toLowerCase().endsWith('.sql') ? name : `${name}.sql`;
    const problem = pmlNameProblem(file);
    if (problem) {
      scriptNote = { done: [], problems: [problem] };
      return;
    }
    scriptNote = null;
    if (scripts.some((s) => s.name === file)) {
      openScript = file;
      return;
    }
    scripts = [...scripts, { name: file, original: null, content: '-- PML for ' + drop + '\n', removed: false }];
    openScript = file;
    newName = '';
  }

  // ... or .sql files from the PC: a script with the same name is replaced (shown as changed, or new when it was new).
  async function upload(event: Event) {
    const input = event.currentTarget as HTMLInputElement;
    const files = [...(input.files ?? [])];
    input.value = '';
    const note = { done: [] as string[], problems: [] as string[] };
    for (const file of files) {
      const name = pmlNameOf(file.name);
      const problem = pmlNameProblem(name);
      if (problem) {
        note.problems.push(`${file.name}: ${problem}`);
        continue;
      }
      if (file.size > MAX_SCRIPT_BYTES) {
        note.problems.push(`${file.name}: te groot (${Math.round(file.size / 1024)} kB, maximum ${MAX_SCRIPT_BYTES / 1024} kB).`);
        continue;
      }
      const text = (await file.text()).replace(/^\uFEFF/, '');
      if (text.includes('\0')) {
        note.problems.push(`${file.name}: geen tekstbestand.`);
        continue;
      }
      const known = scripts.find((s) => s.name === name);
      if (known) {
        known.content = text;
        known.removed = false;
      } else {
        scripts = [...scripts, { name, original: null, content: text, removed: false }];
      }
      note.done.push(`${name}${known ? ' vervangen' : ' toegevoegd'}${name !== file.name ? ` (bestand ${file.name})` : ''}`);
      openScript = name;
    }
    scriptNote = note;
  }
  const pmlBytes = $derived(pmlChanges.reduce((n, p) => n + new Blob([p.content ?? '']).size, 0));

  const request = (): BuildRequest => ({
    drop: drop.trim(),
    zips: [...(existing?.zips ?? []), ...selected.map((z) => z.name)]
      .map((name) => status?.zips.find((z) => z.name === name)?.branch)
      .filter((b): b is string => !!b),
    pml: pmlChanges,
    recreate,
    accept_losses: acceptLosses,
  });

  const stateLabels = zipStateLabel;
  // The environments that get the release branch afterwards, on the merge page (the first one is fed by CI itself).
  const targets = $derived(
    (status?.environments.filter((e) => !e.automatic).map((e) => e.name) ?? summary?.environments.slice(1) ?? []).join(', '),
  );
  const jira = $derived(hub.status ? serviceState(hub.status.jira, 'jira') : null);
  // Why the example button is off, in words (empty: it is on).
  const whyNoExample = $derived(
    summary?.active_job
      ? 'Er loopt al een taak: wacht tot die klaar is.'
      : !right.ok
        ? (right.reason ?? 'Je mag deze branch niet wijzigen.')
        : pmlBytes > MAX_PML_BYTES
          ? 'De PML scripts samen zijn te groot.'
          : !recreate && selected.length === 0 && pmlChanges.length === 0
            ? existing
              ? 'Kies eerst minstens één nieuwe zip of pas een PML script aan: er is nog niets om toe te voegen.'
              : 'Kies eerst minstens één zip of maak een PML script: een release zonder inhoud heeft geen zin.'
            : '',
  );
  const outcomeOf = (job: Job) => (job.result?.type === 'vs_release' ? job.result.outcome : null);

  async function preview() {
    error = null;
    planned = null;
    result = null;
    acceptLosses = false;
    try {
      previewJob = (await vs.release({ request: request(), run: { dry_run: true } })).id;
    } catch (e) {
      error = message(e);
    }
  }

  async function execute() {
    confirming = false;
    error = null;
    try {
      runJob = (
        await vs.release({
          request: request(),
          expect: planned?.origin_head ?? undefined,
          expect_sources: planned?.source_heads,
        })
      ).id;
    } catch (e) {
      error = message(e);
    }
  }
</script>

<div class="page">
  <Stepper {...vaultspeedPath('release', hub.status)} />
  <div>
    <h1>Een VaultSpeed release samenstellen</h1>
    <p class="muted">
      Hier kies je welke zips (de generaties van VaultSpeed) in één release gaan. Aan het eind staat de release branch
      <code>{summary?.release_prefix ?? 'feature/'}&lt;DROP&gt;</code> op GitLab, met de gekozen zips en PML scripts erin.
      {#if targets}Daarna stuur je ze op een aparte pagina naar {targets}: dat gebeurt niet vanzelf.{/if}
    </p>
    <p class="hint">
      Een zip branch (<code>{summary?.zip_prefix ?? 'release/'}…</code>) maakt VaultSpeed zelf aan per generatie. Een release
      branch (<code>{summary?.release_prefix ?? 'feature/'}…</code>: bij VaultSpeed heet de release branch zo) stel je hier samen. Het is
      dus omgekeerd aan de dbt-kant. Zie de <a href="/woordenlijst#vaultspeed">woordenlijst</a>.
    </p>
  </div>

  {#if !summary?.repo.cloned}
    <p class="notice warn">Haal eerst de werkkopie van de repository op, op de <a href="/vaultspeed#werkkopie">VaultSpeed-pagina</a>.</p>
  {:else}
    <section class="card form">
      <label>
        <span class="label-line">
          Naam van de release
          {#if suggestion && !drop}
            <button type="button" class="take" onclick={() => (drop = suggestion.name)} tabindex="-1">
              neem {suggestion.name} over <kbd>Tab</kbd>
            </button>
          {/if}
        </span>
        <input
          bind:value={drop}
          placeholder={`bv. ${suggestion?.name ?? '2026_DROP25.1'}`}
          class="mono"
          autocomplete="off"
          aria-invalid={!!drop && !valid}
          onkeydown={takeSuggestion}
        />
        <span class="hint">
          Bv. <code>2026_DROP25.1</code>: de DROP, dan een punt en het volgnummer van de VaultSpeed release voor die DROP.
        </span>
      </label>
      {#if !valid}
        <p class="notice">
          {drop.trim()
            ? 'Deze naam klopt nog niet: schrijf ze als 2026_DROP25.1.'
            : 'Geef eerst de naam van de release: daarna zie je welke zips erbij horen.'}
        </p>
      {/if}
      {#if offered.length}
        <ul class="offers" aria-label="Voorgestelde releases">
          {#each offered as offer (offer.name)}
            <li>
              <button type="button" class="take mono" onclick={() => (drop = offer.name)}>{offer.name}</button>
              <span class="hint">{offer.reason}</span>
            </li>
          {/each}
        </ul>
        <details class="explain">
          <summary>Waar komen de voorgestelde namen vandaan?</summary>
          <p>
            Uit de fix versions van zips die nog in geen release zitten en nog niet op {top} staan (meeste zips eerst), en uit
            releases die nog niet in {top} zitten.
          </p>
        </details>
      {/if}
      {#if branch}
        <p>
          <code>{branch}</code>
          {#if existing}
            <span class="pill info">bestaat al</span> met {plural(existing.zips.length, 'zip')}
            en {plural(existing.pml.length, 'PML script')}: nieuwe zips en PML-wijzigingen breiden hem uit.
            {#if existing.merged_into.length}<span class="muted">Al in {existing.merged_into.join(', ')}.</span>{/if}
          {:else}
            <span class="pill">nieuw</span> Aangemaakt vanuit <code>{summary.main}</code> (het neutrale skelet).
          {/if}
        </p>
      {/if}
    </section>

    {#if valid && status}
      <section class="card">
        <div class="spread">
          <h2>Zips</h2>
          <label class="inline"><input type="checkbox" bind:checked={showAll} /> Toon elke zip branch</label>
        </div>
        <div class="toolbar">
          <input
            type="search"
            class="mono"
            bind:value={filter}
            placeholder="Zoek in zips en tickets, bv. *INTEL-123* of 2026_??_*"
            aria-label="Filter de zip branches"
          />
          <span class="row">
            <button class="small ghost" onclick={selectAll} disabled={selectable.length === 0}>Alles selecteren</button>
            <button class="small ghost" onclick={selectNone} disabled={selectable.length === 0}>Niets selecteren</button>
            <button class="small ghost" onclick={invert} disabled={selectable.length === 0} title="Selecteer wat niet geselecteerd is, en omgekeerd">
              Selectie omkeren
            </button>
          </span>
        </div>
        <details class="explain">
          <summary>Hoe werkt het zoekveld?</summary>
          <p>
            <code>*</code> staat voor willekeurige tekst, <code>?</code> voor één teken; zonder wildcards zoekt het op "bevat". Spaties scheiden termen die
            allemaal moeten passen (op zip, branch, ticket of fix version). Met een zoekterm worden alle zip branches doorzocht. De knoppen
            Alles selecteren, Niets selecteren en Selectie omkeren werken op wat getoond wordt.
          </p>
        </details>
        <p class="hint">
          <strong>{selected.length}</strong> geselecteerd{hiddenSelected ? `, waarvan ${hiddenSelected} verborgen door het filter` : ''}
          · {visible.length} van {candidates.length} getoond{hidden
            ? ` · ${plural(hidden, 'zip branch', 'zip branches')} verborgen (niet voorgesteld, niet aangevinkt)`
            : ''}
        </p>
        <details class="explain">
          <summary>Waarom staat een zip hier (of niet), en wat betekenen de kolommen?</summary>
          <dl>
            <dt>Welke zips</dt>
            <dd>
              Alleen zips waarvan de zip branch van VaultSpeed (<code>{summary.zip_prefix}&lt;zip&gt;</code>) nog op GitLab staat: zonder
              branch valt er niets samen te voegen. Standaard zie je de zips die <em>voorgesteld</em> zijn, die je zelf aanvinkte en
              die al in de release zitten. "Toon elke zip branch" of een zoekterm toont ook de andere; zet je dat weer uit,
              dan verdwijnt wat niet voorgesteld en niet aangevinkt is.
            </dd>
            <dt>Voorgesteld</dt>
            <dd>
              Een ticket van de zip heeft in Jira fix version <code>{fixVersion}</code>, en de zip is nog niet uitgerold op
              {top}. Voorgestelde zips zijn bij het openen aangevinkt.
            </dd>
            <dt>Tickets</dt>
            <dd>
              De koppeling staat in de zip zelf. De hub leest de <code>Comment:</code>-regels in de bestanden van de zip (de
              commentaar die in VaultSpeed bij de generatie is ingegeven) en neemt daaruit elke ticketsleutel, bv.
              <code>INTEL-21250</code>. Titel en fix versions komen daarna uit Jira. Een zip zonder ticket in zijn commentaar
              heeft geen koppeling en wordt dus nooit voorgesteld; zoek hem dan op naam.
            </dd>
            <dt>Omgevingen</dt>
            <dd>
              <span class="pill keep">uitgerold</span> de uitrol van de omgeving heeft de zip gearchiveerd.
              <span class="pill warn">klaargezet</span> op de omgeving samengevoegd, de uitrol moet nog lopen.
              <span class="pill revert">fouten</span> de uitrol liet foutenbestanden (<code>deploy_errors_*.csv</code>) achter en de zip
              is niet uitgerold: hij blijft klaargezet en de volgende uitrol probeert opnieuw. Is de zip nadien wel uitgerold,
              dan telt hij als uitgerold. Hou de muis boven een status voor de commit of de bestanden.
            </dd>
          </dl>
        </details>
        {#if unknownTickets.length || (jira && !jira.ok)}
          <div class="notice warn" role="alert">
            <strong>
              {#if unknownTickets.length}Jira gaf geen antwoord voor {plural(unknownTickets.length, 'ticket')}{:else}{jira?.text}{/if}:
              hun zips worden niet voorgesteld.
            </strong>
            <p>
              Zonder fix version van Jira weet de hub niet welke zips bij {fixVersion} horen
              ({unknownTickets.slice(0, 5).map(([key]) => key).join(', ')}{unknownTickets.length > 5 ? ', …' : ''}). Wat kan je doen:
            </p>
            <ul>
              <li>Verbind Jira bij <a href="/dbt#integraties">de integraties</a> en <a href="/vaultspeed">vraag het opnieuw aan Jira</a>.</li>
              <li>
                Of kies zelf:
                <label class="inline"><input type="checkbox" bind:checked={showAll} /> Toon elke zip branch</label>
              </li>
            </ul>
            {#if unknownTickets[0]?.[1] || jira?.detail}
              <details class="tech"><summary>Melding</summary><pre>{unknownTickets[0]?.[1] ?? jira?.detail}</pre></details>
            {/if}
          </div>
        {/if}
        {#if visible.length === 0}
          <p class="muted">
            {#if filter.trim()}
              Geen zip branch past bij "{filter.trim()}".
            {:else}
              Geen enkele zip branch heeft een ticket met fix version {fixVersion}. Vink "Toon elke zip branch" aan of zoek hierboven om zelf te kiezen.
            {/if}
          </p>
        {:else}
          <div class="table-scroll" use:capRows={uncapped ? null : ROW_CAP}>
            <table>
              <thead>
                <tr>
                  <th></th><th>Zip</th><th>Tickets</th>
                  {#each status.environments as env (env.name)}<th>{env.name}</th>{/each}
                </tr>
              </thead>
              <tbody>
                {#each visible as zip (zip.name)}
                  <tr class:muted-row={inRelease(zip)}>
                    <td>
                      {#if inRelease(zip)}
                        <span class="pill keep" title="Zit al in de release">in</span>
                      {:else}
                        <!-- Not bind:checked: it writes `false` into `chosen` for every row it renders. -->
                        <input
                          type="checkbox"
                          checked={!!chosen[zip.name]}
                          onchange={(e) => (chosen[zip.name] = e.currentTarget.checked)}
                          aria-label={`${zip.name} opnemen`}
                        />
                      {/if}
                    </td>
                    <td>
                      <span class="mono">{zip.name}</span>
                      {#if proposed(zip)}
                        <span class="pill info" title={`Een ticket heeft fix version ${fixVersion} en de zip is nog niet uitgerold op ${top}`}>voorgesteld</span>
                      {/if}
                      {#if envState(zip, lowest) !== 'deployed'}
                        <span class="pill warn" title={`Nog niet uitgerold op ${lowest}`}>nog niet uitgerold op {lowest}</span>
                      {/if}
                    </td>
                    <td>
                      {#each zip.tickets as t (t.key)}
                        <div title={t.error ? `Jira: ${t.error}` : `${t.key} staat in de commentaar van ${zip.name}`}>
                          <span class="mono">{t.key}</span>
                          {#if t.error}<span class="muted">(geen antwoord van Jira)</span>{:else}<span class="muted">{t.summary}</span>{/if}
                          {#each t.fix_versions as f (f)}<span class="pill" class:info={f === fixVersion}>{f}</span> {/each}
                        </div>
                      {:else}<span class="muted" title="Geen ticketsleutel in de commentaar van de zip">—</span>{/each}
                    </td>
                    {#each status.environments as env (env.name)}
                      {@const state = envState(zip, env.name)}
                      <td>
                        <span
                          class="pill"
                          class:keep={state === 'deployed'}
                          class:warn={state === 'staged'}
                          class:revert={state === 'errors'}
                          title={envTitle(zip, env.name)}
                        >{state === 'none' ? '—' : stateLabels[state]}</span>
                      </td>
                    {/each}
                  </tr>
                {/each}
              </tbody>
            </table>
          </div>
        {/if}
        {#if visible.length > ROW_CAP}
          <p class="hint">
            {uncapped ? `Alle ${visible.length} rijen onder elkaar.` : `${ROW_CAP} rijen tegelijk; scroll in de lijst voor de andere ${visible.length - ROW_CAP}.`}
            <button class="take" onclick={() => (uncapped = !uncapped)}>{uncapped ? `Toon er ${ROW_CAP} en scroll` : 'Toon alles onder elkaar'}</button>
          </p>
        {/if}
        <p class="hint">De oudste zip komt eerst. Een zip die in de release zit, blijft erin (maak de release opnieuw aan om van nul te starten).</p>
      </section>

      <section class="card">
        <h2>PML scripts</h2>
        <p class="muted">
          PML scripts zijn SQL die draait vóór de SQL van de zips. Heb je geen script gekregen: laat dit leeg.
        </p>
        <details class="tech">
          <summary>Technische details</summary>
          <p>Map: <code>{summary.pml_dir}</code>. Wijzigingen worden samen met de samengevoegde zips op de release branch gezet.</p>
        </details>
        {#each scripts as script (script.name)}
          <div class="script" class:removed={script.removed}>
            <div class="spread">
              <span>
                <span class="mono">{script.name}</span>
                {#if script.original === null}<span class="pill info">nieuw</span>
                {:else if script.removed}<span class="pill revert">verwijderd</span>
                {:else if script.content !== script.original}<span class="pill warn">gewijzigd</span>{/if}
              </span>
              <span class="row">
                <button class="small ghost" onclick={() => (openScript = openScript === script.name ? null : script.name)}>
                  {openScript === script.name ? 'Sluiten' : 'Bewerken'}
                </button>
                {#if script.original === null}
                  <button class="small ghost" onclick={() => (scripts = scripts.filter((s) => s !== script))}>Weggooien</button>
                {:else}
                  <button class="small ghost" onclick={() => (script.removed = !script.removed)}>{script.removed ? 'Behouden' : 'Verwijderen'}</button>
                {/if}
              </span>
            </div>
            {#if openScript === script.name && !script.removed}
              <CodeEditor bind:value={script.content} label={`PML script ${script.name}`} />
            {/if}
          </div>
        {:else}
          <p class="muted">Geen PML scripts{existing ? ' op de release' : ''}. Dat is normaal als je er geen kreeg.</p>
        {/each}
        <div class="row">
          <input bind:value={newName} placeholder="bv. ami_inc.sql" class="mono" aria-label="Naam van nieuw PML script" onkeydown={(e) => e.key === 'Enter' && addScript()} />
          <button onclick={addScript} disabled={!newName.trim()}>Nieuw script maken</button>
          <span class="muted">of</span>
          <input bind:this={fileInput} type="file" accept=".sql,text/plain" multiple hidden onchange={upload} />
          <button onclick={() => fileInput?.click()}>Upload .sql van je pc…</button>
        </div>
        <p class="hint">
          Een nieuw script start leeg en opent in de editor. Een upload komt als nieuw script binnen, of vervangt het script met dezelfde naam
          (zichtbaar als "gewijzigd"); er wordt niets naar GitLab gestuurd tot je dat bevestigt. Namen: letters, cijfers en <code>_ - .</code>, eindigend op <code>.sql</code>.
        </p>
        {#if scriptNote}
          {#if scriptNote.done.length}<p class="notice ok">{scriptNote.done.join('; ')}.</p>{/if}
          {#each scriptNote.problems as problem (problem)}<p class="notice error">{problem}</p>{/each}
        {/if}
        {#if pmlBytes > MAX_PML_BYTES}
          <p class="notice error">De PML scripts samen zijn {Math.round(pmlBytes / 1024)} kB: de hub neemt maximaal ongeveer {Math.round(MAX_PML_BYTES / 1024)} kB per release aan.</p>
        {/if}
      </section>

      <section class="card">
        <h2>Voorbeeld en naar GitLab sturen</h2>
        <p class="muted">
          Eerst maak je een voorbeeld: dat toont wat er zou gebeuren en wijzigt niets. Daarna bevestig je pas.
        </p>
        {#if existing}
          <div class="danger-option">
            <label class="inline">
              <input type="checkbox" bind:checked={recreate} />
              <strong>Opnieuw aanmaken vanuit {summary.main}</strong>
            </label>
            <p class="hint">
              Dit overschrijft de release branch die nu op GitLab staat. Wat alleen daar stond, zie je eerst en moet je aanvaarden.
              Laat dit uit als je de release gewoon wilt uitbreiden.
            </p>
          </div>
        {/if}
        <p>
          {plural(selected.length, 'nieuwe zip')}{existing ? ` bovenop ${existing.zips.length} in de release` : ''},
          {plural(pmlChanges.length, 'PML-wijziging', 'PML-wijzigingen')}.
        </p>
        <div class="row">
          <button class="primary" onclick={preview} disabled={!!whyNoExample}>Voorbeeld…</button>
          {#if whyNoExample}<span class="hint">{whyNoExample}</span>{/if}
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
              planned = outcomeOf(job);
              if (!planned && job.error) error = job.error;
              if (planned) {
                confirming = true;
                queueMicrotask(() => exampleDone?.scrollIntoView({ block: 'center' }));
              }
            }}
          />
        {/if}
        {#if planned && !result}
          <div class="notice ok" bind:this={exampleDone} role="status">
            <strong>Het voorbeeld is klaar: er is nog niets gewijzigd.</strong>
            <p>
              Volgende stap: stuur de release branch <code>{planned.branch}</code> naar GitLab, met {plural(planned.zips.length, 'zip')}
              en {plural(planned.pml.length, 'PML script')}.
            </p>
            <div class="row">
              <button class="primary" onclick={() => (confirming = true)} disabled={!!summary.active_job}>
                {recreate ? 'Release opnieuw aanmaken…' : 'Release naar GitLab sturen…'}
              </button>
            </div>
          </div>
        {/if}
        {#if runJob}
          <JobLog
            jobId={runJob}
            scope="vaultspeed"
            ondone={(job) => {
              result = outcomeOf(job);
              if (job.error) error = job.error;
              // What was pushed is in the release now: nothing stays selected, nothing is proposed again.
              if (result) chosen = {};
              void vaultspeed.load();
            }}
          />
        {/if}
        {#if result?.pushed}
          <div class="notice ok big" role="status">
            <strong><code>{result.branch}</code> staat op GitLab</strong>
            <p>
              De release bevat {plural(result.zips.length, 'zip')} en {plural(result.pml.length, 'PML script')}. Volgende stap: stuur
              ze naar een omgeving{targets ? ` (${targets})` : ''}. Dat gebeurt niet vanzelf.
            </p>
            <div class="row">
              <a class="button primary" href={`/vaultspeed/merge?source=${encodeURIComponent(result.branch)}`}>Stuur ze naar een omgeving…</a>
            </div>
          </div>
        {:else if result}
          <p class="notice ok" role="status">Er was niets nieuws om te sturen: GitLab heeft dit al.</p>
        {/if}
        {#if (result ?? planned) && (result ?? planned)!.head !== (result ?? planned)!.base}
          {@const shown = (result ?? planned)!}
          <ChangesView
            scope="vaultspeed"
            from={shown.base}
            to={shown.head}
            title={`Wat ${shown.branch} wijzigt`}
            intro={`${shown.origin_head ? `${shown.branch} zoals hij was` : `${summary.main} (nieuwe branch)`} vergeleken met ${result?.pushed ? 'wat nu op GitLab staat' : 'het resultaat van het voorbeeld'}. Open een zip om de entries te vergelijken.`}
          />
        {/if}
      </section>
    {:else if valid}
      <p class="muted">{vaultspeed.error ?? 'De zips worden gelezen…'}</p>
    {/if}
  {/if}
</div>

<ConfirmDialog
  bind:open={confirming}
  title={`${planned?.branch ?? ''} naar GitLab sturen?`}
  confirmLabel={recreate ? 'Opnieuw aanmaken en overschrijven' : 'Release naar GitLab sturen'}
  danger={recreate}
  blocked={!!planned && planned.losses.length > 0 && !acceptLosses}
  onconfirm={execute}
>
  {#if planned}
    <p>
      {#if recreate}
        De release branch <code>{planned.branch}</code> wordt opnieuw aangemaakt vanuit <code>{summary?.main}</code> en
        overschrijft wat er nu op GitLab staat.
      {:else}
        De release branch <code>{planned.branch}</code> wordt {planned.origin_head ? 'uitgebreid' : 'aangemaakt'} op GitLab met
        onderstaande zips. Het gebeurt alleen als de branch op GitLab nog zo staat als in het voorbeeld.
      {/if}
      Daarna zijn ze nog niet op een omgeving: dat is de volgende stap.
    </p>
    <ul>
      {#each planned.steps as step (step.source)}
        <li><span class="mono">{step.source}</span>: {mergeStepLabel[step.outcome]}</li>
      {/each}
      {#if planned.pml_commit}<li>PML: {pmlChanges.map((p) => p.name).join(', ')}</li>{/if}
    </ul>
    <p class="muted">Nadien: {plural(planned.zips.length, 'zip')} ({planned.zips.join(', ')}), {plural(planned.pml.length, 'PML script')}.</p>
    {#if planned.losses.length}
      <div class="notice error">
        <strong>Opnieuw aanmaken laat {plural(planned.losses.length, 'wijziging')} verdwijnen die enkel op de huidige branch staan:</strong>
        <ul>
          {#each planned.losses as lost (lost.hash)}<li>{lost.subject} <span class="muted">({lost.author}, {commitDate(lost.timestamp)})</span></li>{/each}
        </ul>
        <label class="inline"><input type="checkbox" bind:checked={acceptLosses} /> Ik aanvaard dat deze wijzigingen verloren gaan</label>
      </div>
    {/if}
    <details class="tech">
      <summary>Technische details</summary>
      <p>Vertrekpunt: <code>{planned.origin_head ? planned.origin_head.slice(0, 8) : `${summary?.main} (nieuwe branch)`}</code>. De branch wordt gepusht met een lease op dit punt.</p>
      {#if planned.losses.length}<ul>{#each planned.losses as lost (lost.hash)}<li><code>{lost.short}</code> {lost.subject}</li>{/each}</ul>{/if}
      <ul>{#each planned.steps as step (step.source)}<li><code>{step.source}</code>: {step.message}</li>{/each}</ul>
    </details>
  {/if}
</ConfirmDialog>

<style>
  .form {
    display: grid;
    gap: 0.6rem;
  }
  .offers {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-wrap: wrap;
    gap: 0.3rem 1.5rem;
  }
  .offers li {
    display: flex;
    gap: 0.5rem;
    align-items: baseline;
  }
  .script {
    display: grid;
    gap: 0.4rem;
    padding: 0.5rem 0;
    border-bottom: 1px solid var(--border);
  }
  .script.removed .mono {
    text-decoration: line-through;
  }
  .toolbar {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem;
    align-items: center;
    justify-content: space-between;
    margin-bottom: 0.4rem;
  }
  .toolbar input[type='search'] {
    flex: 1 1 18rem;
    min-width: 0;
  }
  .danger-option {
    border: 1px solid var(--revert-border);
    background: var(--revert-bg);
    border-radius: var(--radius);
    padding: 0.6rem 0.85rem;
  }
  .danger-option strong {
    color: var(--revert);
  }
  .big {
    font-size: 1.05rem;
    padding: 1rem 1.2rem;
  }
  .muted-row td {
    color: var(--muted);
  }
  .explain {
    font-size: 0.9rem;
  }
  .explain summary {
    cursor: pointer;
    color: var(--link);
    font-weight: 500;
  }
  .explain dl {
    display: grid;
    grid-template-columns: max-content minmax(0, 1fr);
    gap: 0.5rem 1rem;
    margin: 0.6rem 0 0;
  }
  .explain dt {
    font-weight: 700;
    color: var(--heading);
  }
  .explain dd {
    margin: 0;
    line-height: 1.6;
  }
  td {
    vertical-align: top;
  }
  ul {
    margin: 0.3rem 0;
    padding-left: 1.2rem;
  }
</style>
