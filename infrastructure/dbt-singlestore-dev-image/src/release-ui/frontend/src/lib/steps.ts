import type { Classification, TicketEntry } from './api/types';

/** What the Jira check decided, as a short Dutch phrase; the server's own reason stays in a tooltip. */
export function classificationText(c: Classification): string {
  if (c.kind === 'no_fix_version') return 'geen DROP fix version';
  return c.kind === 'keep' ? 'hoort bij deze release' : 'hoort niet bij deze release';
}

/** The server's reason, for a tooltip (empty when there is none). */
export const classificationReason = (c: Classification): string => (c.kind === 'no_fix_version' ? '' : c.reason);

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

/** Needs a human look: no fix version (or no Jira data, which also means no fix version). */
export const needsAttention = (t: TicketEntry) =>
  t.classification.kind === 'no_fix_version' ||
  t.kind === 'branch' ||
  (t.kind === 'jira' && t.jira_error !== null);
