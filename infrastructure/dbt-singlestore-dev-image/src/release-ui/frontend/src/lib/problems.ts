// Turns a failure (an API error or a failed job's error) into what happened and what fixes it.

export type ProblemAction = 'preview' | 'analyse' | 'repair' | 'reclone' | 'signin' | 'reload' | 'recreate';

export type Problem = { title: string; hint: string; actions: ProblemAction[] };

const rules: { test: RegExp; problem: Problem }[] = [
  {
    test: /refused: .*protected: the release tools never/i,
    problem: {
      title: 'dev wordt nooit beschreven',
      hint: 'De release tools committen nooit op dev en pushen er nooit naar. Kies een release branch.',
      actions: [],
    },
  },
  {
    test: /moved since the preview/i,
    problem: {
      title: 'Origin is gewijzigd na je preview',
      hint: 'Iemand pushte naar de branch (of main) na de preview. Er is niets overschreven. Doe opnieuw een preview om de huidige stand te zien.',
      actions: ['preview'],
    },
  },
  {
    test: /stale analysis|moved since the analysis|no longer exists/i,
    problem: {
      title: 'De analyse is verouderd',
      hint: 'dev, main of de release branch is verschoven (of verwijderd) sinds de analyse. Analyseer opnieuw; je keuzes op het board moet je opnieuw maken op de nieuwe analyse.',
      actions: ['analyse'],
    },
  },
  {
    test: /exists on origin/i,
    problem: {
      title: 'De release branch bestaat al',
      hint: 'Maak ze opnieuw aan (ze wordt vervangen met een lease; de preview toont wat enkel de oude branch had), of patch ze in de plaats.',
      actions: ['recreate'],
    },
  },
  {
    test: /accept (that|the loss) explicitly|drops \d+ commit|bring them to/i,
    problem: {
      title: 'Commits zouden verloren gaan',
      hint: 'Fixes die enkel op de branch of op main staan, zouden verdwijnen. Vraag de developers om ze eerst naar dev te mergen, of vink "accept" aan in de preview.',
      actions: ['preview'],
    },
  },
  {
    test: /promote it as a patch/i,
    problem: {
      title: 'Dit is een patch',
      hint: 'main heeft al een deel van deze release, dus een nieuwe promotie (reset van main) kan niet. Kies "patch" of "zoals gedetecteerd" en doe opnieuw een preview.',
      actions: [],
    },
  },
  {
    test: /emergency fix version/i,
    problem: {
      title: 'Geen eigen release voor een EDROP',
      hint: 'EDROP-tickets gaan in een patch van een bestaande release. Analyseer een patch van die release branch met deze fix version.',
      actions: [],
    },
  },
  {
    test: /rolls it back|rolls main back|older/i,
    problem: {
      title: 'Dit is een rollback',
      hint: 'main heeft een nieuwere release. Deze promoten zet main terug (rollback); vink de rollback-bevestiging aan in de preview als je dat wil.',
      actions: ['preview'],
    },
  },
  {
    test: /aborted/i,
    problem: {
      title: 'Gestopt bij een conflict',
      hint: 'Je brak af bij een conflict: er is niets gepusht. Pas de selectie aan (zie de suggesties) of beslis over de bestanden, en voer opnieuw uit.',
      actions: ['preview'],
    },
  },
  {
    test: /StaleLease|stale info/i,
    problem: {
      title: 'De push is geweigerd: de branch is verschoven',
      hint: 'Iemand pushte intussen; er is niets overschreven. Doe opnieuw een preview.',
      actions: ['preview'],
    },
  },
  {
    test: /NonFastForward|non-fast-forward|fetch first/i,
    problem: {
      title: 'De push is geweigerd: origin heeft commits die deze run niet heeft',
      hint: 'Doe opnieuw een preview om te zien wat origin nu heeft.',
      actions: ['preview'],
    },
  },
  {
    test: /Protected|not allowed to (force )?push|protected branch/i,
    problem: {
      title: 'GitLab weigerde de push (protected branch)',
      hint: 'Je account mag niet (force-)pushen naar deze branch. Een Maintainer met "Allowed to force push" op main en release/* moet de release doen.',
      actions: [],
    },
  },
  {
    test: /HookDeclined|hook declined|remote rejected/i,
    problem: {
      title: 'Een GitLab server hook weigerde de push',
      hint: 'Een check aan de serverkant (bv. de secret scanner) weigerde ze. De job log bevat de melding van GitLab.',
      actions: [],
    },
  },
  {
    test: /Auth\b|Permission denied|Authentication failed|access denied|refused the token|sign in/i,
    problem: {
      title: 'Niet geautoriseerd',
      hint: 'De credentials werden geweigerd (een vervallen GitLab token, of de SSH key van de hub om te fetchen). Meld opnieuw aan; als het om de SSH key gaat, vervangt een administrator secrets/id_rsa.',
      actions: ['signin'],
    },
  },
  {
    test: /Network|Could not resolve host|Connection (timed out|refused)|unable to access|did not finish within/i,
    problem: {
      title: 'Origin was niet bereikbaar',
      hint: 'Een netwerkprobleem of een git-commando dat bleef hangen (het is gestopt). Probeer opnieuw; check de health van de clone als het blijft gebeuren.',
      actions: ['repair'],
    },
  },
  {
    test: /index\.lock|uncommitted changes|in progress|interrupted/i,
    problem: {
      title: 'De clone moet hersteld worden',
      hint: 'Een onderbroken job liet de clone achter in een toestand die andere jobs weigeren. Repair zet ze terug naar origin (op origin verandert niets).',
      actions: ['repair'],
    },
  },
  {
    test: /board changed since you loaded it/i,
    problem: {
      title: 'Iemand anders wijzigde dit board',
      hint: 'Herlaad het om hun keuzes te zien voor je opnieuw wijzigt.',
      actions: ['reload'],
    },
  },
];

export function classify(message: string): Problem {
  return (
    rules.find((r) => r.test.test(message))?.problem ?? {
      title: 'De job is mislukt',
      hint: 'Zie de melding en de job log.',
      actions: [],
    }
  );
}
