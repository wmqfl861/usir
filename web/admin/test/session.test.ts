// SPDX-License-Identifier: AGPL-3.0-only
import { describe, expect, it, vi } from "vitest";
import { AdminApi } from "../src/api.ts";
import { currentSession, logIn, logOut, takeLinkToken } from "../src/session.ts";
import { FakeServer } from "./fake.ts";

function address(url: string): { location: Location; history: History } {
  const parsed = new URL(url);
  const location = {
    hash: parsed.hash,
    pathname: parsed.pathname,
    search: parsed.search,
  } as Location;
  const history = { replaceState: vi.fn() } as unknown as History;
  return { location, history };
}

describe("takeLinkToken", () => {
  it("takes the token and removes it from the address bar and the history", () => {
    const { location, history } = address("https://hs1.usir.test/admin/?x=1#link=AbC-_9");
    expect(takeLinkToken(location, history)).toBe("AbC-_9");
    expect(history.replaceState).toHaveBeenCalledWith(null, "", "/admin/?x=1");
  });

  it("removes a malformed token too, and reports it as empty", () => {
    const { location, history } = address("https://hs1.usir.test/admin/#link=not%20a%20token");
    expect(takeLinkToken(location, history)).toBe("");
    expect(history.replaceState).toHaveBeenCalledOnce();
  });

  it("refuses a token longer than the contract allows", () => {
    const { location, history } = address(`https://hs1.usir.test/admin/#link=${"a".repeat(513)}`);
    expect(takeLinkToken(location, history)).toBe("");
  });

  it("leaves an address without a link alone", () => {
    const { location, history } = address("https://hs1.usir.test/admin/accounts#top");
    expect(takeLinkToken(location, history)).toBeNull();
    expect(history.replaceState).not.toHaveBeenCalled();
  });
});

describe("the session", () => {
  it("exchanges the token with the contract's body", async () => {
    const server = new FakeServer();
    server.answer("POST", "/_usir/admin/v1/session", 200, { v: 1, expires_ts: 5 });
    await logIn(new AdminApi(server.fetch), "tok");
    expect(server.calls[0]?.body).toEqual({ v: 1, link_token: "tok" });
  });

  it("reads who is logged in, and null without a session", async () => {
    const server = new FakeServer();
    server.answer("GET", "/_usir/admin/v1/session", 200, { v: 1, actor: "ak", expires_ts: 7 });
    expect(await currentSession(new AdminApi(server.fetch))).toEqual({ actor: "ak", expiresTs: 7 });
    server.answer("GET", "/_usir/admin/v1/session", 401, {
      errcode: "USIR_ADMIN_SESSION_REQUIRED",
    });
    expect(await currentSession(new AdminApi(server.fetch))).toBeNull();
  });

  it("logging out of an ended session is not an error", async () => {
    const server = new FakeServer();
    server.answer("DELETE", "/_usir/admin/v1/session", 401, {
      errcode: "USIR_ADMIN_SESSION_INVALID",
    });
    await expect(logOut(new AdminApi(server.fetch))).resolves.toBeUndefined();
  });
});
