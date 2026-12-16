// SPDX-License-Identifier: AGPL-3.0-only
import { render } from "preact";
import { act } from "preact/test-utils";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { AdminApi, type Fetch } from "../src/api.ts";
import { App } from "../src/app.tsx";
import { NOTICES, TEXT } from "../src/strings.ts";
import { FakeServer } from "./fake.ts";

const SESSION = "/_usir/admin/v1/session";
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
  render(<App api={new AdminApi(fetch)} window={window} />, root);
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
    expect(window.location.pathname).toBe("/admin/accounts");
    expect(window.location.hash).toBe("");
    expect(hashes).toEqual(["", ""]);
    expect(server.calls.map((c) => `${c.method} ${c.url}`)).toEqual([
      `POST ${SESSION}`,
      `GET ${SESSION}`,
    ]);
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
