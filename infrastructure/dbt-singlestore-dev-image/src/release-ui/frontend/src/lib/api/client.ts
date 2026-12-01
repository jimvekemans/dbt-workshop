// The release hub API (`vdp release serve`, /api/v1). Types come from the Rust structs (types.ts).
import type {
  AnalysisCreate,
  AnalysisSummary,
  AnalysisView,
  Announcement,
  AnnouncementSend,
  AnnouncementSent,
  ApiError,
  CleanupReport,
  CloneRequest,
  ConflictVersionsView,
  Detection,
  GitIdentity,
  JiraCredentials,
  Job as HubJob,
  JobResult,
  PatchCreate,
  PromotionCreate,
  Readiness,
  ReleaseBranch,
  ReleaseCreate,
  ReleaseDag,
  ReleaseDagUpdate,
  Resolution,
  SessionUser,
  SmtpCredentials,
  Status as HubStatus,
  VsCleanupCreate,
  VsCommitCreate,
  VsJobResult,
  VsSummary,
  VsFile,
  VsMergeCreate,
  VsReleaseCreate,
  VsResetCreate,
  VsStatus,
  CommitRef,
  Pipeline,
  FileChanges,
  FileDiff,
} from './types';

export const API = '/api/v1';

// The hub serialises its extensions by segment and leaves their job results open (`JobResult` ends in an open
// variant, `Status` and `SessionUser` in an open map). This UI knows one extension, VaultSpeed (`vaultspeed`), so
// it reads those places with the extension's own types: `VsJobResult` and `VsSummary`.

/** The dbt side's job results: the generated `JobResult` without its open variant. */
type DbtJobResult = Extract<JobResult, { type: 'repo' | 'analysis' | 'release' | 'patch' | 'promotion' | 'dag' }>;

/** A job of either side, with the results this UI knows (dbt's and VaultSpeed's). */
export type Job = Omit<HubJob, 'result'> & { result: DbtJobResult | VsJobResult | null };

/** `GET /status`, with the VaultSpeed summary under its segment (absent or null when the extension is off). */
export type Status = HubStatus & { vaultspeed?: VsSummary | null };

/** Called when the hub answers 401 (the session ended): the layout shows the sign-in again. */
let unauthorized: (() => void) | undefined;
export const onUnauthorized = (callback: () => void) => {
  unauthorized = callback;
};

/** A non-2xx answer: `code` is `bad_request`, `not_found`, `conflict`, `busy` or `internal`. */
export class ApiFailure extends Error {
  constructor(
    readonly status: number,
    readonly code: string,
    message: string,
  ) {
    super(message);
  }
}

async function call<T>(method: string, path: string, body?: unknown): Promise<T> {
  let response: Response;
  try {
    response = await fetch(API + path, {
      method,
      credentials: 'same-origin',
      headers: body === undefined ? {} : { 'Content-Type': 'application/json' },
      body: body === undefined ? undefined : JSON.stringify(body),
    });
  } catch (e) {
    throw new ApiFailure(0, 'unreachable', `The release hub is not reachable (${String(e)})`);
  }
  const text = await response.text();
  const data: unknown = text ? JSON.parse(text) : null;
  if (response.status === 401) unauthorized?.();
  if (!response.ok) {
    const error = data as Partial<ApiError> | null;
    throw new ApiFailure(response.status, error?.code ?? 'error', error?.error ?? response.statusText);
  }
  return data as T;
}

const query = (params: Record<string, string | number>) =>
  Object.entries(params)
    .map(([k, v]) => `${encodeURIComponent(k)}=${encodeURIComponent(String(v))}`)
    .join('&');

const segment = (value: string) => value.split('/').map(encodeURIComponent).join('/');

export const api = {
  status: () => call<Status>('GET', '/status'),
  signIn: (token: string) => call<SessionUser>('POST', '/session', { token }),
  signOut: () => call<null>('DELETE', '/session'),
  repair: () => call<Job>('POST', '/repo/repair'),
  reclone: (url?: string) => call<Job>('POST', '/repo/reclone', url ? { url } : {}),
  resolve: (jobId: string, resolution: Resolution) =>
    call<Job>('POST', `/jobs/${jobId}/resolution`, resolution),
  conflictFile: (jobId: string, path: string) =>
    call<ConflictVersionsView>('GET', `/jobs/${jobId}/conflict?path=${encodeURIComponent(path)}`),
  setIdentity: (identity: GitIdentity) => call<GitIdentity>('PUT', '/identity', identity),
  /** Credentials for Jira or SMTP when the server's secrets have none: kept on the server, never sent back. */
  saveJiraCredentials: (credentials: JiraCredentials) => call<Readiness>('PUT', '/credentials/jira', credentials),
  saveSmtpCredentials: (credentials: SmtpCredentials) => call<Readiness>('PUT', '/credentials/smtp', credentials),
  forgetCredentials: (service: 'jira' | 'smtp') => call<Readiness>('DELETE', `/credentials/${service}`),
  /** Tries the credentials in place on their server again (Jira: who am I; SMTP: a login, no mail). */
  checkCredentials: (service: 'jira' | 'smtp') => call<Readiness>('POST', `/credentials/${service}/check`),
  clone: (request: CloneRequest) => call<Job>('POST', '/repo/clone', request),
  sync: () => call<Job>('POST', '/repo/sync'),
  releaseBranches: () => call<ReleaseBranch[]>('GET', '/release-branches'),
  promotion: (branch: string) => call<Detection>('GET', `/release-branches/${segment(branch)}/promotion`),
  /** The release DAG as origin has it on a release branch (DROP steps for a new release). */
  releaseDag: (branch: string) => call<ReleaseDag>('GET', `/release-branches/${segment(branch)}/dag`),
  /** Commits the edited DAG on the release branch and pushes it (a job). */
  saveReleaseDag: (branch: string, update: ReleaseDagUpdate) =>
    call<Job>('PUT', `/release-branches/${segment(branch)}/dag`, update),
  analyses: () => call<AnalysisSummary[]>('GET', '/analyses'),
  analyse: (request: AnalysisCreate) => call<Job>('POST', '/analyses', request),
  analysis: (id: string) => call<AnalysisView>('GET', `/analyses/${id}`),
  select: (id: string, selection: string[], version?: number) =>
    call<AnalysisView>('PUT', `/analyses/${id}/selection`, { selection, version }),
  announcement: (id: string, branch?: string) =>
    call<Announcement>(
      'GET',
      `/analyses/${id}/announcement${branch ? `?branch=${encodeURIComponent(branch)}` : ''}`,
    ),
  announce: (request: AnnouncementSend) => call<AnnouncementSent>('POST', '/announcements', request),
  release: (request: ReleaseCreate) => call<Job>('POST', '/releases', request),
  patch: (request: PatchCreate) => call<Job>('POST', '/patches', request),
  promote: (request: PromotionCreate) => call<Job>('POST', '/promotions', request),
  jobs: () => call<Job[]>('GET', '/jobs'),
  job: (id: string, after = 0) => call<Job>('GET', `/jobs/${id}?after=${after}`),
  /** The files between two commits (object ids or `origin/<branch>`), with the commits and authors in between. */
  changes: (from: string, to: string) => call<FileChanges>('GET', `/changes?${query({ from, to })}`),
  /** What promoting `branch` would change on main (a patch: the merge result, with conflicts). */
  promotionChanges: (branch: string) => call<FileChanges>('GET', `/changes/promotion?${query({ branch })}`),
  changeFile: (from: string, to: string, path: string) =>
    call<FileDiff>('GET', `/changes/file?${query({ from, to, path })}`),
};

/** Which side of the hub a job runs on: dbt (`/jobs`) or VaultSpeed (`/vaultspeed/jobs`). */
export type Scope = 'dbt' | 'vaultspeed';

/** The job calls of one side (JobLog and the conflict resolver work for both). */
export const jobsApi = (scope: Scope = 'dbt') => {
  const base = scope === 'vaultspeed' ? '/vaultspeed' : '';
  return {
    job: (id: string, after = 0) => call<Job>('GET', `${base}/jobs/${id}?after=${after}`),
    jobs: () => call<Job[]>('GET', `${base}/jobs`),
    resolve: (jobId: string, resolution: Resolution) =>
      call<Job>('POST', `${base}/jobs/${jobId}/resolution`, resolution),
    conflictFile: (jobId: string, path: string) =>
      call<ConflictVersionsView>('GET', `${base}/jobs/${jobId}/conflict?path=${encodeURIComponent(path)}`),
  };
};

/** The VaultSpeed side: the framework repository. */
export const vs = {
  status: (refreshJira = false) => call<VsStatus>('GET', `/vaultspeed/status${refreshJira ? '?jira=refresh' : ''}`),
  clone: (request: CloneRequest) => call<Job>('POST', '/vaultspeed/repo/clone', request),
  sync: () => call<Job>('POST', '/vaultspeed/repo/sync'),
  repair: () => call<Job>('POST', '/vaultspeed/repo/repair'),
  reclone: (url?: string) => call<Job>('POST', '/vaultspeed/repo/reclone', url ? { url } : {}),
  release: (create: VsReleaseCreate) => call<Job>('POST', '/vaultspeed/releases', create),
  merge: (create: VsMergeCreate) => call<Job>('POST', '/vaultspeed/merges', create),
  commit: (create: VsCommitCreate) => call<Job>('POST', '/vaultspeed/commits', create),
  reset: (create: VsResetCreate) => call<Job>('POST', '/vaultspeed/resets', create),
  /** Spring cleaning: every zip and release branch on origin with the reasons it may go. */
  cleanup: () => call<CleanupReport>('GET', '/vaultspeed/cleanup'),
  cleanups: (create: VsCleanupCreate) => call<Job>('POST', '/vaultspeed/cleanups', create),
  pipeline: (sha: string) => call<Pipeline | null>('GET', `/vaultspeed/pipeline?${query({ sha })}`),
  file: (branch: string, path: string) => call<VsFile>('GET', `/vaultspeed/file?${query({ branch, path })}`),
  tree: (branch: string, dir: string) => call<string[]>('GET', `/vaultspeed/tree?${query({ branch, dir })}`),
  history: (branch: string, limit = 30) =>
    call<CommitRef[]>('GET', `/vaultspeed/history?${query({ branch, limit })}`),
  changes: (from: string, to: string) => call<FileChanges>('GET', `/vaultspeed/changes?${query({ from, to })}`),
  /** One file's diff; a zip compares its entries, and `entry` diffs one of them. */
  changeFile: (from: string, to: string, path: string, entry?: string) =>
    call<FileDiff>('GET', `/vaultspeed/changes/file?${query({ from, to, path, ...(entry ? { entry } : {}) })}`),
  ...jobsApi('vaultspeed'),
};

export const message = (e: unknown) => (e instanceof Error ? e.message : String(e));

/** Polls a job until it ends, handing new steps to `onSteps`. */
export async function follow(
  id: string,
  onSteps: (job: Job) => void,
  interval = 500,
): Promise<Job> {
  let after = 0;
  for (;;) {
    const job = await api.job(id, after);
    after = job.last_seq;
    onSteps(job);
    if (job.status !== 'running') return job;
    await new Promise((resolve) => setTimeout(resolve, interval));
  }
}
