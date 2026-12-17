// SPDX-License-Identifier: AGPL-3.0-only
// The page /oidc in happy-dom, with the markup the build writes (tools/pages.ts).

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { handBack } from "../src/oidc.ts";
import { PAGES } from "../tools/pages.ts";
import { type Watch, watch } from "./guard.ts";

const STATE = "oF5mE4tiJ9Ni8fSJwZq1Hk2bW3cXu7yRvL0sTgAeDpQ";
const TOKEN = "eyJhbGciOiJSUzI1NiJ9.eyJzdWIiOiIxMjMifQ.c2lnbmF0dXJl";

function show(): void {
  const page = PAGES.find((p) => p.file === "oidc.html");
  if (page === undefined) {
    throw new Error("no oidc.html");
  }
  document.body.innerHTML = page.body.text;
}

const byId = (id: string) => document.getElementById(id) as HTMLElement;

let seen: Watch;
let calls: string[];
const history = {
  replaceState: (_data: unknown, _unused: string, url?: string | URL | null) => {
    calls.push(`replaceState ${String(url)}`);
  },
};
const open = (url: string) => {
  calls.push(`open ${url}`);
};

beforeEach(() => {
  seen = watch();
  calls = [];
  show();
});
afterEach(() => {
  expect(seen.sent).toEqual([]);
  expect(seen.logged).toEqual([]);
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

describe("the sign-in answer", () => {
  it("leaves the address bar before the app is opened with all of it", () => {
    const fragment = `state=${STATE}&id_token=${TOKEN}&authuser=0&prompt=none`;
    const target = handBack(
      document,
      { pathname: "/oidc", search: "", hash: `#${fragment}` },
      history,
      open,
      ["zh-CN"],
    );
    expect(target).toBe(`usir://oidc#${fragment}`);
    expect(calls).toEqual(["replaceState /oidc", `open usir://oidc#${fragment}`]);
    const button = byId("open") as HTMLAnchorElement;
    expect(button.getAttribute("href")).toBe(`usir://oidc#${fragment}`);
    expect(button.hidden).toBe(false);
    expect(byId("title").textContent).toBe("回到 U社");
  });

  it("is handed back exactly as written, encoding and all", () => {
    const fragment = "state=a%2Bb&error=user_cancelled_authorize&x=%E4%B8%AD+y&&=";
    handBack(document, { pathname: "/oidc", search: "?q=1", hash: `#${fragment}` }, history, open, [
      "en",
    ]);
    expect(calls).toEqual(["replaceState /oidc?q=1", `open usir://oidc#${fragment}`]);
    expect(document.documentElement.lang).toBe("en");
    expect(byId("title").textContent).toBe("Back to U社");
  });

  it("never shows it in the page's text or title", () => {
    handBack(
      document,
      { pathname: "/oidc", search: "", hash: `#state=${STATE}&id_token=${TOKEN}` },
      history,
      open,
      ["zh-CN"],
    );
    expect(document.body.textContent).not.toContain(TOKEN);
    expect(document.body.textContent).not.toContain(STATE);
    expect(document.title).not.toContain(TOKEN);
  });
});

describe("nothing to hand back", () => {
  it.each(["", "#"])("hash %j: says so and opens nothing", (hash) => {
    expect(
      handBack(document, { pathname: "/oidc", search: "", hash }, history, open, ["zh"]),
    ).toBeNull();
    expect(calls).toEqual(["replaceState /oidc"]);
    expect(byId("open").hidden).toBe(true);
    expect(byId("title").textContent).toBe("没有登录结果");
  });
});
