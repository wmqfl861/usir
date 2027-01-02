// SPDX-License-Identifier: AGPL-3.0-only
// The page /oidc in happy-dom, with the markup the build writes (tools/pages.ts).

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { APP_ID } from "../../shared/constants.ts";
import { appLink, type Browser, handBack, onAndroid } from "../src/oidc.ts";
import { DEFAULT_CONFIG } from "../tools/config.ts";
import { sitePages } from "../tools/pages.ts";
import { type Watch, watch } from "./guard.ts";
import { CHINESE, readable } from "./wording.ts";

const STATE = "oF5mE4tiJ9Ni8fSJwZq1Hk2bW3cXu7yRvL0sTgAeDpQ";
const TOKEN = "eyJhbGciOiJSUzI1NiJ9.eyJzdWIiOiIxMjMifQ.c2lnbmF0dXJl";

const CHROME = "AppleWebKit/537.36 (KHTML, like Gecko) Chrome/146.0.0.0";
const IPHONE: Browser = {
  languages: ["zh-CN"],
  userAgent:
    "Mozilla/5.0 (iPhone; CPU iPhone OS 18_7 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Mobile/15E148 Safari/604.1",
  maxTouchPoints: 5,
};
const ANDROID: Browser = {
  languages: ["zh-CN"],
  userAgent: `Mozilla/5.0 (Linux; Android 10; K) ${CHROME} Mobile Safari/537.36`,
  maxTouchPoints: 5,
  userAgentData: { platform: "Android" },
};

function show(): void {
  const page = sitePages(DEFAULT_CONFIG).find((p) => p.file === "oidc.html");
  if (page === undefined) {
    throw new Error("no oidc.html");
  }
  document.body.innerHTML = page.body.text;
}

/**
 * What Android reads out of an intent link (android.content.Intent.parseUri): the part
 * after the last "#" is a list of name=value; each value is percent-decoded once.
 */
function readIntent(link: string): Record<string, string> {
  const at = link.lastIndexOf("#");
  expect(link.slice(at)).toMatch(/^#Intent;.*;end$/);
  const read: Record<string, string> = {};
  for (const item of link.slice(at + "#Intent;".length, -";end".length).split(";")) {
    const equals = item.indexOf("=");
    const name = item.slice(0, equals);
    expect(read).not.toHaveProperty([name]);
    read[name] = decodeURIComponent(item.slice(equals + 1));
  }
  read.data = `${read.scheme}:${link.slice("intent:".length, at)}`;
  return read;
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
      IPHONE,
    );
    expect(target).toBe(`usir://oidc#${fragment}`);
    expect(calls).toEqual(["replaceState /oidc", `open usir://oidc#${fragment}`]);
    const button = byId("open") as HTMLAnchorElement;
    expect(button.getAttribute("href")).toBe(`usir://oidc#${fragment}`);
    expect(button.hidden).toBe(false);
    expect(byId("title").textContent).toBe("回到 U社");
  });

  it("goes to the app by its package name on Android", () => {
    const fragment = `state=${STATE}&id_token=${TOKEN}&authuser=0&prompt=none`;
    const link =
      `intent://oidc#Intent;scheme=usir;package=${APP_ID};S.fragment=state%3D${STATE}` +
      `%26id_token%3D${TOKEN}%26authuser%3D0%26prompt%3Dnone;end`;
    const target = handBack(
      document,
      { pathname: "/oidc", search: "", hash: `#${fragment}` },
      history,
      open,
      ANDROID,
    );
    expect(target).toBe(link);
    expect(calls).toEqual(["replaceState /oidc", `open ${link}`]);
    expect(byId("open").getAttribute("href")).toBe(link);
    expect(readIntent(link)).toEqual({
      data: "usir://oidc",
      scheme: "usir",
      package: APP_ID,
      "S.fragment": fragment,
    });
  });

  it.each([
    ["iOS", IPHONE],
    ["Android", ANDROID],
  ])("%s: what came in the query is not handed back", (_, browser) => {
    const target = handBack(
      document,
      { pathname: "/oidc", search: `?id_token=${TOKEN}&q=1`, hash: `#state=${STATE}` },
      history,
      open,
      browser,
    );
    expect(target).not.toContain(TOKEN);
    expect(target).not.toContain("q=1");
    expect(target).toContain(STATE);
  });

  it("is handed back exactly as written, encoding and all", () => {
    const fragment = "state=a%2Bb&error=user_cancelled_authorize&x=%E4%B8%AD+y&&=";
    handBack(document, { pathname: "/oidc", search: "?q=1", hash: `#${fragment}` }, history, open, {
      ...IPHONE,
      languages: ["en"],
    });
    expect(calls).toEqual(["replaceState /oidc?q=1", `open usir://oidc#${fragment}`]);
    expect(document.documentElement.lang).toBe("en");
    expect(byId("title").textContent).toBe("Back to U社");
  });

  it.each([
    ["an answer", `#state=${STATE}`],
    ["none", ""],
  ])("reads in English for an English browser, with %s", (_name, hash) => {
    expect(readable(document)).toMatch(CHINESE);
    const browser = { ...IPHONE, languages: ["en-GB"] };
    handBack(document, { pathname: "/oidc", search: "", hash }, history, open, browser);
    expect(readable(document)).not.toMatch(CHINESE);
    expect(byId("open").hidden).toBe(hash === "");
  });

  it.each([IPHONE, ANDROID])("never shows it in the page's text or title", (browser) => {
    handBack(
      document,
      { pathname: "/oidc", search: "", hash: `#state=${STATE}&id_token=${TOKEN}` },
      history,
      open,
      browser,
    );
    expect(document.body.textContent).not.toContain(TOKEN);
    expect(document.body.textContent).not.toContain(STATE);
    expect(document.title).not.toContain(TOKEN);
  });
});

describe("the link on Android", () => {
  // Any site can link to /oidc with whatever it likes after "#".
  it.each([
    "state=a%2Bb&x=%E4%B8%AD+y&&=",
    "x;package=com.example.other;S.fragment=y",
    "x;end",
    "x;component=com.example.other/.Main;end#Intent;package=com.example.other;end",
    "S.browser_fallback_url=https%3A%2F%2Fexample.com%2F;",
    "%3Bpackage%3Dcom.example.other%3B",
    "a#b#Intent;scheme=https;end",
    "it's (all) ~*fine*~ !",
  ])("%j reaches the app as it is, and changes nothing else", (fragment) => {
    expect(readIntent(appLink(fragment, true))).toEqual({
      data: "usir://oidc",
      scheme: "usir",
      package: APP_ID,
      "S.fragment": fragment,
    });
  });
});

describe("which browsers get it", () => {
  const on = (userAgent: string, maxTouchPoints: number, platform?: string): Browser => ({
    languages: [],
    userAgent,
    maxTouchPoints,
    ...(platform === undefined ? {} : { userAgentData: { platform } }),
  });

  it.each([
    ["Chrome on a phone", ANDROID],
    [
      "Firefox on a phone",
      on("Mozilla/5.0 (Android 15; Mobile; rv:147.0) Gecko/147.0 Firefox/147.0", 5),
    ],
    [
      "a tablet that asks for desktop pages",
      on(`Mozilla/5.0 (X11; Linux x86_64) ${CHROME} Safari/537.36`, 5, "Linux"),
    ],
    [
      "a laptop with Android",
      on(`Mozilla/5.0 (X11; CrOS x86_64 14541.0.0) ${CHROME} Safari/537.36`, 0, "Android"),
    ],
  ])("%s: Android", (_, browser) => {
    expect(onAndroid(browser)).toBe(true);
  });

  it.each([
    ["Safari on an iPhone", IPHONE],
    [
      "Safari on an iPad, which says it is a Mac",
      on(
        "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Safari/605.1.15",
        5,
      ),
    ],
    [
      "Chrome on Windows with a touch screen",
      on(`Mozilla/5.0 (Windows NT 10.0; Win64; x64) ${CHROME} Safari/537.36`, 10, "Windows"),
    ],
    [
      "Chrome on a Linux computer",
      on(`Mozilla/5.0 (X11; Linux x86_64) ${CHROME} Safari/537.36`, 0, "Linux"),
    ],
  ])("%s: not Android", (_, browser) => {
    expect(onAndroid(browser)).toBe(false);
  });
});

describe("nothing to hand back", () => {
  it.each(["", "#"])("hash %j: says so and opens nothing", (hash) => {
    expect(
      handBack(
        document,
        { pathname: "/oidc", search: `?id_token=${TOKEN}`, hash },
        history,
        open,
        ANDROID,
      ),
    ).toBeNull();
    expect(calls).toEqual([`replaceState /oidc?id_token=${TOKEN}`]);
    expect(byId("open").hidden).toBe(true);
    expect(byId("title").textContent).toBe("没有登录结果");
  });
});
