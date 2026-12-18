import { afterEach, beforeEach, expect, jest, test } from "bun:test";
import { retryLater } from "./retry";

// The browser's window and document, as far as retryLater uses them.
const page = Object.assign(new EventTarget(), {
  hidden: false,
  visibilityState: "visible",
});
beforeEach(() => {
  jest.useFakeTimers();
  Object.assign(globalThis, { window: new EventTarget(), document: page });
  page.hidden = false;
});
afterEach(() => jest.useRealTimers());

/** When `again` is first called, in ms after the failure, up to `until`. */
function firstTry(error: unknown, tries: number, until = 120_000) {
  let at: number | undefined;
  const start = Date.now();
  const stop = retryLater({ error, tries }, () => {
    at ??= Date.now() - start;
  });
  jest.advanceTimersByTime(until);
  stop?.();
  return at;
}

test("backs off from 2 s, doubling, to at most a minute", () => {
  const failed = new TypeError("Load failed");
  expect([0, 1, 2, 4, 5, 10].map((n) => firstTry(failed, n))).toEqual([
    2000, 4000, 8000, 32_000, 60_000, 60_000,
  ]);
});

test("signed out, it doesn't try again", () => {
  const signedOut = Object.assign(new Error("Sign in again."), {
    code: "signed_out",
    status: 401,
  });
  expect(firstTry(signedOut, 0)).toBeUndefined();
});

test("hidden, it waits for the app to come back, then tries at once", () => {
  let tries = 0;
  page.hidden = true;
  const stop = retryLater(
    { error: new Error("database is locked"), tries: 0 },
    () => {
      tries++;
    },
  );
  jest.advanceTimersByTime(60_000);
  expect(tries).toBe(0);
  page.dispatchEvent(new Event("visibilitychange"));
  expect(tries).toBe(1);
  stop?.();
});

test("the network coming back tries at once; stopped, nothing does", () => {
  let tries = 0;
  const stop = retryLater(
    { error: new TypeError("Load failed"), tries: 3 },
    () => {
      tries++;
    },
  );
  window.dispatchEvent(new Event("online"));
  expect(tries).toBe(1);
  stop?.();
  window.dispatchEvent(new Event("online"));
  jest.advanceTimersByTime(60_000);
  expect(tries).toBe(1);
});
