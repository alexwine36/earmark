import { useCallback, useSyncExternalStore } from "react";

/** A check per setting; a stored value that fails it (stale, hand-edited) reads as the default. */
export type Checks<T> = { [K in keyof T]?: (v: unknown) => boolean };

/** A check for a setting with a fixed set of values. */
export const oneOf =
  (...values: unknown[]) =>
  (v: unknown) =>
    values.includes(v);

const NONE = {};

/** The last parse per key, so a snapshot is the same object until the stored text changes. */
const parsed = new Map<string, { raw: string | null; value: object }>();
/** What a save couldn't write to storage (private mode, quota), kept for this visit. */
const unsaved = new Map<string, string>();

/** Where a user's change to a store is sent besides storage (the server), once signed in. */
let sender: ((key: string, value: unknown) => void) | undefined;

export function sendTo(send: typeof sender) {
  sender = send;
}

/** The text stored under `key` (or `oldKey`), or null. */
export function stored(key: string, oldKey?: string): string | null {
  let raw = unsaved.get(key) ?? null;
  try {
    raw ??=
      localStorage.getItem(key) ??
      (oldKey ? localStorage.getItem(oldKey) : null);
  } catch {} // No storage (the prerender): nothing.
  return raw;
}

/**
 * Saves `raw` under `key`, or keeps it for this visit if storage refuses it, and tells every
 * reader. `null` removes it: every reader then sees the defaults.
 */
export function save(key: string, raw: string | null) {
  try {
    if (raw === null) localStorage.removeItem(key);
    else localStorage.setItem(key, raw);
    unsaved.delete(key);
  } catch {
    if (raw !== null) unsaved.set(key, raw);
  }
  dispatchEvent(new CustomEvent(key, { detail: raw }));
}

/** A user's change to the settings under `key`: saved, and sent where `sendTo` says. */
export function change(key: string, value: object) {
  save(key, JSON.stringify(value));
  sender?.(key, value);
}

/** Reads the settings under `key` (see `useStored`). */
export function read<T extends object>(
  key: string,
  defaults: () => T,
  checks: Checks<T>,
  oldKey?: string,
): T {
  const raw = stored(key, oldKey);
  const hit = parsed.get(key);
  if (hit?.raw === raw) return hit.value as T;
  const value = defaults();
  let values: Record<string, unknown> = {};
  try {
    values = JSON.parse(raw ?? "{}");
  } catch {}
  for (const k of Object.keys(value) as (keyof T & string)[]) {
    const v = values?.[k];
    const ok = checks[k] ?? ((v) => typeof v === typeof value[k]);
    if (ok(v)) value[k] = v as T[typeof k];
  }
  parsed.set(key, { raw, value });
  return value;
}

/**
 * Settings kept in localStorage under `key`, over `defaults`; `oldKey` is read until the first
 * save. Each value is checked by `checks` (by default: the same type as its default). Every
 * caller sees each save, and a save fires a `key` CustomEvent on window with the saved text.
 * A save is also sent where `sendTo` says (the server, which keeps them per user).
 * Pass `defaults` and `checks` that keep their identity (module-level), so `update` does too.
 */
export function useStored<T extends object>(
  key: string,
  defaults: () => T,
  oldKey?: string,
  checks: Checks<T> = NONE,
) {
  const subscribe = useCallback(
    (changed: () => void) => {
      addEventListener(key, changed);
      return () => removeEventListener(key, changed);
    },
    [key],
  );
  const snapshot = () => read(key, defaults, checks, oldKey);
  const value = useSyncExternalStore(subscribe, snapshot, snapshot);
  const update = useCallback(
    (s: Partial<T>) => {
      change(key, { ...read(key, defaults, checks, oldKey), ...s });
    },
    [key, defaults, checks, oldKey],
  );
  return [value, update] as const;
}
