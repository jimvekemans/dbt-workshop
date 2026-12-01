// The VaultSpeed side's status (zips per environment, release branches), shared by its pages.
import { message, vs } from './api/client';
import type { BranchRight, SessionUser, VsStatus, ZipRow } from './api/types';
import { commitDate, plural } from './format';

class VaultSpeed {
  status = $state<VsStatus | null>(null);
  error = $state<string | null>(null);
  loading = $state(false);

  async load(refreshJira = false) {
    this.loading = true;
    try {
      this.status = await vs.status(refreshJira);
      this.error = null;
    } catch (e) {
      this.error = message(e);
    } finally {
      this.loading = false;
    }
    return this.status;
  }
}

export const vaultspeed = new VaultSpeed();

/** The right that applies to `branch` (exact names first, then patterns such as `feature/*`). */
export function rightFor(user: SessionUser | null | undefined, branch: string): BranchRight | null {
  const rights = user?.vaultspeed ?? [];
  const exact = rights.find((r) => r.branch === branch);
  if (exact) return exact;
  return (
    rights.find((r) => r.branch.endsWith('*') && branch.startsWith(r.branch.slice(0, -1))) ?? null
  );
}

/** Without sign-in (local use) everything is allowed; with it, the GitLab right decides. */
export function may(
  auth: string | undefined,
  user: SessionUser | null | undefined,
  branch: string,
  need: 'push' | 'force',
): { ok: boolean; reason: string | null } {
  if (auth !== 'gitlab') return { ok: true, reason: null };
  const right = rightFor(user, branch);
  const ok = !!right && (need === 'push' ? right.push : right.force);
  return { ok, reason: ok ? null : (right?.reason ?? `je mag niet ${need === 'push' ? 'pushen naar' : 'force-pushen naar'} ${branch}`) };
}

/**
 * Deployed, staged, failed or nothing, per environment, for a zip.
 *
 * The deploy archives a zip only when it succeeded: a zip with failures stays staged and the next deploy retries it. Its
 * `deploy_errors_*.csv` files are never removed from the branch, so they say "failed" only while the zip is still waiting
 * (staged, or not archived at all). Once it is archived and no longer staged they are history (see `envTitle`).
 */
export function envState(zip: ZipRow, env: string): 'deployed' | 'staged' | 'errors' | 'none' {
  const state = zip.environments[env];
  if (!state) return 'none';
  if (state.errors.length && (state.staged || !state.deployed)) return 'errors';
  if (state.deployed) return 'deployed';
  if (state.staged) return 'staged';
  return 'none';
}

/** Why a zip has its state on an environment: the tooltip of the pill. */
export function envTitle(zip: ZipRow, env: string): string {
  const info = zip.environments[env];
  const files = (info?.errors ?? []).join('\n');
  switch (envState(zip, env)) {
    case 'deployed': {
      const by = info?.deployed;
      const archived = by ? `Gearchiveerd door de deploy van ${env}: ${by.subject} (${by.short}, ${commitDate(by.timestamp)}).` : '';
      return files ? `${archived}\nEen eerdere poging liet foutenbestanden achter:\n${files}` : archived;
    }
    case 'staged':
      return `Gemerged in ${env}, nog niet gearchiveerd: wacht op de deploy van CI.`;
    case 'errors':
      return `De deploy van ${env} liet foutenbestanden achter en ${
        info?.staged ? 'de zip staat nog in staging: de volgende deploy probeert opnieuw' : 'de zip is niet gearchiveerd'
      }.\n${files}`;
    default:
      return `Niet in ${env}.`;
  }
}

export const DROP = /^\d{4}_E?DROP\d{1,2}(\.\d{1,3})?$/;

/** `2026_DROP25.1` → `2026_DROP25` (the Jira fix version). */
export const fixVersionOf = (drop: string) => drop.replace(/\.\d+$/, '');

/** A release name the build page proposes, and why. */
export type ReleaseSuggestion = { name: string; exists: boolean; waiting: number; reason: string };

const FIX_VERSION = /^\d{4}_E?DROP\d{1,2}$/;

/**
 * Release names worth proposing, best first.
 *
 * A fix version is waiting when zip branches that are in no release and not deployed on the highest environment carry a
 * ticket with it: it proposes the release still open for it (not in the highest environment yet), else its next number.
 * The fix version most zips wait for comes first. Open releases nothing waits for follow, newest first.
 */
export function releaseSuggestions(status: VsStatus, prefix: string): ReleaseSuggestion[] {
  const top = status.environments.at(-1)?.name ?? '';
  const releases = status.releases.flatMap((release) => {
    const name = release.branch.startsWith(prefix) ? release.branch.slice(prefix.length) : '';
    if (!DROP.test(name)) return [];
    const [version = '', n] = name.split('.');
    return [{ name, version, n: Number(n ?? 0), open: !release.merged_into.includes(top) }];
  });

  const waiting = new Map<string, number>();
  for (const zip of status.zips) {
    if (!zip.branch || zip.releases.length || envState(zip, top) === 'deployed') continue;
    const versions = new Set(zip.tickets.flatMap((t) => t.fix_versions).filter((v) => FIX_VERSION.test(v)));
    for (const version of versions) waiting.set(version, (waiting.get(version) ?? 0) + 1);
  }

  const byName = (a: { name: string }, b: { name: string }) => b.name.localeCompare(a.name, undefined, { numeric: true });
  const proposals: ReleaseSuggestion[] = [];
  for (const [version, count] of waiting) {
    const own = releases.filter((r) => r.version === version);
    const open = own.filter((r) => r.open).sort(byName)[0];
    proposals.push({
      name: open ? open.name : `${version}.${Math.max(0, ...own.map((r) => r.n)) + 1}`,
      exists: !!open,
      waiting: count,
      reason: `${plural(count, 'zip wacht', 'zips wachten')} · ${open ? 'bestaat, uitbreiden' : 'nieuw'}`,
    });
  }
  proposals.sort((a, b) => b.waiting - a.waiting || byName(a, b));
  for (const release of releases.filter((r) => r.open).sort(byName)) {
    if (proposals.some((p) => p.name === release.name)) continue;
    proposals.push({ name: release.name, exists: true, waiting: 0, reason: `bestaat, nog niet in ${top}` });
  }
  return proposals;
}
