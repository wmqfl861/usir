// SPDX-License-Identifier: AGPL-3.0-only
import { render } from "preact";
import { act } from "preact/test-utils";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { AdminApi, type Fetch } from "../src/api.ts";
import { App } from "../src/app.tsx";
import { DirectoryApi } from "../src/directory.ts";
import { DIRECTORY_TEXT, NOTICES, TEXT } from "../src/strings.ts";
import { FakeServer } from "./fake.ts";

const SESSION = "/_usir/admin/v1/session";
const ASSERTION = "/_usir/admin/v1/directory_assertion";
const DIRECTORY = "https://directory.usir.test";
const HOUR = 3_600_000;

let root: HTMLElement;

beforeEach(() => {
  root = document.createElement("div");
  document.body.append(root);
});

afterEach(() => {
  render(null, root);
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
    await vi.waitFor(() => expect(server.calls).toHaveLength(4));
    expect(hashes).toEqual(["", "", "", ""]);
    const calls = server.calls.map((c) => `${c.method} ${c.url}`);
    expect(calls.slice(0, 2)).toEqual([`POST ${SESSION}`, `GET ${SESSION}`]);
    // Then, in either order, the directory question and the accounts page's list.
    expect(calls.slice(2).sort()).toEqual(
      [`POST ${ASSERTION}`, "GET /_usir/admin/v1/accounts?state=suspended"].sort(),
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
    expect(pushState).toHaveBeenCalledWith(null, "", "/admin/servers");
    expect(window.location.pathname).toBe("/admin/servers");
    expect(root.querySelector("a[href='/admin/servers']")?.getAttribute("aria-current")).toBe(
      "page",
    );

    window.history.replaceState(null, "", "/admin/");
    window.dispatchEvent(new window.Event("popstate"));
    await vi.waitFor(() => expect(root.querySelector("h2")?.textContent).toBe("概况"));
    pushState.mockRestore();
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

    root.querySelector<HTMLButtonElement>("header button")?.click();

    await shows(NOTICES.loggedOut);
    expect(server.calls.at(-1)?.method).toBe("DELETE");
    expect(server.calls.at(-1)?.init.body).toBeUndefined();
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

  it("lead back to the login notice when the session has ended", async () => {
    const server = new FakeServer();
    signedIn(server);
    server.answer("POST", ASSERTION, 401, { errcode: "USIR_ADMIN_SESSION_INVALID" });
    open("/admin/directory", server);

    await shows(NOTICES.sessionEnded);
  });
});
