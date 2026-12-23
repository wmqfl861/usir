// SPDX-License-Identifier: AGPL-3.0-only
import { describe, expect, it } from "vitest";
import { AdminApi, ApiError, segment } from "../src/api.ts";
import { FakeServer } from "./fake.ts";

describe("AdminApi", () => {
  it("reads with the session cookie and without a body", async () => {
    const server = new FakeServer();
    server.answer("GET", "/_usir/admin/v1/session", 200, { v: 1, actor: "ak", expires_ts: 1 });
    const body = await new AdminApi(server.fetch).call("GET", "/session");
    expect(body).toEqual({ v: 1, actor: "ak", expires_ts: 1 });
    const [call] = server.calls;
    expect(call?.init.credentials).toBe("same-origin");
    expect(call?.init.body).toBeUndefined();
    expect(call?.init.headers).not.toHaveProperty("Content-Type");
  });

  it("writes JSON, with a body of {v: 1} when none is given", async () => {
    const server = new FakeServer();
    server.answer("PUT", "/_usir/admin/v1/blocked_servers/spam.example", 200, { v: 1 });
    await new AdminApi(server.fetch).call("PUT", "/blocked_servers/spam.example");
    const [call] = server.calls;
    expect(call?.init.headers).toHaveProperty("Content-Type", "application/json");
    expect(call?.body).toEqual({ v: 1 });
  });

  it("deletes without a body, as the module allows", async () => {
    const server = new FakeServer();
    server.answer("DELETE", "/_usir/admin/v1/session", 200, { v: 1 });
    await new AdminApi(server.fetch).call("DELETE", "/session");
    expect(server.calls[0]?.init.body).toBeUndefined();
  });

  it("turns errors into ApiError with the code and its parameters", async () => {
    const server = new FakeServer();
    server.answer("POST", "/_usir/admin/v1/accounts/x/deactivation", 409, {
      errcode: "USIR_GOVERNANCE_APPEAL_PERIOD",
      error: "for developers only",
      appeal_until_ts: 42,
    });
    const error = await new AdminApi(server.fetch)
      .call("POST", "/accounts/x/deactivation", { v: 1 })
      .catch((e: unknown) => e);
    expect(error).toBeInstanceOf(ApiError);
    expect(error).toMatchObject({
      status: 409,
      errcode: "USIR_GOVERNANCE_APPEAL_PERIOD",
      params: { appeal_until_ts: 42 },
    });
    expect((error as ApiError).params).not.toHaveProperty("error");
  });

  it("reports a network failure as status 0", async () => {
    const server = new FakeServer();
    server.failNetwork("GET", "/_usir/admin/v1/session");
    const error = await new AdminApi(server.fetch).call("GET", "/session").catch((e) => e);
    expect(error).toMatchObject({ status: 0, errcode: "NETWORK" });
  });

  it("gives the bytes of a file, whatever they are, with a request that can be ended", async () => {
    const server = new FakeServer();
    const stored = Uint8Array.of(0, 255, 123, 125, 10);
    server.answer("POST", "/_usir/admin/v1/media/hs1.usir.test/a/view", 200, stored);
    const { signal } = new AbortController();
    const api = new AdminApi(server.fetch);
    expect(await api.file("/media/hs1.usir.test/a/view", { v: 1 }, signal)).toEqual({
      bytes: stored,
      keptFor: null,
    });
    const [call] = server.calls;
    expect(call?.body).toEqual({ v: 1 });
    expect(call?.init).toMatchObject({
      credentials: "same-origin",
      cache: "no-store",
      redirect: "error",
      headers: { Accept: "*/*", "Content-Type": "application/json" },
    });
    expect(call?.init.signal).toBe(signal);
  });

  it("says for which report the module kept a file", async () => {
    const server = new FakeServer();
    const headers = { "usir-kept-for-report": "r_7Kq2VxZ1aB3cD4eF5gH6jw" };
    server.answer(
      "POST",
      "/_usir/admin/v1/media/hs1.usir.test/a/view",
      200,
      Uint8Array.of(1),
      headers,
    );
    const file = await new AdminApi(server.fetch).file(
      "/media/hs1.usir.test/a/view",
      { v: 1 },
      new AbortController().signal,
    );
    expect(file).toEqual({ bytes: Uint8Array.of(1), keptFor: "r_7Kq2VxZ1aB3cD4eF5gH6jw" });
  });

  it("turns an error in place of a file into ApiError too", async () => {
    const server = new FakeServer();
    server.answer("POST", "/_usir/admin/v1/media/hs1.usir.test/a/view", 404, {
      errcode: "USIR_GOVERNANCE_MEDIA_NOT_HELD",
    });
    const error = await new AdminApi(server.fetch)
      .file("/media/hs1.usir.test/a/view", { v: 1 }, new AbortController().signal)
      .catch((e: unknown) => e);
    expect(error).toBeInstanceOf(ApiError);
    expect(error).toMatchObject({ status: 404, errcode: "USIR_GOVERNANCE_MEDIA_NOT_HELD" });
  });

  it("does not trust a body that is not a JSON object", async () => {
    const server = new FakeServer();
    server.answer("GET", "/_usir/admin/v1/session", 502, ["not", "an", "object"]);
    const error = await new AdminApi(server.fetch).call("GET", "/session").catch((e) => e);
    expect(error).toMatchObject({ status: 502, errcode: "M_UNKNOWN", params: {} });
  });

  it("encodes path segments", () => {
    expect(segment("@u:hs1.usir.test")).toBe("%40u%3Ahs1.usir.test");
    expect(segment("!room/x")).toBe("!room%2Fx");
  });
});
