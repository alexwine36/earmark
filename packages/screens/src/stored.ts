import { useCallback, useSyncExternalStore } from "react";

/** The last parse per key, so a snapshot is the same object until the stored text changes. */
const parsed = new Map<string, { raw: string | null; value: object }>();

function read<T extends object>(
  key: string,
  defaults: () => T,
  oldKey?: string,
): T {
  let raw: string | null = null;
  try {
    raw =
      localStorage.getItem(key) ??
      (oldKey ? localStorage.getItem(oldKey) : null);
  } catch {} // No storage (the prerender): the defaults.
  const hit = parsed.get(key);
  if (hit?.raw === raw) return hit.value as T;
  let value = defaults();
  try {
    value = { ...value, ...JSON.parse(raw ?? "{}") };
  } catch {}
  parsed.set(key, { raw, value });
  return value;
}

/**
 * Settings kept in localStorage under `key`, over `defaults`; `oldKey` is read until the first
 * save. Every caller sees each save, and a save fires a `key` event on window. Pass a
 * `defaults` that keeps its identity (a module-level function), so `update` does too.
 */
export function useStored<T extends object>(
  key: string,
  defaults: () => T,
  oldKey?: string,
) {
  const subscribe = useCallback(
    (changed: () => void) => {
      addEventListener(key, changed);
      return () => removeEventListener(key, changed);
    },
    [key],
  );
  const snapshot = () => read(key, defaults, oldKey);
  const value = useSyncExternalStore(subscribe, snapshot, snapshot);
  const update = useCallback(
    (s: Partial<T>) => {
      localStorage.setItem(
        key,
        JSON.stringify({ ...read(key, defaults, oldKey), ...s }),
      );
      dispatchEvent(new Event(key));
    },
    [key, defaults, oldKey],
  );
  return [value, update] as const;
}
