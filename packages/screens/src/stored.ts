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

/** Saves `raw` under `key`, or keeps it for this visit if storage refuses it, and tells every reader. */
export function save(key: string, raw: string) {
  try {
    localStorage.setItem(key, raw);
    unsaved.delete(key);
  } catch {
    unsaved.set(key, raw);
  }
  dispatchEvent(new CustomEvent(key, { detail: raw }));
}

/** Reads the settings under `key` (see `useStored`). */
export function read<T extends object>(
  key: string,
  defaults: () => T,
  checks: Checks<T>,
  oldKey?: string,
): T {
  let raw = unsaved.get(key) ?? null;
  try {
    raw ??=
      localStorage.getItem(key) ??
      (oldKey ? localStorage.getItem(oldKey) : null);
  } catch {} // No storage (the prerender): the defaults.
  const hit = parsed.get(key);
  if (hit?.raw === raw) return hit.value as T;
  const value = defaults();
  let stored: Record<string, unknown> = {};
  try {
    stored = JSON.parse(raw ?? "{}");
  } catch {}
  for (const k of Object.keys(value) as (keyof T & string)[]) {
    const v = stored?.[k];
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
      save(
        key,
        JSON.stringify({ ...read(key, defaults, checks, oldKey), ...s }),
      );
    },
    [key, defaults, checks, oldKey],
  );
  return [value, update] as const;
}
