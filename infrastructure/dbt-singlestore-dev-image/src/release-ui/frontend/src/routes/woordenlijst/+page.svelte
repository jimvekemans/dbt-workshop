<script lang="ts">
  type Term = { term: string; also?: string; text: string };
  type Group = { id: string; title: string; terms: Term[] };

  // Every definition comes from the repository's own documentation or code (README, the skill references of
  // release-ui and vaultspeed-framework). Where the documentation says nothing, the text says so.
  const groups: Group[] = [
    {
      id: 'algemeen',
      title: 'Algemeen',
      terms: [
        {
          term: 'Werkkopie',
          also: 'clone',
          text: 'De kopie van de repository die de hub zelf bijhoudt en waarin alle taken werken. Je haalt ze één keer op en vernieuwt ze daarna vanaf GitLab. Er is er één voor dbt en één voor VaultSpeed.',
        },
        {
          term: 'GitLab',
          also: 'origin',
          text: 'De plek waar de repositories staan. In technische meldingen heet die plek "origin". "Naar GitLab sturen" betekent dat een wijziging daar komt te staan.',
        },
        {
          term: 'Branch',
          text: 'Een reeks wijzigingen met een eigen naam, bijvoorbeeld release/2026_DROP05. Een repository heeft er veel naast elkaar.',
        },
        {
          term: 'main',
          text: 'De hoofdlijn: de productielijn. Een release komt pas op main als je ze live zet.',
        },
        {
          term: 'dev',
          text: 'De branch waar de ontwikkelaars samenkomen. De hub schrijft nooit naar dev: een release begint ermee, maar verandert ze niet.',
        },
        {
          term: 'Taak',
          also: 'job',
          text: 'Elk stuk werk van de hub op de repository: ophalen, een ticketoverzicht maken, een release aanmaken, live zetten. Taken lopen één voor één. Een taak is bezig, klaar, mislukt, of wacht op jou (bij een botsing).',
        },
        {
          term: 'Voorbeeld',
          also: 'preview, dry run',
          text: 'Een run die laat zien wat er zou gebeuren, zonder iets te wijzigen. Elke wijziging begint met een voorbeeld; daarna bevestig je precies wat je zag. Is er intussen iets veranderd, dan weigert de hub of GitLab het.',
        },
        {
          term: 'Overschrijven',
          also: 'force push, lease',
          text: 'Een branch op GitLab vervangen door een nieuwe stand. De hub doet dat enkel als de branch nog precies zo staat als in het voorbeeld; is hij intussen verschoven, dan wordt het geweigerd en is er niets overschreven.',
        },
        {
          term: 'Botsing',
          also: 'conflict',
          text: 'Twee wijzigingen raken hetzelfde bestand. De taak wacht dan op jou: per bestand kies je de versie van de branch, die van de wijziging, of weglaten. Je kan ook doorgaan, de stap overslaan of stoppen.',
        },
        {
          term: 'CI',
          also: 'pipeline',
          text: 'De automatische verwerking van GitLab nadat er iets op een branch is gekomen. Bij VaultSpeed rolt CI een omgeving uit na een merge naar die omgeving. De hub kan de pipeline van een wijziging tonen.',
        },
      ],
    },
    {
      id: 'dbt',
      title: 'dbt releases',
      terms: [
        {
          term: 'DROP',
          text: 'De naam van een release, bijvoorbeeld 2026_DROP05. Dezelfde naam is de fix version in Jira. De release branch heet release/<DROP>.',
        },
        {
          term: 'EDROP',
          text: 'Een DROP voor een noodoplossing (emergency fix version). Een EDROP krijgt geen eigen release: de tickets gaan in een patch van een bestaande release.',
        },
        {
          term: 'Fix version',
          text: 'Het veld in Jira dat zegt in welke DROP een ticket hoort. Een ticket zonder DROP fix version wordt als "geen DROP fix version" aangeduid en vraagt een menselijke blik.',
        },
        {
          term: 'Ticketoverzicht',
          also: 'analyse',
          text: 'De lijst van tickets die op dev zijn bijgekomen sinds het gemeenschappelijke punt met main, met per ticket of het meegaat. De hub onthoudt de stand van de branches op dat moment. Verschuiven dev, main of de release branch daarna, dan is het ticketoverzicht verouderd en maak je het opnieuw.',
        },
        {
          term: 'Weglaten',
          also: 'revert',
          text: 'Bij een nieuwe release start de release branch met alles van dev. Tickets die niet mee mogen, worden weggelaten (technisch: teruggedraaid). Een ticket "alsnog meenemen" draait die weglating terug.',
        },
        {
          term: 'Release branch',
          text: 'De branch release/<DROP> van één release. Alleen de nieuwste twee release branches kunnen worden aangemaakt, gepatcht of live gezet.',
        },
        {
          term: 'Patch',
          text: 'Een aanvulling op een release waarvan main al een deel heeft. Je voegt tickets toe aan de bestaande release branch.',
        },
        {
          term: 'Live zetten',
          also: 'promote',
          text: 'De release op main brengen. Bij een nieuwe release wordt main teruggezet naar het gemeenschappelijke punt met de release en krijgt main exact de release. Bij een patch wordt de patch op main samengevoegd. Staat main al op een nieuwere release, dan is het een terugdraaiing (rollback) die je apart bevestigt.',
        },
        {
          term: 'Release-stappen in Airflow',
          also: 'DAG',
          text: 'De dbt_release DAG in Airflow: de reeks stappen die bij een release doorlopen wordt. Een nieuwe release kan eigen DROP-stappen krijgen; die komen als één wijziging op de release branch en gaan mee naar main bij het live zetten. Dev wordt er niet door aangeraakt.',
        },
        {
          term: 'Aankondiging',
          text: 'De mail over de hele VDP-release, met een stuk per technologie. Voorlopig heeft enkel dbt een stuk: de tickets die meegaan en de tickets die niet meegaan.',
        },
      ],
    },
    {
      id: 'vaultspeed',
      title: 'VaultSpeed releases',
      terms: [
        {
          term: 'Zip',
          text: 'Een door VaultSpeed gegenereerd bestand, genoemd <nummer>_<soort> (DDL, GENERATE_ETL, COMP of FMC). Een zip staat in de staging-map van de repository tot hij is uitgerold.',
        },
        {
          term: 'Zip branch',
          text: 'Een branch release/<nummer>_<soort>: één per zip, door VaultSpeed zelf aangemaakt. De hub schrijft er nooit naar.',
        },
        {
          term: 'Release branch bij VaultSpeed',
          also: 'feature/…',
          text: 'Een branch feature/<DROP> (bij VaultSpeed heet de release branch zo). Ze start vanaf main en verzamelt zip branches en PML-scripts. Het deel na de punt (2026_DROP25.1) telt de releases binnen één DROP.',
        },
        {
          term: 'PML-script',
          text: 'Een met de hand geschreven SQL-script uit de map pre_model_input. De hub kan er aan een release toevoegen, vervangen of verwijderen.',
        },
        {
          term: 'Omgevingen LDV, ABT, CBT, PRD',
          text: 'Vier branches, van laag naar hoog in deze volgorde. Elke omgeving heeft eigen uitrollen; er gaat niets terug naar main of zijwaarts. CI voedt LDV zelf: elke zip branch wordt er automatisch in gemerged. LDV en ABT nemen ook losse zip branches aan; CBT en PRD enkel release branches.',
        },
        {
          term: 'Klaargezet en uitgerold',
          also: 'staged, deployed',
          text: 'Klaargezet: de zip is in de omgeving gemerged maar nog niet verwerkt; hij wacht op de uitrol van CI. Uitgerold: CI heeft hem verwerkt en gearchiveerd.',
        },
        {
          term: 'Ledger',
          text: 'Het logboek van wat de VaultSpeed-uitrol op een omgeving heeft uitgevoerd. De hub gebruikt het om te tonen wat een uitrol zou doen.',
        },
        {
          term: 'Opruimen',
          text: 'Zip branches en release branches die klaar zijn van GitLab verwijderen. Elke branch wordt alleen verwijderd als hij nog op de stand staat die je zag. Bevat hij wijzigingen die nergens anders staan, dan moet je dat verlies apart aanvaarden. Dit is de enige plek waar de hub branches verwijdert.',
        },
      ],
    },
  ];
</script>

<div class="page">
  <div>
    <h1>Woordenlijst</h1>
    <p class="muted">De woorden van de release hub, in gewone taal. Staat er iets niet bij, vraag het dan aan een ontwikkelaar.</p>
  </div>

  <nav aria-label="Onderdelen van de woordenlijst" class="row">
    {#each groups as group (group.id)}<a href="#{group.id}">{group.title}</a>{/each}
  </nav>

  {#each groups as group (group.id)}
    <section class="card" aria-labelledby={group.id}>
      <h2 id={group.id}>{group.title}</h2>
      <dl>
        {#each group.terms as item (item.term)}
          <div class="entry">
            <dt>{item.term}{#if item.also}<span class="also"> ({item.also})</span>{/if}</dt>
            <dd>{item.text}</dd>
          </div>
        {/each}
      </dl>
    </section>
  {/each}
</div>

<style>
  dl {
    margin: 0;
    display: grid;
    gap: 0.9rem;
  }
  dt {
    font-weight: 700;
    color: var(--heading);
  }
  dd {
    margin: 0.1rem 0 0;
  }
  .also {
    font-weight: 400;
    color: var(--muted);
  }
</style>
