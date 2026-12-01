// The server's small English state words, as Dutch text. Raw values stay available for details and titles.
import type {
  CredentialCheck,
  DeleteStepOutcome,
  JobKind,
  JobStatus,
  MergeStepOutcome,
  PromotionKind,
  Readiness,
  Step,
  StepOutcome,
  TicketKind,
} from '$lib/api/types';

/** A job's state as one word; `waiting` is a job paused at a botsing, so it waits for the person. */
export const jobStatusLabel = (status: JobStatus | string): string =>
  (
    {
      running: 'bezig',
      waiting: 'wacht op jou',
      interrupted: 'onderbroken',
      done: 'klaar',
      failed: 'mislukt',
    } as Record<string, string>
  )[status] ?? status;

/** What kind of task a job is. */
export const jobKindLabel = (kind: JobKind): string =>
  (
    {
      clone: 'werkkopie ophalen',
      sync: 'vernieuwen vanaf GitLab',
      analysis: 'ticketoverzicht maken',
      release: 'release aanmaken',
      patch: 'patch maken',
      promotion: 'live zetten',
      repair: 'werkkopie herstellen',
      dag: 'release-stappen in Airflow',
      vs_release: 'release samenstellen',
      vs_merge: 'naar een omgeving sturen',
      vs_commit: 'rechtstreekse aanpassing',
      vs_reset: 'branch terugzetten',
      vs_cleanup: 'opruimen',
    } as Record<string, string>
  )[kind] ?? kind;

/** A step of a release or patch run, in the coordinator's words. */
export function stepText(step: Step): string {
  switch (step.action) {
    case 'revert':
      return `${step.ticket} weglaten uit de release`;
    case 'cherry_pick':
      return `De weglating van ${step.tickets.join(', ')} overnemen`;
    case 're_enable':
      return `${step.ticket} alsnog meenemen (de weglating wordt teruggedraaid)`;
    case 'pick':
      return `${step.ticket} toevoegen aan de patch`;
  }
}

/** What happened to a step (a preview only says what would happen). */
export const stepOutcomeLabel: Record<StepOutcome, string> = {
  applied: 'gedaan',
  resolved: 'gedaan, botsing opgelost',
  empty: 'zat er al in',
  skipped: 'overgeslagen',
  planned: 'zou gebeuren',
};

/** A merge step of the VaultSpeed flows. */
export const mergeStepLabel: Record<MergeStepOutcome, string> = {
  merged: 'samengevoegd',
  resolved: 'samengevoegd, botsing opgelost',
  already: 'zat er al in',
  skipped: 'overgeslagen',
  planned: 'zou gebeuren',
};

/** A VaultSpeed clean-up step. */
export const cleanupStepLabel: Record<DeleteStepOutcome, string> = {
  planned: 'gaat weg',
  deleted: 'verwijderd',
  moved: 'verplaatst: blijft staan',
  gone: 'was al weg',
  failed: 'geweigerd: blijft staan',
};

/** The kind detected on the promote page. */
export const promotionKindLabel: Record<PromotionKind, string> = {
  new: 'nieuwe release',
  patch: 'patch op een release die al live staat',
};

/** Where a ticket on the board comes from. */
export const ticketKindLabel: Record<TicketKind, string> = {
  jira: 'Jira-ticket',
  hotfix: 'hotfix (zonder ticket)',
  bugfix: 'bugfix (zonder ticket)',
  branch: 'branch zonder ticket',
};

/** A zip's state on an environment (VaultSpeed overview). */
export const zipStateLabel = { deployed: 'uitgerold', staged: 'klaargezet', errors: 'fouten', none: '—' } as const;

/** GitLab's pipeline states. */
export const pipelineStatusLabel = (status: string): string =>
  (
    {
      created: 'aangemaakt',
      waiting_for_resource: 'wacht op een runner',
      preparing: 'wordt voorbereid',
      pending: 'wacht',
      running: 'bezig',
      success: 'geslaagd',
      failed: 'mislukt',
      canceled: 'geannuleerd',
      skipped: 'overgeslagen',
      manual: 'wacht op een handmatige start',
      scheduled: 'ingepland',
    } as Record<string, string>
  )[status] ?? status;

/** What is wrong with the work copy (`RepoStatus.health[].code`). */
export const healthLabel = (code: string): string =>
  (
    {
      in_progress: 'een vorige taak is halverwege gestopt',
      index_lock: 'een vergrendeling van de werkkopie blijft hangen',
      dirty: 'er staan losse wijzigingen in de werkkopie',
      local_branches: 'de werkkopie heeft eigen branches die er niet horen',
      broken: 'de werkkopie is beschadigd',
    } as Record<string, string>
  )[code] ?? code;

/** Where the credentials in use come from. */
export const credentialSourceLabel: Record<Readiness['credentials'], string> = {
  server: 'ingesteld op de server',
  saved: 'hier opgeslagen',
  missing: 'nog niet ingesteld',
};

/** What the service said when the credentials were last tried (empty: nothing tried). */
export const credentialCheckLabel: Record<CredentialCheck, string> = {
  accepted: 'gecontroleerd: aanvaard',
  refused: 'gecontroleerd: geweigerd',
  unreachable: 'kon niet gecontroleerd worden',
  unchecked: '',
};

export type ServiceKind = 'jira' | 'smtp';
export type ServiceState = { ok: boolean; text: string; detail: string | null };

/** Jira or mail as one Dutch sentence chosen from the structured fields; `detail` is the server's raw text. */
export function serviceState(service: Readiness, kind: ServiceKind): ServiceState {
  const jira = kind === 'jira';
  const name = jira ? 'Jira' : 'Mail';
  const consequence = jira ? '' : ': aankondigingen kan je bekijken, niet versturen';
  const detail = service.detail;
  if (service.check === 'refused') {
    return {
      ok: false,
      text: jira ? 'Jira weigert de token' : `De mailserver weigert het wachtwoord${consequence}`,
      detail,
    };
  }
  if (service.ready) {
    return {
      ok: true,
      text:
        service.check === 'unreachable'
          ? `${name} is ingesteld, maar kon niet gecontroleerd worden`
          : `${name} is verbonden`,
      detail,
    };
  }
  if (service.credentials === 'missing') {
    return {
      ok: false,
      text: jira
        ? 'Jira is niet verbonden: er is nog geen token ingesteld'
        : `Mail is niet verbonden${consequence}`,
      detail,
    };
  }
  if (service.check === 'unreachable') {
    return { ok: false, text: `${name} is niet bereikbaar${consequence}`, detail };
  }
  return { ok: false, text: `${name} is niet verbonden${consequence}`, detail };
}

/** Whether a finished task was an example (a dry run): its result, or the outcome inside it, says so. */
export function jobIsExample(job: { result?: unknown }): boolean {
  const result = job.result;
  if (!result || typeof result !== 'object') return false;
  return [result, ...Object.values(result)].some(
    (value) => !!value && typeof value === 'object' && (value as { dry_run?: unknown }).dry_run === true,
  );
}
