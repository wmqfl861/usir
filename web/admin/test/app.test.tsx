// SPDX-License-Identifier: AGPL-3.0-only
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { render } from "preact";
import { act } from "preact/test-utils";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { AdminApi, type Fetch } from "../src/api.ts";
import { App } from "../src/app.tsx";
import { DirectoryApi } from "../src/directory.ts";
import {
  ACCOUNT_TEXT,
  COMMON_TEXT,
  DIRECTORY_TEXT,
  formatTime,
  LOGINS_TEXT,
  NOTICES,
  OVERVIEW_TEXT,
  REPORT_TEXT,
  TEXT,
  UPDATE_TEXT,
} from "../src/strings.ts";
import { FakeServer } from "./fake.ts";

const SESSION = "/_usir/admin/v1/session";
const ASSERTION = "/_usir/admin/v1/directory_assertion";
const UPDATES = "/_usir/admin/v1/updates";
const DIRECTORY = "https://directory.usir.test";
const HOUR = 3_600_000;

let root: HTMLElement;

beforeEach(() => {
  root = document.createElement("div");
  document.body.append(root);
});

afterEach(() => {
  // Within act, or the page would listen for a new link a while into the next test.
  act(() => render(null, root));
  root.remove();
  window.history.replaceState(null, "", "/admin/");
  vi.useRealTimers();
});

/** Opens the backend at `path` (relative to the page's origin) against `server`. */
function open(path: string, server: FakeServer, fetch: Fetch = server.fetch): void {
  window.history.replaceState(null, "", path);
  const api = new AdminApi(fetch);
  render(<App api={api} directory={new DirectoryApi(api, fetch)} window={window} />, root);
}

/** Lets that much time pass, on the clock that stands for the real one. */
async function pass(ms: number): Promise<void> {
  await act(async () => {
    await vi.advanceTimersByTimeAsync(ms);
  });
}

/** The backend asks once whether it manages the directory, after the session is known. */
async function asked(server: FakeServer): Promise<void> {
  await vi.waitFor(() => expect(server.callsTo("POST", ASSERTION)).toHaveLength(1));
}

function official(server: FakeServer): void {
  server.answer("POST", ASSERTION, 200, {
    v: 1,
    assertion: "c2lnbmVk",
    expires_ts: Date.now() + 5 * 60_000,
    directory_url: DIRECTORY,
  });
}

async function shows(text: string): Promise<void> {
  await vi.waitFor(() => expect(root.textContent).toContain(text));
}

function signedIn(server: FakeServer, actor = "ak", expiresTs = Date.now() + 8 * HOUR): void {
  server.answer("GET", SESSION, 200, { v: 1, actor, expires_ts: expiresTs });
}

describe("the first page", () => {
  it("asks for what the browser checks know of, and for nothing else", async () => {
    // Those checks fail on any other call, but they run at night only.
    const known = JSON.parse(
      readFileSync(
        resolve(import.meta.dirname, "../../../tests/e2e/wp10/browser/first-page.json"),
        "utf8",
      ),
    ) as { each_load: string[]; overview: string[] };
    const server = new FakeServer();
    signedIn(server);

    open("/admin/", server);

    await shows(OVERVIEW_TEXT.unavailable);
    await vi.waitFor(() => expect(root.textContent).not.toContain(COMMON_TEXT.loading));
    const calls = server.calls.map(({ method, url }) => `${method} ${url.split("?")[0]}`);
    expect([...new Set(calls)].sort()).toEqual(
      ["GET session", ...known.each_load, ...known.overview]
        .map((call) => call.replace(" ", " /_usir/admin/v1/"))
        .sort(),
    );
  });
});

describe("logging in with a link", () => {
  it("takes the token out of the address before it sends it, then shows who is logged in", async () => {
    const server = new FakeServer();
    server.answer("POST", SESSION, 200, { v: 1, expires_ts: Date.now() + 8 * HOUR });
    signedIn(server);
    const hashes: string[] = [];
    const watching: Fetch = (url, init) => {
      hashes.push(window.location.hash);
      return server.fetch(url, init);
    };

    open("/admin/accounts#link=AbC-_9", server, watching);

    await shows("ak 已登录");
    await asked(server);
    expect(window.location.pathname).toBe("/admin/accounts");
    expect(window.location.hash).toBe("");
    await vi.waitFor(() => expect(server.calls).toHaveLength(5));
    expect(hashes).toEqual(["", "", "", "", ""]);
    const calls = server.calls.map((c) => `${c.method} ${c.url}`);
    expect(calls.slice(0, 2)).toEqual([`POST ${SESSION}`, `GET ${SESSION}`]);
    // Then, in any order, the directory question, the server's version and the accounts
    // page's list.
    expect(calls.slice(2).sort()).toEqual(
      [
        `POST ${ASSERTION}`,
        `GET ${UPDATES}`,
        "GET /_usir/admin/v1/accounts?state=suspended",
      ].sort(),
    );
    expect(server.calls[0]?.body).toEqual({ v: 1, link_token: "AbC-_9" });
    expect(root.querySelector("h2")?.textContent).toBe("账号");
  });

  it("refuses a malformed link without calling the server", async () => {
    const server = new FakeServer();
    open("/admin/#link=not a token", server);

    await shows(NOTICES.linkInvalid);
    expect(server.calls).toEqual([]);
    expect(window.location.hash).toBe("");
  });

  it("says the link is no good when the server refuses it", async () => {
    const server = new FakeServer();
    server.answer("POST", SESSION, 401, { errcode: "USIR_ADMIN_SESSION_INVALID" });
    open("/admin/#link=used", server);

    await shows(NOTICES.linkInvalid);
    expect(root.textContent).toContain(TEXT.signedOutTitle);
    expect(server.calls).toHaveLength(1);
  });

  // The address then differs only after the "#", and no browser loads the page again for that.
  const openedInThisTab = (hash: string) =>
    act(() => {
      window.history.replaceState(null, "", `/admin/${hash}`);
      window.dispatchEvent(new window.Event("hashchange"));
    });

  it("takes a new link in the tab that it is open in", async () => {
    const server = new FakeServer();
    server.answer("GET", SESSION, 401, { errcode: "USIR_ADMIN_SESSION_REQUIRED" });
    open("/admin/", server);
    await shows(TEXT.signedOutTitle);
    openedInThisTab("#top");
    expect(server.calls).toHaveLength(1);

    server.answer("POST", SESSION, 200, { v: 1, expires_ts: Date.now() + 8 * HOUR });
    signedIn(server);
    openedInThisTab("#link=AbC-_9");
    await shows("ak 已登录");
    expect(window.location.hash).toBe("");
    expect(server.callsTo("POST", SESSION)[0]?.body).toEqual({ v: 1, link_token: "AbC-_9" });
  });

  it("starts over with the new link's session, for the directory too", async () => {
    const server = new FakeServer();
    signedIn(server);
    official(server);
    open("/admin/", server);
    await shows(DIRECTORY_TEXT.group);

    server.answer("POST", SESSION, 200, { v: 1, expires_ts: Date.now() + 8 * HOUR });
    signedIn(server, "bea");
    openedInThisTab("#link=AbC-_9");
    expect(root.textContent).toContain(TEXT.checking);
    await shows("bea 已登录");
    await shows(DIRECTORY_TEXT.group);
    expect(server.callsTo("POST", ASSERTION)).toHaveLength(2);
  });

  it("says to wait after too many refused links", async () => {
    const server = new FakeServer();
    server.answer("POST", SESSION, 429, { errcode: "M_LIMIT_EXCEEDED" });
    open("/admin/#link=abc", server);

    await shows(NOTICES.rateLimited);
  });

  it("says the server cannot be reached", async () => {
    const server = new FakeServer();
    server.failNetwork("POST", SESSION);
    open("/admin/#link=abc", server);

    await shows(NOTICES.network);
  });

  it("blames the link for nothing else that goes wrong", async () => {
    const server = new FakeServer();
    server.answer("POST", SESSION, 500, { errcode: "M_UNKNOWN" });
    open("/admin/#link=abc", server);

    await shows(NOTICES.unknown);
    expect(root.textContent).not.toContain(NOTICES.linkInvalid);
  });
});

describe("without a link", () => {
  it("asks for a link when there is no session", async () => {
    const server = new FakeServer();
    server.answer("GET", SESSION, 401, { errcode: "USIR_ADMIN_SESSION_REQUIRED" });
    open("/admin/", server);

    await shows(TEXT.signedOutTitle);
    expect(root.querySelector("[role=alert]")).toBeNull();
    expect(server.calls.map((c) => c.method)).toEqual(["GET"]);
  });

  it("does not take a server that fails for one that has no session", async () => {
    const server = new FakeServer();
    server.answer("GET", SESSION, 500, { errcode: "M_UNKNOWN" });
    open("/admin/", server);

    await shows(NOTICES.unknown);
    expect(root.textContent).not.toContain(NOTICES.sessionEnded);
  });

  it("keeps a session the browser already has", async () => {
    const server = new FakeServer();
    signedIn(server, "ops");
    open("/admin/", server);

    await shows("ops 已登录");
    expect(root.querySelector("h2")?.textContent).toBe("概况");
  });
});

describe("signed in", () => {
  it("moves between pages with the History API", async () => {
    const server = new FakeServer();
    signedIn(server);
    const pushState = vi.spyOn(window.history, "pushState");
    open("/admin/", server);
    await shows("ak 已登录");

    root.querySelector<HTMLAnchorElement>("a[href='/admin/servers']")?.click();
    await vi.waitFor(() => expect(root.querySelector("h2")?.textContent).toBe("屏蔽的服务器"));
    expect(pushState).toHaveBeenCalledWith({ entry: expect.any(Number) }, "", "/admin/servers");
    expect(window.location.pathname).toBe("/admin/servers");
    expect(root.querySelector("a[href='/admin/servers']")?.getAttribute("aria-current")).toBe(
      "page",
    );

    window.history.replaceState(null, "", "/admin/");
    window.dispatchEvent(new window.Event("popstate"));
    await vi.waitFor(() => expect(root.querySelector("h2")?.textContent).toBe("概况"));
    pushState.mockRestore();
  });

  it("closes the list of pages, which a phone opens with a button, once a page is chosen", async () => {
    const server = new FakeServer();
    signedIn(server);
    open("/admin/", server);
    await shows("ak 已登录");
    const menu = root.querySelector<HTMLButtonElement>("header .menu");
    const pages = root.querySelector("nav");
    const state = () => [menu?.getAttribute("aria-expanded"), pages?.className];
    expect(menu?.textContent).toBe(TEXT.menu);
    expect(menu?.getAttribute("aria-controls")).toBe(pages?.id);
    expect(state()).toEqual(["false", ""]);

    menu?.click();
    await vi.waitFor(() => expect(state()).toEqual(["true", "open"]));
    root.querySelector<HTMLAnchorElement>("a[href='/admin/accounts']")?.click();
    await vi.waitFor(() => expect(root.querySelector("h2")?.textContent).toBe("账号"));
    expect(state()).toEqual(["false", ""]);

    // Going back closes it as well.
    menu?.click();
    await vi.waitFor(() => expect(state()).toEqual(["true", "open"]));
    window.history.replaceState(null, "", "/admin/");
    window.dispatchEvent(new window.Event("popstate"));
    await vi.waitFor(() => expect(root.querySelector("h2")?.textContent).toBe("概况"));
    expect(state()).toEqual(["false", ""]);
  });

  it("goes on where one page cannot be drawn", async () => {
    const server = new FakeServer();
    signedIn(server);
    // No answer of the module: what the report is about is missing.
    const report = { report_id: `r_${"a".repeat(22)}` };
    server.answer("GET", "/_usir/admin/v1/reports?state=open", 200, { v: 1, items: [report] });
    open("/admin/reports", server);
    await shows(COMMON_TEXT.broken);
    expect(root.querySelector("header .who")?.textContent).toContain("ak 已登录");

    act(() => root.querySelector<HTMLAnchorElement>("a[href='/admin/accounts']")?.click());
    await vi.waitFor(() => expect(root.querySelector("h2")?.textContent).toBe("账号"));
    expect(root.textContent).not.toContain(COMMON_TEXT.broken);
  });

  it("leads from a report to an account and back, and writes no ID down", async () => {
    const api = "/_usir/admin/v1";
    const id = `r_${"a".repeat(22)}`;
    const mallory = "@mallory:hs1.usir.test";
    const report = {
      report_id: id,
      origin: "local",
      from_server: "hs1.usir.test",
      created_ts: 1,
      received_ts: 1,
      target: { kind: "dm", user_id: mallory },
      reason: "harassment",
      state: "open",
      evidence_count: 0,
      evidence: [],
    };
    const server = new FakeServer();
    signedIn(server);
    server.answer("GET", `${api}/reports?state=open`, 200, { v: 1, items: [report] });
    server.answer("GET", `${api}/reports/${id}`, 200, { v: 1, report });
    server.answer("GET", `${api}/accounts/${encodeURIComponent(mallory)}`, 200, {
      v: 1,
      account: { user_id: mallory, state: "active", tier: "standard" },
    });
    server.answer("GET", `${api}/accounts?state=suspended`, 200, { v: 1, items: [] });
    const button = (text: string) =>
      [...root.querySelectorAll("button")].find((b) => b.textContent?.includes(text));
    const input = () => root.querySelector<HTMLInputElement>("form.add input")?.value;
    /** As the browser's back button: the entry before, which the console left as it was. */
    const back = (path: string) =>
      act(() => {
        window.history.replaceState(null, "", path);
        window.dispatchEvent(new window.Event("popstate"));
      });

    open("/admin/reports", server);
    await vi.waitFor(() => expect(button(REPORT_TEXT.details)).toBeDefined());
    act(() => button(REPORT_TEXT.details)?.click());
    await shows(REPORT_TEXT.id(id));
    act(() => button(REPORT_TEXT.goToAccount(mallory))?.click());
    await vi.waitFor(() => expect(root.querySelector("h2")?.textContent).toBe("账号"));
    expect(input()).toBe(mallory);
    await vi.waitFor(() => expect(button(ACCOUNT_TEXT.suspend)).toBeDefined());
    expect(window.location.href).toBe(`${window.location.origin}/admin/accounts`);
    expect(window.history.state).toEqual({ entry: expect.any(Number) });

    // The report that the operator came from is open again, not the list.
    back("/admin/reports");
    await shows(REPORT_TEXT.id(id));
    expect(input()).toBe(id);
    expect(server.callsTo("GET", `${api}/reports?state=open`)).toHaveLength(1);

    // Whoever logs in next in this tab does not see it.
    server.answer("DELETE", SESSION, 200, { v: 1 });
    act(() => button(TEXT.logOut)?.click());
    await shows(TEXT.signedOutTitle);
    server.answer("POST", SESSION, 200, { v: 1, expires_ts: Date.now() + 8 * HOUR });
    signedIn(server, "bea");
    act(() => {
      window.history.replaceState(null, "", "/admin/reports#link=AbC-_9");
      window.dispatchEvent(new window.Event("hashchange"));
    });
    await shows("bea 已登录");
    await vi.waitFor(() => expect(button(REPORT_TEXT.details)).toBeDefined());
    expect(input()).toBe("");
    expect(root.textContent).not.toContain(REPORT_TEXT.id(id));
  });

  const CONFIG = "/_usir/admin/v1/config";
  const EMPTY = { v: 1, items: [] };
  const NO_VALUES = { v: 1, values: {} };
  it.each([
    [
      "",
      "概况",
      [
        ["/_usir/admin/v1/reports?state=open", EMPTY],
        [CONFIG, NO_VALUES],
      ],
    ],
    ["reports", "举报", [["/_usir/admin/v1/reports?state=open", EMPTY]]],
    ["accounts", "账号", [["/_usir/admin/v1/accounts?state=suspended", EMPTY]]],
    ["communities", "社群", [["/_usir/admin/v1/blocked_communities", EMPTY]]],
    ["servers", "屏蔽的服务器", [["/_usir/admin/v1/blocked_servers", EMPTY]]],
    ["announcements", "公告", [["/_usir/admin/v1/announcements", EMPTY]]],
    ["contact", "联系方式", [["/_usir/admin/v1/contact", { v: 1 }]]],
    [
      "invites",
      "邀请码",
      [
        ["/_usir/admin/v1/invite_codes", EMPTY],
        [CONFIG, NO_VALUES],
      ],
    ],
    ["retention", "保留期", [[CONFIG, NO_VALUES]]],
    ["storage", "存储额度", [[CONFIG, NO_VALUES]]],
    ["settings", "可调数值", [[CONFIG, NO_VALUES]]],
    ["log", "治理日志", [["/_usir/admin/v1/actions", EMPTY]]],
  ] as const)("reads what the page /admin/%s shows", async (path, title, reads) => {
    const server = new FakeServer();
    signedIn(server);
    for (const [url, body] of reads) {
      server.answer("GET", url, 200, body);
    }
    open(`/admin/${path}`, server);

    await shows("ak 已登录");
    for (const [url] of reads) {
      await vi.waitFor(() => expect(server.callsTo("GET", url)).toHaveLength(1));
    }
    expect(root.querySelector("h2")?.textContent).toBe(title);
    expect(root.textContent).not.toContain(TEXT.notFound);
  });

  it("asks for nothing on the files page until the operator names a file or a community", async () => {
    const server = new FakeServer();
    signedIn(server);
    open("/admin/media", server);

    await shows("ak 已登录");
    await asked(server);
    expect(root.querySelector("h2")?.textContent).toBe("文件");
    expect(root.querySelectorAll("main form")).toHaveLength(2);
    expect(server.calls.map((c) => `${c.method} ${c.url}`)).toEqual([
      `GET ${SESSION}`,
      `POST ${ASSERTION}`,
      `GET ${UPDATES}`,
    ]);
  });

  it("says so for a path that is no page", async () => {
    const server = new FakeServer();
    signedIn(server);
    open("/admin/nope", server);

    await shows(TEXT.notFound);
  });

  it("logs out", async () => {
    const server = new FakeServer();
    signedIn(server);
    server.answer("DELETE", SESSION, 200, { v: 1 });
    open("/admin/", server);
    await shows("ak 已登录");
    await asked(server);

    [...root.querySelectorAll<HTMLButtonElement>("header button")]
      .find((button) => button.textContent === TEXT.logOut)
      ?.click();

    await shows(NOTICES.loggedOut);
    expect(server.calls.at(-1)?.method).toBe("DELETE");
    expect(server.calls.at(-1)?.init.body).toBeUndefined();
  });

  it("says that it is still logged in when the server did not log it out", async () => {
    const server = new FakeServer();
    const until = Date.now() + 8 * HOUR;
    signedIn(server, "ak", until);
    open("/admin/", server);
    await shows("ak 已登录");
    await asked(server);
    const notice = () => root.querySelector("main > [role=alert]")?.textContent;
    const logOut = () =>
      [...root.querySelectorAll("button")].find((b) => b.textContent === TEXT.logOut);

    for (const fails of [
      () => server.failNetwork("DELETE", SESSION),
      () => server.answer("DELETE", SESSION, 500, { errcode: "M_UNKNOWN" }),
    ]) {
      fails();
      const answer = server.hold("DELETE", SESSION);
      act(() => logOut()?.click());
      expect(notice()).toBeUndefined();
      expect(logOut()?.disabled).toBe(true);
      answer();
      await vi.waitFor(() => expect(notice()).toBe(TEXT.stillSignedIn(formatTime(until))));
      expect(root.textContent).not.toContain(TEXT.signedOutTitle);
      expect(logOut()?.disabled).toBe(false);
    }

    // Whoever goes on reads it no longer.
    act(() => root.querySelector<HTMLAnchorElement>('nav a[href="/admin/log"]')?.click());
    expect(notice()).toBeUndefined();

    // The server had done it the last time, and only its answer was lost.
    server.answer("DELETE", SESSION, 401, { errcode: "USIR_ADMIN_SESSION_INVALID" });
    act(() => logOut()?.click());
    await shows(NOTICES.loggedOut);
    expect(server.callsTo("DELETE", SESSION)).toHaveLength(3);
  });

  it("ends every login, and asks for a new link", async () => {
    const server = new FakeServer();
    signedIn(server);
    official(server);
    server.answer("DELETE", "/_usir/admin/v1/sessions", 200, { v: 1, ended: 1 });
    open("/admin/", server);
    await shows(DIRECTORY_TEXT.group);
    const press = (text: string) =>
      act(() => [...root.querySelectorAll("button")].find((b) => b.textContent === text)?.click());

    press(LOGINS_TEXT.end);
    press(LOGINS_TEXT.confirm);

    await shows(NOTICES.allEnded);
    await shows(TEXT.signedOutTitle);
    expect(root.textContent).not.toContain("ak 已登录");
    expect(server.calls.at(-1)?.method).toBe("DELETE");
  });

  it("shows that the session ended when it expires", async () => {
    vi.useFakeTimers({ toFake: ["Date", "setTimeout", "clearTimeout"] });
    vi.setSystemTime(1_000_000);
    const expiresTs = 1_000_000 + HOUR;
    const server = new FakeServer();
    signedIn(server, "ak", expiresTs);
    open("/admin/", server);
    await shows("ak 已登录");

    // waitFor moves the fake clock too, so count from wherever it is now.
    act(() => {
      vi.advanceTimersByTime(expiresTs - Date.now() - 1);
    });
    expect(root.textContent).toContain("ak 已登录");

    act(() => {
      vi.advanceTimersByTime(1);
    });
    expect(root.textContent).toContain(NOTICES.sessionEnded);
  });

  it.each([9, -9])(
    "shows that when it is so on the server, on a computer whose clock is %i hours ahead",
    async (hours) => {
      vi.useFakeTimers({ toFake: ["Date", "setTimeout", "clearTimeout"] });
      const server = new FakeServer();
      server.now = () => Date.now() - hours * HOUR;
      const expiresTs = server.now() + 8 * HOUR;
      signedIn(server, "ak", expiresTs);
      open("/admin/", server);
      await shows("ak 已登录");

      const left = () => expiresTs - (Date.now() - hours * HOUR);
      await pass(left() - 2_000);
      expect(root.textContent).toContain("ak 已登录");
      await pass(4_000);
      expect(root.textContent).toContain(NOTICES.sessionEnded);
    },
  );
});

describe("a missing security update", () => {
  const own = { v: 1, release: 1, date: "2026-12-23", checking: true, checked_ts: Date.now() };
  const missing = { ...own, newer: { release: 3, date: "2027-01-10", security: true } };
  const notice = () => root.querySelector(".update");

  it("is on every page, read once", async () => {
    const server = new FakeServer();
    signedIn(server);
    official(server);
    server.answer("GET", UPDATES, 200, missing);
    open("/admin/", server);
    await shows(UPDATE_TEXT.missingWhy(1, 3, "2027-01-10"));

    await vi.waitFor(() => expect(root.querySelectorAll("nav a").length).toBeGreaterThan(12));
    for (const link of root.querySelectorAll<HTMLAnchorElement>("nav a")) {
      act(() => link.click());
      expect(root.querySelector("main h2")?.textContent).toBe(link.textContent);
      expect(notice()?.textContent).toContain(UPDATE_TEXT.missing);
    }
    expect(server.callsTo("GET", UPDATES)).toHaveLength(1);
  });

  it("is over once the server says so", async () => {
    const server = new FakeServer();
    signedIn(server);
    server.queue("GET", UPDATES, { status: 200, body: missing });
    server.answer("GET", UPDATES, 200, { ...own, release: 3 });
    open("/admin/", server);
    await shows(UPDATE_TEXT.missing);

    const reload = [...root.querySelectorAll("button")].find(
      (b) => b.textContent === COMMON_TEXT.reload,
    );
    act(() => reload?.click());
    await vi.waitFor(() => expect(notice()).toBeNull());
    expect(root.querySelector(".version")?.textContent).toContain(
      UPDATE_TEXT.installed(3, "2026-12-23"),
    );
  });

  it("stays when the server cannot be asked again", async () => {
    const server = new FakeServer();
    signedIn(server);
    server.queue("GET", UPDATES, { status: 200, body: missing });
    server.failNetwork("GET", UPDATES);
    open("/admin/", server);
    await shows(UPDATE_TEXT.missing);

    const reload = [...root.querySelectorAll("button")].find(
      (b) => b.textContent === COMMON_TEXT.reload,
    );
    act(() => reload?.click());
    await vi.waitFor(() => expect(server.callsTo("GET", UPDATES)).toHaveLength(2));
    await new Promise((resolve) => setTimeout(resolve));
    expect(notice()).not.toBeNull();
  });

  it.each([
    ["there is none", { ...own }],
    ["the newer version is none", { ...own, newer: { ...missing.newer, security: false } }],
    ["the answer is no answer", null],
  ])("is not announced when %s", async (_, answer) => {
    const server = new FakeServer();
    signedIn(server);
    if (answer !== null) {
      server.answer("GET", UPDATES, 200, answer);
    }
    open("/admin/servers", server);
    await shows("ak 已登录");
    await vi.waitFor(() => expect(server.callsTo("GET", UPDATES)).toHaveLength(1));
    await new Promise((resolve) => setTimeout(resolve));
    expect(notice()).toBeNull();
    expect(root.querySelector("main h2")?.textContent).toBe("屏蔽的服务器");
  });

  it("leads back to the login notice when the session has ended", async () => {
    const server = new FakeServer();
    signedIn(server);
    server.answer("GET", UPDATES, 401, { errcode: "USIR_ADMIN_SESSION_INVALID" });
    open("/admin/media", server);

    await shows(NOTICES.sessionEnded);
  });
});

describe("the directory's pages", () => {
  it("are there on the official server, whose module signs assertions", async () => {
    const server = new FakeServer();
    signedIn(server);
    official(server);
    server.answer("GET", `${DIRECTORY}/admin/v1/listings`, 200, { v: 1, items: [] });
    open("/admin/", server);
    await shows("ak 已登录");

    await vi.waitFor(() =>
      expect(root.querySelector("nav section h2")?.textContent).toBe(DIRECTORY_TEXT.group),
    );
    root.querySelector<HTMLAnchorElement>("a[href='/admin/directory']")?.click();
    await vi.waitFor(() => expect(root.querySelector("main h2")?.textContent).toBe("目录里的社群"));
    await shows(DIRECTORY_TEXT.empty);
    const [listing] = server.callsTo("GET", `${DIRECTORY}/admin/v1/listings`);
    expect(new Headers(listing?.init.headers).get("Authorization")).toBe("Bearer c2lnbmVk");
    expect(listing?.init.credentials).toBe("omit");
    // One assertion for both: the probe's.
    expect(server.callsTo("POST", ASSERTION)).toHaveLength(1);
  });

  it("keep nothing of the page before, not even an answer that comes late", async () => {
    const server = new FakeServer();
    signedIn(server);
    official(server);
    const keywords = `${DIRECTORY}/admin/v1/keywords`;
    server.answer("GET", keywords, 200, { v: 1, items: ["casino"] });
    server.answer("PUT", keywords, 200, { v: 1, items: ["casino", "poker"] });
    server.answer("GET", `${DIRECTORY}/admin/v1/rejected_servers`, 200, { v: 1, items: [] });
    let release = () => {};
    const held = new Promise<void>((resolve) => {
      release = resolve;
    });
    open("/admin/directory/keywords", server, async (url, init) => {
      const answer = await server.fetch(url, init);
      if (init.method === "PUT") {
        await held;
      }
      return answer;
    });
    await shows("casino");
    const field = () => root.querySelector<HTMLTextAreaElement>("form.add textarea");
    act(() => {
      const words = field() as HTMLTextAreaElement;
      words.value = "poker";
      words.dispatchEvent(new Event("input", { bubbles: true }));
    });
    act(() => root.querySelector<HTMLButtonElement>("form.add button")?.click());
    await vi.waitFor(() => expect(server.callsTo("PUT", keywords)).toHaveLength(1));

    act(() => root.querySelector<HTMLAnchorElement>("a[href='/admin/directory/servers']")?.click());
    expect(root.querySelector("main")?.textContent).not.toContain("casino");
    await shows(DIRECTORY_TEXT.empty);
    expect(field()?.value).toBe("");
    release();
    await new Promise((resolve) => setTimeout(resolve));
    expect(root.querySelector("main")?.textContent).toContain(DIRECTORY_TEXT.empty);
    expect(root.querySelector("main")?.textContent).not.toContain("casino");
    expect(root.querySelector("main")?.textContent).not.toContain(DIRECTORY_TEXT.saved);
  });

  it("are not there on other servers", async () => {
    const server = new FakeServer();
    signedIn(server);
    open("/admin/directory/keywords", server);
    await shows("ak 已登录");
    await asked(server);

    await shows(DIRECTORY_TEXT.noDirectory);
    expect(root.querySelector("nav section")).toBeNull();
    expect(server.calls.some((c) => c.url.startsWith("http"))).toBe(false);
  });

  it("are asked about again by themselves while nobody can say", async () => {
    vi.useFakeTimers({ toFake: ["Date", "setTimeout", "clearTimeout"] });
    const server = new FakeServer();
    signedIn(server);
    server.failNetwork("POST", ASSERTION);
    server.queue("POST", ASSERTION, { status: 502 }, { status: 429 });
    server.answer("GET", `${DIRECTORY}/admin/v1/keywords`, 200, { v: 1, items: ["casino"] });
    open("/admin/directory/keywords", server);
    await shows("ak 已登录");

    // Not taken for a server without the directory meanwhile.
    for (const [times, wait] of [5_000, 10_000, 20_000, 40_000, 60_000, 60_000].entries()) {
      expect(server.callsTo("POST", ASSERTION)).toHaveLength(times + 1);
      expect(root.textContent).toContain(DIRECTORY_TEXT.checking);
      // Waiting for the first text moved the clock a little too.
      await pass(wait - 500);
      expect(server.callsTo("POST", ASSERTION)).toHaveLength(times + 1);
      await pass(500);
    }
    official(server);
    await pass(60_000);
    await shows("casino");
    expect(root.querySelector("nav section")).not.toBeNull();
  });

  it("are asked about no more once nobody is signed in", async () => {
    vi.useFakeTimers({ toFake: ["Date", "setTimeout", "clearTimeout"] });
    const server = new FakeServer();
    signedIn(server);
    server.failNetwork("POST", ASSERTION);
    server.answer("DELETE", SESSION, 200, { v: 1 });
    open("/admin/", server);
    await shows("ak 已登录");
    await asked(server);
    const out = [...root.querySelectorAll("button")].find((b) => b.textContent === TEXT.logOut);
    act(() => out?.click());
    await shows(NOTICES.loggedOut);
    await pass(10 * 60_000);
    expect(server.callsTo("POST", ASSERTION)).toHaveLength(1);
  });

  it("lead back to the login notice when the session has ended", async () => {
    const server = new FakeServer();
    signedIn(server);
    server.answer("POST", ASSERTION, 401, { errcode: "USIR_ADMIN_SESSION_INVALID" });
    open("/admin/directory", server);

    await shows(NOTICES.sessionEnded);
  });
});
