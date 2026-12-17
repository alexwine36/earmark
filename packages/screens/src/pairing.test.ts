import { expect, test } from "bun:test";
import {
  connectLink,
  handled,
  inTheClear,
  isNewLink,
  readConnectLink,
  serverHost,
} from "./pairing";

test("the app reads back the link the web shows", () => {
  const link = connectLink("https://earmark.example.com:8443", "a+b/c=");
  expect(readConnectLink(link)).toEqual({
    server: "https://earmark.example.com:8443",
    code: "a+b/c=",
  });
});

test("anything else isn't a link to connect with", () => {
  for (const link of [
    "https://earmark.example.com/connect?server=https://x&pair=1",
    "earmark://auth?code=1&state=2",
    "earmark://connect?server=https://x",
    "earmark://connect?pair=1",
    "earmark://connect?server=javascript:alert(1)&pair=1",
    connectLink("https://earmark.example.com@evil.net", "1"),
    connectLink("https://earmark.example.com/earmark", "1"),
    "not a url",
  ])
    expect(readConnectLink(link)).toBeUndefined();
});

test("only plain http past the home network is in the clear", () => {
  expect(inTheClear("http://earmark.example.com")).toBe(true);
  expect(inTheClear("http://203.0.113.9:8080")).toBe(true);
  expect(inTheClear("http://172.32.0.1")).toBe(true);
  expect(inTheClear("http://100.128.0.1")).toBe(true);
  expect(inTheClear("http://[::ffff:8.8.8.8]")).toBe(true);
  for (const home of [
    "https://earmark.example.com",
    "http://localhost:8080",
    "http://127.0.0.1",
    "http://192.168.1.20:8080",
    "http://10.0.0.2",
    "http://172.20.0.5",
    "http://nas.local:8080",
    "http://[::1]:8080",
    "http://[fd12:3456::1]",
    "http://nas:8080",
    "http://earmark.lan",
    "http://earmark.home.arpa",
    "http://earmark.internal",
    "http://100.101.102.103",
    "http://[::ffff:192.168.1.20]",
  ])
    expect(inTheClear(home)).toBe(false);
});

test("the user is shown the host, as the DNS sees it, and nothing that passes for another", () => {
  expect(serverHost("https://earmark.example.com:8443/")).toBe(
    "earmark.example.com:8443",
  );
  expect(serverHost("https://bücher.example")).toBe("xn--bcher-kva.example");
  for (const lookalike of [
    "https://earmark.example.com@evil.net",
    "https://user:pw@earmark.example.com",
    "https://earmark.example.com/earmark",
    "https://earmark.example.com/?x=1",
    "https://earmark.example.com/#x",
    "ftp://earmark.example.com",
  ])
    expect(serverHost(lookalike)).toBeUndefined();
});

test("a link handled before a reload isn't handled again", () => {
  const kept = new Map<string, string>();
  const storage = {
    getItem: (k: string) => kept.get(k) ?? null,
    setItem: (k: string, v: string) => void kept.set(k, v),
  };
  const auth = "earmark://auth?code=c&state=s";
  // Opened while the app ran (the browser's sign-in), then Connect reloaded the page,
  // and the plugin gives the same link as the current one.
  expect(isNewLink(auth, storage)).toBe(true);
  handled(auth, storage);
  expect(isNewLink(auth, storage)).toBe(false);
  expect(isNewLink(connectLink("https://x.example", "p"), storage)).toBe(true);
});
