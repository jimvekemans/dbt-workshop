// The ordered path of a release, one line per page: `<Stepper {...dbtPath('new', hub.status)} />`.
import type { Status } from '$lib/api/client';

type StepState = 'done' | 'current' | 'todo' | 'open';
type PathStep = { label: string; href?: string; state: StepState; hint?: string };
type Aside = { label: string; href: string; current?: boolean };
export type Path = { label: string; steps: PathStep[]; aside: Aside[] };

function build(
  label: string,
  current: string,
  steps: { id: string; label: string; href: string; done?: boolean; hint?: string }[],
  aside: { id: string; label: string; href: string }[],
): Path {
  const index = steps.findIndex((s) => s.id === current);
  return {
    label,
    steps: steps.map((s, i) => ({
      label: s.label,
      href: s.href,
      // Only a step whose state the hub knows is called done; an earlier step it cannot check stays open.
      state:
        i === index && !s.done ? 'current' : s.done ? 'done' : (index === -1 || index > i) && s.done === undefined ? 'open' : 'todo',
      hint: s.done === false ? s.hint : undefined,
    })),
    aside: aside.map((a) => ({ label: a.label, href: a.href, current: a.id === current })),
  };
}

/** The steps of a dbt release. With `patch` no step is current and the patch link is. */
export function dbtPath(
  current: 'prepare' | 'new' | 'patch' | 'promote' | 'announce',
  status: Status | null,
): Path {
  const ready = !!status && status.repo.cloned && !!status.identity;
  return build(
    'Stappen van een dbt release',
    current,
    [
      {
        id: 'prepare',
        label: 'Voorbereiden',
        href: '/dbt',
        done: status ? ready : undefined,
        hint: 'Eerst de werkkopie ophalen en zeggen wie je bent',
      },
      { id: 'new', label: 'Tickets kiezen en release maken', href: '/dbt/release/new' },
      { id: 'promote', label: 'Live zetten', href: '/dbt/release/promote' },
      { id: 'announce', label: 'Aankondigen', href: '/announce' },
    ],
    [{ id: 'patch', label: 'Een patch op een bestaande release', href: '/dbt/release/patch' }],
  );
}

/** The steps of a VaultSpeed release. With `cleanup` or `branches` no step is current and that link is. */
export function vaultspeedPath(
  current: 'prepare' | 'release' | 'merge' | 'cleanup' | 'branches',
  status: Status | null,
): Path {
  const cloned = status?.vaultspeed?.repo.cloned;
  return build(
    'Stappen van een VaultSpeed release',
    current,
    [
      {
        id: 'prepare',
        label: 'Voorbereiden',
        href: '/vaultspeed',
        done: status ? !!cloned : undefined,
        hint: 'Eerst de werkkopie ophalen',
      },
      { id: 'release', label: 'Release samenstellen', href: '/vaultspeed/release' },
      { id: 'merge', label: 'Naar een omgeving sturen', href: '/vaultspeed/merge' },
    ],
    [
      { id: 'cleanup', label: 'Opruimen', href: '/vaultspeed/cleanup' },
      { id: 'branches', label: 'Voor ontwikkelaars: een branch herstellen', href: '/vaultspeed/branches' },
    ],
  );
}
