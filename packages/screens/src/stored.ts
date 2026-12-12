import { useCallback, useState } from "react";

function load<T extends object>(key: string, defaults: T, oldKey?: string): T {
  try {
    return {
      ...defaults,
      ...JSON.parse(
        localStorage.getItem(key) ??
          (oldKey && localStorage.getItem(oldKey)) ??
          "{}",
      ),
    };
  } catch {
    return defaults;
  }
}

/** Settings kept in localStorage under `key`, over `defaults`; `oldKey` is read until the first save. */
export function useStored<T extends object>(
  key: string,
  defaults: T,
  oldKey?: string,
) {
  const [value, setValue] = useState(() => load(key, defaults, oldKey));
  const update = useCallback(
    (s: Partial<T>) => {
      setValue((old) => {
        const next = { ...old, ...s };
        localStorage.setItem(key, JSON.stringify(next));
        return next;
      });
    },
    [key],
  );
  return [value, update] as const;
}
