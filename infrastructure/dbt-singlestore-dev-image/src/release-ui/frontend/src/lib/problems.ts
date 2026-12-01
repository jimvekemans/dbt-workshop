// Turns a failure (an API error or a failed job's error) into what happened and what to do next.
// The server's own text stays available behind "Melding" (see ProblemCard); these texts are for the coordinator.

export type ProblemAction =
  | 'preview'
  | 'analyse'
  | 'repair'
  | 'reclone'
  | 'signin'
  | 'reload'
  | 'recreate'
  | 'sync'
  | 'clone';

export type Problem = { title: string; hint: string; actions: ProblemAction[] };

/** What the page knows besides the message: an `ApiFailure`'s `code` (`busy`, `forbidden`, ...) and HTTP `status`. */
export type ProblemContext = { code?: string; status?: number };

const rules: { test: RegExp; problem: Problem }[] = [
  {
    test: /refused: .*protected: the release tools never/i,
    problem: {
      title: 'Op dev wordt nooit geschreven',
      hint: 'De release-tools wijzigen dev nooit. Kies een release branch (release/…).',
      actions: [],
    },
  },
  {
    test: /moved since the preview/i,
    problem: {
      title: 'GitLab is veranderd sinds je voorbeeld',
      hint: 'Iemand heeft intussen iets naar de branch (of naar main, de productielijn) gestuurd. Er is niets overschreven. Maak opnieuw een voorbeeld om de huidige stand te zien.',
      actions: ['preview'],
    },
  },
  {
    test: /stale analysis|moved since the analysis|no longer exists/i,
    problem: {
      title: 'Het ticketoverzicht is verouderd',
      hint: 'dev, main of de release branch is intussen veranderd (of verwijderd). Maak het ticketoverzicht opnieuw; je keuzes moet je daarna opnieuw maken.',
      actions: ['analyse'],
    },
  },
  {
    test: /exists on origin/i,
    problem: {
      title: 'De release branch bestaat al op GitLab',
      hint: 'Je kan ze opnieuw aanmaken (dat overschrijft wat er nu op GitLab staat; het voorbeeld toont wat enkel de oude branch had) of een patch maken op de bestaande release.',
      actions: ['recreate'],
    },
  },
  {
    test: /accept (that|the loss) explicitly|drops \d+ commit|bring them to|tick to accept/i,
    problem: {
      title: 'Er zouden wijzigingen verloren gaan',
      hint: 'Wijzigingen die enkel op de branch (of op main) staan, zouden verdwijnen. Vraag de ontwikkelaars ze eerst naar dev te brengen, of bevestig in het voorbeeld dat je dat verlies aanvaardt.',
      actions: ['preview'],
    },
  },
  {
    test: /promote it as a patch/i,
    problem: {
      title: 'Dit is een patch',
      hint: 'main (de productielijn) heeft al een deel van deze release, dus ze kan niet opnieuw als nieuwe release live gezet worden. Kies "patch" of "zoals gedetecteerd" en maak opnieuw een voorbeeld.',
      actions: [],
    },
  },
  {
    test: /emergency fix version/i,
    problem: {
      title: 'Een EDROP krijgt geen eigen release',
      hint: 'EDROP-tickets gaan in een patch op een bestaande release. Maak een ticketoverzicht voor een patch van die release branch met deze fix version.',
      actions: [],
    },
  },
  {
    test: /rolls it back|rolls main back|older/i,
    problem: {
      title: 'Dit zet main terug naar een oudere release',
      hint: 'main (de productielijn) heeft een nieuwere release. Deze live zetten draait main terug; bevestig dat in het voorbeeld als je dat echt wil.',
      actions: ['preview'],
    },
  },
  {
    test: /aborted/i,
    problem: {
      title: 'Gestopt bij een botsing',
      hint: 'Je stopte bij een botsing (twee wijzigingen raken hetzelfde bestand). Er is niets naar GitLab gestuurd. Pas je keuze aan (zie de suggesties) of beslis per bestand, en probeer opnieuw.',
      actions: ['preview'],
    },
  },
  {
    test: /StaleLease|stale info/i,
    problem: {
      title: 'GitLab weigerde het overschrijven: de branch is verschoven',
      hint: 'Iemand stuurde intussen iets naar de branch. Er is niets overschreven. Maak opnieuw een voorbeeld.',
      actions: ['preview'],
    },
  },
  {
    test: /NonFastForward|non-fast-forward|fetch first/i,
    problem: {
      title: 'GitLab heeft wijzigingen die deze taak niet kende',
      hint: 'Er is niets overschreven. Maak opnieuw een voorbeeld om te zien wat er nu op GitLab staat.',
      actions: ['preview'],
    },
  },
  {
    test: /Protected|not allowed to (force )?push|protected branch/i,
    problem: {
      title: 'GitLab weigerde de wijziging (beschermde branch)',
      hint: 'Je account mag niet overschrijven op deze branch. Iemand met de rol Maintainer en het recht "Allowed to force push" op main en release/* moet de release doen.',
      actions: [],
    },
  },
  {
    test: /HookDeclined|hook declined|remote rejected/i,
    problem: {
      title: 'Een controle van GitLab weigerde de wijziging',
      hint: 'Een controle aan de kant van GitLab (bijvoorbeeld de secret scanner) liet ze niet door. De melding van GitLab staat in het logboek van de taak onder "Technische details"; vraag het aan een ontwikkelaar.',
      actions: [],
    },
  },
  // Not cloned, busy, identity, rights: what the pages meet before a job even starts.
  {
    test: /is not empty and not a git clone|is not a git clone, so nothing is removed/i,
    problem: {
      title: 'De map voor de werkkopie bevat iets anders',
      hint: 'De hub haalt de werkkopie niet op in een map met andere inhoud, en verwijdert er niets uit. Vraag een ontwikkelaar de map te controleren.',
      actions: [],
    },
  },
  {
    test: /already cloned/i,
    problem: {
      title: 'De werkkopie is al opgehaald',
      hint: 'Vernieuw ze vanaf GitLab in plaats van ze opnieuw op te halen.',
      actions: ['sync'],
    },
  },
  {
    test: /not cloned/i,
    problem: {
      title: 'De werkkopie is nog niet opgehaald',
      hint: 'Haal eerst de werkkopie op: dat is één klik op de overzichtspagina. Daarna kan je verder.',
      actions: ['clone'],
    },
  },
  {
    test: /revision .* in the clone: sync with origin/i,
    problem: {
      title: 'De werkkopie is niet meer bij',
      hint: 'Een stand die je vraagt zit nog niet in de werkkopie. Vernieuw ze vanaf GitLab en probeer dan opnieuw.',
      actions: ['sync'],
    },
  },
  {
    test: /is still running \(|still running/i,
    problem: {
      title: 'Er loopt al een andere taak',
      hint: 'Taken op dezelfde repository lopen één voor één. Wacht tot de huidige taak klaar is en probeer dan opnieuw.',
      actions: [],
    },
  },
  {
    test: /set the git identity/i,
    problem: {
      title: 'Je naam en e-mailadres ontbreken',
      hint: 'Wijzigingen worden in jouw naam gemaakt. Vul eerst je naam en e-mailadres in op de overzichtspagina.',
      actions: [],
    },
  },
  {
    test: /Jira refused the API token/i,
    problem: {
      title: 'Jira weigert de token',
      hint: 'De token klopt niet, is vervallen of is ingetrokken. Sla een nieuwe token op bij de koppelingen (Jira en mail) op het dbt-overzicht.',
      actions: [],
    },
  },
  {
    test: /Jira is not (available|reachable)|Jira answered|\[jira\]\.base_url|Jira API token/i,
    problem: {
      title: 'Jira is niet bereikbaar of niet ingesteld',
      hint: 'Zonder Jira krijg je geen ticketgegevens. Controleer de koppeling met Jira op het dbt-overzicht; blijft het zo, vraag het aan een ontwikkelaar.',
      actions: [],
    },
  },
  {
    test: /SMTP password|SMTP credentials not configured|\[notify\]|smtp_host/i,
    problem: {
      title: 'De mail is niet verbonden',
      hint: 'Je kan de aankondiging bekijken, maar niet versturen. Sla het wachtwoord van de mail op bij de koppelingen op het dbt-overzicht, of vraag het aan een ontwikkelaar.',
      actions: [],
    },
  },
  {
    test: /no rights known for .*sign in again/i,
    problem: {
      title: 'Je rechten zijn niet meer bekend',
      hint: 'Je sessie is verlopen of gaat niet over deze branch. Meld je opnieuw aan.',
      actions: ['signin'],
    },
  },
  {
    test: /no commit email|has no commit email/i,
    problem: {
      title: 'Je GitLab-account heeft geen e-mailadres voor wijzigingen',
      hint: 'Stel op GitLab een e-mailadres in voor je wijzigingen en meld je daarna opnieuw aan.',
      actions: ['signin'],
    },
  },
  {
    test: /you may not (release|force-push|push to)/i,
    problem: {
      title: 'Je hebt hiervoor geen rechten',
      hint: 'Alleen wie op GitLab mag overschrijven op main en op de release branches kan dit doen. Vraag het aan een collega die dat mag, of aan een ontwikkelaar. De reden staat onder "Melding".',
      actions: [],
    },
  },
  // VaultSpeed flows.
  {
    test: /environment content never leaves its environment/i,
    problem: {
      title: 'Deze branch bevat wijzigingen van een omgeving',
      hint: 'Wat op een omgeving (LDV, ABT, CBT of PRD) staat, gaat nooit terug naar een andere branch. Kies een andere bron, of vraag een ontwikkelaar de branch op te schonen.',
      actions: [],
    },
  },
  {
    test: /only receives release branches/i,
    problem: {
      title: 'Deze omgeving neemt enkel release branches aan',
      hint: 'Een losse zip branch kan hier niet naartoe. Stel eerst een release samen en stuur die naar de omgeving.',
      actions: [],
    },
  },
  {
    test: /has not been deployed on/i,
    problem: {
      title: 'Nog niet uitgerold op de omgeving eronder',
      hint: 'Dit is een waarschuwing, geen fout: je kan doorgaan. Controleer wel of je de zip niet te vroeg doorstuurt.',
      actions: [],
    },
  },
  {
    test: /nothing to merge/i,
    problem: {
      title: 'Er is niets om samen te voegen',
      hint: 'Kies minstens één release branch (of zip branch, waar dat mag).',
      actions: [],
    },
  },
  {
    test: /is not a zip branch|is listed twice|not a PML script name/i,
    problem: {
      title: 'Je keuze klopt niet',
      hint: 'Een zip branch heet release/<nummer>_<soort>, een zip kan maar één keer in de lijst staan en een PML-script heet met letters, cijfers, _ - . en eindigt op .sql. Pas je keuze aan.',
      actions: [],
    },
  },
  {
    test: /is not an earlier commit of|is not a commit/i,
    problem: {
      title: 'Dat is geen eerdere stand van de branch',
      hint: 'Je kan een branch alleen terugzetten naar een stand waar hij zelf al langs kwam. Kies een stand uit de geschiedenis van de branch.',
      actions: [],
    },
  },
  {
    test: /is not changed by hand here/i,
    problem: {
      title: 'Hier pas je niets met de hand aan',
      hint: 'Een rechtstreekse aanpassing kan enkel op een omgeving, een release branch of main. Kies een van die branches.',
      actions: [],
    },
  },
  {
    test: /does not exist on origin|on origin\b.*not found|not found.*on origin/i,
    problem: {
      title: 'Die branch staat niet (meer) op GitLab',
      hint: 'Iemand heeft hem misschien verwijderd. Vernieuw de lijst vanaf GitLab en kies opnieuw.',
      actions: ['sync', 'reload'],
    },
  },
  {
    test: /Auth\b|Permission denied|Authentication failed|access denied|refused the token|sign in/i,
    problem: {
      title: 'Niet aangemeld bij GitLab',
      hint: 'GitLab weigerde de aanmelding (een vervallen token, of de sleutel van de hub zelf). Meld je opnieuw aan; als het om de sleutel van de hub gaat, moet een beheerder ze vervangen.',
      actions: ['signin'],
    },
  },
  {
    test: /Network|Could not resolve host|Connection (timed out|refused)|unable to access|did not finish within/i,
    problem: {
      title: 'GitLab was niet bereikbaar',
      hint: 'Een netwerkprobleem, of een opdracht die bleef hangen (ze is gestopt). Probeer opnieuw; blijft het gebeuren, herstel dan de werkkopie.',
      actions: ['repair'],
    },
  },
  {
    test: /index\.lock|uncommitted changes|in progress|interrupted/i,
    problem: {
      title: 'De werkkopie moet hersteld worden',
      hint: 'Een onderbroken taak liet de werkkopie achter in een toestand die andere taken weigeren. Herstellen zet ze terug zoals GitLab ze heeft; op GitLab zelf verandert er niets.',
      actions: ['repair'],
    },
  },
  {
    test: /board changed since you loaded it/i,
    problem: {
      title: 'Iemand anders wijzigde dit bord',
      hint: 'Laad het opnieuw om hun keuzes te zien voor je zelf weer iets wijzigt.',
      actions: ['reload'],
    },
  },
];

const busy: Problem = {
  title: 'Er loopt al een andere taak',
  hint: 'Taken op dezelfde repository lopen één voor één. Wacht tot de huidige taak klaar is en probeer dan opnieuw.',
  actions: [],
};

const forbidden: Problem = {
  title: 'Je hebt hiervoor geen rechten',
  hint: 'Alleen wie op GitLab mag overschrijven op main en op de release branches kan dit doen. Vraag het aan een collega die dat mag, of aan een ontwikkelaar. De reden staat onder "Melding".',
  actions: [],
};

const fallback: Problem = {
  title: 'Dat is niet gelukt',
  hint: 'Open "Melding" voor wat de hub zegt en geef die tekst aan een ontwikkelaar als het blijft gebeuren.',
  actions: [],
};

/** The problem a message stands for; `context` (an `ApiFailure`'s code and status) decides when the text is not enough. */
export function classify(message: string, context: ProblemContext = {}): Problem {
  const found = rules.find((r) => r.test.test(message))?.problem;
  if (found) return found;
  if (context.code === 'busy') return busy;
  if (context.code === 'forbidden' || context.status === 403) return forbidden;
  return fallback;
}
