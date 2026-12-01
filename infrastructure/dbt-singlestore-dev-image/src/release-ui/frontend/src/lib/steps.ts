import type { Classification, Step, StepOutcome, TicketEntry } from './api/types';

export function describe(step: Step): string {
  switch (step.action) {
    case 'revert':
      return `Revert ${step.ticket}`;
    case 'cherry_pick':
      return `Neem de revert van ${step.tickets.join(', ')} over`;
    case 're_enable':
      return `Heractiveer ${step.ticket} (revert van de revert)`;
    case 'pick':
      return `Cherry-pick ${step.ticket}`;
  }
}

export const outcomeLabel: Record<StepOutcome, string> = {
  applied: 'toegepast',
  resolved: 'toegepast, conflicts opgelost',
  empty: 'al van kracht',
  skipped: 'overgeslagen',
  planned: 'gepland',
};

export function classificationText(c: Classification): string {
  return c.kind === 'no_fix_version' ? 'geen DROP fix version' : c.reason;
}

/** Everything a filter can match on. */
export function haystack(t: TicketEntry): string {
  return [
    t.id,
    t.jira?.summary,
    t.jira?.assignee,
    t.jira?.reporter,
    t.jira?.status,
    ...(t.jira?.components ?? []),
    ...(t.jira?.fix_versions ?? []),
    ...t.merges.map((m) => `${m.subject} ${m.author} ${m.short}`),
  ]
    .filter(Boolean)
    .join(' ')
    .toLowerCase();
}

/** Needs a human look: no fix version or no Jira data. */
export const needsAttention = (t: TicketEntry) =>
  t.classification.kind === 'no_fix_version' ||
  t.kind === 'branch' ||
  (t.kind === 'jira' && t.jira_error !== null);
