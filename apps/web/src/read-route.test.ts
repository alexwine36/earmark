import { expect, test } from "bun:test";
import { Route, spent } from "./routes/books.$id.read";

test("a chapter link, once opened, keeps the mode and drops where to open", () => {
  const validate = Route.options.validateSearch as (s: object) => object;
  const search = validate({ mode: "listen", block: "b", ms: 5 });
  expect(search).toEqual({ mode: "listen", block: "b", ms: 5 });
  expect(spent(search)).toEqual({ mode: "listen" });
  expect(spent({ block: "b" })).toEqual({});
});
