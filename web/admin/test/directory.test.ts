// SPDX-License-Identifier: AGPL-3.0-only
// DirectoryApi: assertions from the module, calls to the directory with them.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { AdminApi, ApiError } from "../src/api.ts";
import { DirectoryApi, DirectoryError, RENEW_BEFORE_MS } from "../src/directory.ts";
import { FakeServer } from "./fake.ts";

const ASSERTION = "/_usir/admin/v1/directory_assertion";
const DIRECTORY = "http://127.0.0.1:8092";
const LISTINGS = `${DIRECTORY}/admin/v1/listings`;
const NOW = 1_800_000_000_000;

function signs(server: FakeServer, token: string, expiresTs: number, url = DIRECTORY): void {
  server.queue("POST", ASSERTION, {
    status: 200,
    body: { v: 1, assertion: token, expires_ts: expiresTs, directory_url: url },
  });
}

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date"], now: NOW });
});

afterEach(() => {
  vi.useRealTimers();
});

function setup() {
  const server = new FakeServer();
  const directory = new DirectoryApi(new AdminApi(server.fetch), server.fetch);
  return { server, directory };
}

async function failure(promise: Promise<unknown>): Promise<unknown> {
  try {
    await promise;
  } catch (error) {
    return error;
  }
  throw new Error("expected a failure");
}

describe("DirectoryApi", () => {
  it("calls the directory with the module's assertion, and without cookies or referrer", async () => {
    const { server, directory } = setup();
    signs(server, "tok-A_1", NOW + 5 * 60_000);
    server.answer("GET", LISTINGS, 200, { v: 1, items: [] });
    server.answer("PATCH", `${DIRECTORY}/admin/v1/listings/a.example/!x`, 200, { v: 1 });

    expect(await directory.available()).toBe(true);
    expect(await directory.call("GET", "/listings")).toEqual({ v: 1, items: [] });
    await directory.call("PATCH", "/listings/a.example/!x", { v: 1, listed: false });

    const [ask] = server.callsTo("POST", ASSERTION);
    expect(ask?.body).toEqual({ v: 1 });
    expect(ask?.init.credentials).toBe("same-origin");
    const [get] = server.callsTo("GET", LISTINGS);
    const headers = new Headers(get?.init.headers);
    expect(headers.get("Authorization")).toBe("Bearer tok-A_1");
    expect(headers.get("Content-Type")).toBeNull();
    expect(get?.init).toMatchObject({
      mode: "cors",
      credentials: "omit",
      cache: "no-store",
      redirect: "error",
      referrerPolicy: "no-referrer",
    });
    expect(get?.init.body).toBeUndefined();
    const patch = server.calls.at(-1);
    expect(new Headers(patch?.init.headers).get("Content-Type")).toBe("application/json");
    expect(patch?.body).toEqual({ v: 1, listed: false });
    expect(server.callsTo("POST", ASSERTION)).toHaveLength(1);
  });

  it("keeps the assertion until a minute before it expires", async () => {
    const { server, directory } = setup();
    signs(server, "first", NOW + 5 * 60_000);
    signs(server, "second", NOW + 10 * 60_000);
    server.answer("GET", LISTINGS, 200, { v: 1, items: [] });

    await directory.call("GET", "/listings");
    vi.setSystemTime(NOW + 5 * 60_000 - RENEW_BEFORE_MS - 1);
    await directory.call("GET", "/listings");
    vi.setSystemTime(NOW + 5 * 60_000 - RENEW_BEFORE_MS);
    await directory.call("GET", "/listings");

    const tokens = server
      .callsTo("GET", LISTINGS)
      .map((c) => new Headers(c.init.headers).get("Authorization"));
    expect(tokens).toEqual(["Bearer first", "Bearer first", "Bearer second"]);
  });

  it("keeps it as long on a computer whose clock is wrong", async () => {
    for (const ahead of [60 * 60_000, -60 * 60_000]) {
      const { server, directory } = setup();
      server.now = () => Date.now() - ahead;
      signs(server, "first", server.now() + 5 * 60_000);
      signs(server, "second", server.now() + 10 * 60_000);
      server.answer("GET", LISTINGS, 200, { v: 1, items: [] });
      const asked = () => server.callsTo("POST", ASSERTION).length;

      const start = Date.now();
      await directory.call("GET", "/listings");
      vi.setSystemTime(start + 4 * 60_000 - 2_000);
      await directory.call("GET", "/listings");
      expect(asked()).toBe(1);
      vi.setSystemTime(start + 4 * 60_000 + 2_000);
      await directory.call("GET", "/listings");
      expect(asked()).toBe(2);
    }
  });

  it("asks once for a new assertion when the directory refuses one", async () => {
    const { server, directory } = setup();
    signs(server, "old", NOW + 5 * 60_000);
    signs(server, "new", NOW + 5 * 60_000);
    server.queue("GET", LISTINGS, {
      status: 401,
      body: { errcode: "USIR_DIRECTORY_ASSERTION_INVALID" },
    });
    server.answer("GET", LISTINGS, 200, { v: 1, items: ["ok"] });

    expect(await directory.call("GET", "/listings")).toEqual({ v: 1, items: ["ok"] });
    expect(server.callsTo("POST", ASSERTION)).toHaveLength(2);

    // Refused again with the new one: the directory does not trust this server.
    server.queue(
      "GET",
      LISTINGS,
      { status: 401, body: { errcode: "USIR_DIRECTORY_ASSERTION_INVALID" } },
      { status: 401, body: { errcode: "USIR_DIRECTORY_ASSERTION_INVALID" } },
    );
    signs(server, "newer", NOW + 5 * 60_000);
    const error = await failure(directory.call("GET", "/listings"));
    expect(error).toBeInstanceOf(DirectoryError);
    expect(error).toMatchObject({ status: 401, errcode: "USIR_DIRECTORY_ASSERTION_INVALID" });
    expect((error as DirectoryError).needsLogin).toBe(false);
    expect(server.callsTo("GET", LISTINGS)).toHaveLength(4);
  });

  it("has no directory where the module signs nothing", async () => {
    const { server, directory } = setup();
    expect(await directory.available()).toBe(false);
    expect(await directory.available()).toBe(false);
    const error = await failure(directory.call("GET", "/listings"));
    expect(error).toBeInstanceOf(DirectoryError);
    expect((error as DirectoryError).noDirectory).toBe(true);
    expect(server.calls).toHaveLength(1);
    expect(server.calls.some((c) => c.url.startsWith("http"))).toBe(false);
  });

  it("passes on the end of the backend session, which needs a new login link", async () => {
    const { server, directory } = setup();
    server.answer("POST", ASSERTION, 401, { errcode: "USIR_ADMIN_SESSION_INVALID" });
    const error = await failure(directory.available());
    expect(error).toBeInstanceOf(ApiError);
    expect(error).not.toBeInstanceOf(DirectoryError);
    expect((error as ApiError).needsLogin).toBe(true);
  });

  it("refuses an answer that does not look like the contract's", async () => {
    for (const body of [
      { v: 1, assertion: "a b", expires_ts: NOW, directory_url: DIRECTORY },
      { v: 1, assertion: "ok", expires_ts: "soon", directory_url: DIRECTORY },
      { v: 1, assertion: "ok", expires_ts: NOW, directory_url: `${DIRECTORY}/?x=1` },
      { v: 1, assertion: "ok", expires_ts: NOW, directory_url: "javascript:alert(1)" },
      { v: 1, assertion: "ok", expires_ts: NOW },
    ]) {
      const { server, directory } = setup();
      server.answer("POST", ASSERTION, 200, body);
      expect(await failure(directory.call("GET", "/listings"))).toMatchObject({ status: 502 });
      expect(server.calls.some((c) => c.url.startsWith("http"))).toBe(false);
    }
  });

  it("shares one request for an assertion between calls made at once", async () => {
    const { server, directory } = setup();
    signs(server, "shared", NOW + 5 * 60_000);
    server.answer("GET", LISTINGS, 200, { v: 1, items: [] });
    await Promise.all([directory.call("GET", "/listings"), directory.call("GET", "/listings")]);
    expect(server.callsTo("POST", ASSERTION)).toHaveLength(1);
  });

  it("tells the directory's errors and an unreachable directory apart", async () => {
    const { server, directory } = setup();
    signs(server, "tok", NOW + 5 * 60_000);
    const patch = `${DIRECTORY}/admin/v1/listings/a.example/!x`;
    server.answer("PATCH", patch, 404, { errcode: "USIR_DIRECTORY_NOT_LISTED", error: "x" });
    server.failNetwork("GET", LISTINGS);

    const missing = await failure(directory.call("PATCH", "/listings/a.example/!x", { v: 1 }));
    expect(missing).toMatchObject({ status: 404, errcode: "USIR_DIRECTORY_NOT_LISTED" });
    expect((missing as DirectoryError).noDirectory).toBe(false);
    expect((missing as DirectoryError).params).toEqual({});
    expect(await failure(directory.call("GET", "/listings"))).toMatchObject({
      status: 0,
      errcode: "NETWORK",
    });
  });

  it("forgets the assertion when told to", async () => {
    const { server, directory } = setup();
    signs(server, "one", NOW + 5 * 60_000);
    signs(server, "two", NOW + 5 * 60_000);
    server.answer("GET", LISTINGS, 200, { v: 1, items: [] });
    await directory.call("GET", "/listings");
    directory.forget();
    await directory.call("GET", "/listings");
    expect(server.callsTo("POST", ASSERTION)).toHaveLength(2);
  });
});
