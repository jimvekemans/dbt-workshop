/**
 * Extra repositories the clone form offers as buttons. None: the hub's own `[release_hub].repo_url` is always offered
 * (as "configured"), so a URL that belongs to the installation is never repeated here.
 */
export type RepoPreset = { name: string; url: string; description: string };

export const REPOSITORIES: RepoPreset[] = [];
