import { beforeEach, expect, test } from "bun:test";
import { oneOf, read, save } from "./stored";

const store = new Map<string, string>();
let full = false;
globalThis.localStorage = {
  getItem: (k: string) => store.get(k) ?? null,
  setItem: (k: string, v: string) => {
    if (full) throw new DOMException("quota", "QuotaExceededError");
    store.set(k, v);
  },
} as Storage;

const defaults = () => ({ size: "compact", tint: true });
const checks = { size: oneOf("compact", "large", "list") };

beforeEach(() => {
  store.clear();
  full = false;
});

test("a stale or hand-edited value reads as its default; the rest is kept", () => {
  store.set("a", JSON.stringify({ size: "huge", tint: false, extra: 1 }));
  expect(read("a", defaults, checks)).toEqual({ size: "compact", tint: false });
  store.set("a", JSON.stringify({ size: "large", tint: "yes" }));
  expect(read("a", defaults, checks)).toEqual({ size: "large", tint: true });
  store.set("a", "not json");
  expect(read("a", defaults, checks)).toEqual(defaults());
});

test("a save storage refuses still applies for this visit", () => {
  full = true;
  let heard: unknown;
  addEventListener("b", (e) => {
    heard = (e as CustomEvent).detail;
  });
  save("b", JSON.stringify({ size: "list" }));
  expect(read("b", defaults, checks).size).toBe("list");
  expect(heard).toBe('{"size":"list"}');
  full = false;
  save("b", JSON.stringify({ size: "large" }));
  expect(store.get("b")).toBe('{"size":"large"}');
  expect(read("b", defaults, checks).size).toBe("large");
});
