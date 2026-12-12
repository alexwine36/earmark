import { expect, test } from "bun:test";
import { tintStyle } from "./appearance";

test("a coloured cover tints with its hue", () => {
  expect(tintStyle({ hue: 210, chroma: 0.12 }, true)).toEqual({
    "--tint-h": 210,
    "--tint-c": 1,
  } as object);
});

test("no cover, a near-grey cover, or the setting off falls back to neutral", () => {
  expect(tintStyle(null, true)).toBeUndefined();
  expect(tintStyle({ hue: 210, chroma: 0.015 }, true)).toBeUndefined();
  expect(tintStyle({ hue: 210, chroma: 0.12 }, false)).toBeUndefined();
  expect(tintStyle({ hue: null, chroma: 0.12 }, true)).toBeUndefined();
  expect(tintStyle({ hue: 210, chroma: null }, true)).toBeUndefined();
});
