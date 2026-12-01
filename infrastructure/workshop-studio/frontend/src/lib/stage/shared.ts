import { useSyncExternalStore } from 'react'

/**
 * A small value kept in `localStorage` and shared by every window of the studio on this machine (the presenter's
 * window and the audience screen): the pattern of `lib/quiz.ts`, as a helper. A write in one window reaches the others
 * through the `storage` event; without `localStorage` (a private window) the value lives as long as the page.
 */
export interface SharedStore<T> {
  key: string
  read: () => T
  write: (next: T) => void
  update: (change: (now: T) => T) => void
  subscribe: (listener: () => void) => () => void
  /** Forget what was read (tests: after changing `localStorage` by hand). */
  reset: () => void
}

export function sharedStore<T>(key: string, clean: (raw: unknown) => T): SharedStore<T> {
  const fallback = clean(null)
  let memory: string | null = null
  let cachedRaw: string | null | undefined
  let cached: T = fallback
  const listeners = new Set<() => void>()

  const readRaw = (): string | null => {
    try {
      return localStorage.getItem(key)
    } catch {
      return memory
    }
  }
  const read = (): T => {
    const raw = readRaw()
    if (raw === cachedRaw) return cached
    cachedRaw = raw
    try {
      cached = raw ? clean(JSON.parse(raw)) : fallback
    } catch {
      cached = fallback
    }
    return cached
  }
  const write = (next: T) => {
    const raw = JSON.stringify(next)
    memory = raw
    try {
      localStorage.setItem(key, raw)
    } catch {
      /* private window: the value lives as long as this page */
    }
    listeners.forEach((l) => l())
  }
  const subscribe = (listener: () => void) => {
    listeners.add(listener)
    const onStorage = (e: StorageEvent) => (e.key === key || e.key === null) && listener()
    window.addEventListener('storage', onStorage)
    return () => {
      listeners.delete(listener)
      window.removeEventListener('storage', onStorage)
    }
  }
  return {
    key,
    read,
    write,
    update: (change) => write(change(read())),
    subscribe,
    reset: () => {
      cachedRaw = undefined
      memory = null
    },
  }
}

export function useShared<T>(store: SharedStore<T>): T {
  return useSyncExternalStore(store.subscribe, store.read, store.read)
}
