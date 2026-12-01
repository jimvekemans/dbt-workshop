const time = new Intl.DateTimeFormat('nl-BE', { dateStyle: 'medium', timeStyle: 'short' });
const clock = new Intl.DateTimeFormat('nl-BE', { timeStyle: 'medium' });

/** Seconds since the epoch (git). */
export const commitDate = (seconds: number) => time.format(new Date(seconds * 1000));
/** Milliseconds since the epoch (the hub). */
export const date = (ms: number) => time.format(new Date(ms));
export const clockTime = (ms: number) => clock.format(new Date(ms));

export function ago(ms: number, now = Date.now()) {
  const minutes = Math.round((now - ms) / 60000);
  if (minutes < 1) return 'zonet';
  if (minutes < 60) return `${minutes} min geleden`;
  const hours = Math.round(minutes / 60);
  if (hours < 48) return `${hours} u geleden`;
  return `${Math.round(hours / 24)} dagen geleden`;
}

export const short = (hash: string | null | undefined) => (hash ?? '').slice(0, 8);

export const plural = (n: number, one: string, many = `${one}s`) => `${n} ${n === 1 ? one : many}`;

/**
 * A commit subject without git's wrappers, for where a ticket has no Jira summary: `Revert "…"` and `Reapply "…"` are
 * unwrapped and a leading `Merge branch '…' into '…'` is dropped. A subject that is nothing but wrappers stays as it is.
 */
export function readableSubject(subject: string): string {
  let text = subject.trim();
  const wrapper = /^(?:Revert|Reapply) "(.*)"$/s;
  for (let inner = wrapper.exec(text)?.[1]; inner !== undefined; inner = wrapper.exec(text)?.[1]) {
    text = inner.trim();
  }
  text = text.replace(/^Merge branch '[^']*' into '[^']*':?\s*/, '').trim();
  return text || subject.trim();
}
