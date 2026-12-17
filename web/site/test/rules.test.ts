// @vitest-environment node
// SPDX-License-Identifier: AGPL-3.0-only
// Which file answers which address, and the headers of every answer: the rules of
// tools/rules.ts, and tools/serve.ts following them.

import { mkdir, mkdtemp, rm, writeFile } from "node:fs/promises";
import type { AddressInfo } from "node:net";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { HEADERS, HTML_TYPE, JSON_TYPE, NOT_FOUND, resolve } from "../tools/rules.ts";
import { createSiteServer } from "../tools/serve.ts";

const FILES = [
  "index.html",
  "u.html",
  "c.html",
  "oidc.html",
  "download.html",
  "404.html",
  "en/index.html",
  "en/download.html",
  ".well-known/assetlinks.json",
  ".well-known/apple-app-site-association",
];
const has = (file: string) => FILES.includes(file);

describe("resolve", () => {
  it.each([
    ["/", "index.html"],
    ["/u", "u.html"],
    ["/c", "c.html"],
    ["/oidc", "oidc.html"],
    ["/download", "download.html"],
    ["/en", "en/index.html"],
    ["/en/", "en/index.html"],
    ["/en/download", "en/download.html"],
  ])("%s is %s", (path, file) => {
    expect(resolve(path, has)).toEqual({ status: 200, file, type: HTML_TYPE });
  });

  it("serves the association files as JSON", () => {
    for (const file of [".well-known/assetlinks.json", ".well-known/apple-app-site-association"]) {
      expect(resolve(`/${file}`, has)).toEqual({ status: 200, file, type: JSON_TYPE });
    }
  });

  it.each([
    "/u/",
    "/u.html",
    "/U",
    "/index",
    "/index.html",
    "/404",
    "/en/index",
    "/en/u",
    "/%75",
    "/../u",
    "/u/../c",
    "//u",
    "/.well-known/",
    "/.well-known/other.json",
    "/nothing",
  ])("%s is not found", (path) => {
    expect(resolve(path, has)).toEqual(NOT_FOUND);
  });

  it("does not serve association files that were not built", () => {
    expect(resolve("/.well-known/assetlinks.json", (f) => f === "404.html")).toEqual(NOT_FOUND);
  });
});

describe("serve", () => {
  let root: string;
  let base: string;
  let close: () => Promise<void>;

  beforeAll(async () => {
    root = await mkdtemp(join(tmpdir(), "usir-serve-"));
    for (const file of FILES) {
      await mkdir(dirname(join(root, file)), { recursive: true });
      await writeFile(join(root, file), `content of ${file}`);
    }
    const server = createSiteServer(root);
    await new Promise<void>((done) => server.listen(0, "127.0.0.1", done));
    base = `http://127.0.0.1:${(server.address() as AddressInfo).port}`;
    close = () => new Promise((done) => server.close(() => done()));
  });

  afterAll(async () => {
    await close();
    await rm(root, { recursive: true, force: true });
  });

  function expectHeaders(response: Response): void {
    for (const [name, value] of Object.entries(HEADERS)) {
      expect(response.headers.get(name)).toBe(value);
    }
    expect(response.headers.has("set-cookie")).toBe(false);
  }

  it("answers a page with its file and the headers, without redirecting", async () => {
    const response = await fetch(`${base}/u`, { redirect: "manual" });
    expect(response.status).toBe(200);
    expect(response.headers.get("content-type")).toBe(HTML_TYPE);
    expectHeaders(response);
    expect(await response.text()).toBe("content of u.html");
  });

  it("answers what it does not have with the 404 page", async () => {
    const response = await fetch(`${base}/u/`, { redirect: "manual" });
    expect(response.status).toBe(404);
    expectHeaders(response);
    expect(await response.text()).toBe("content of 404.html");
  });

  it("ignores the query", async () => {
    const response = await fetch(`${base}/c?x=1`);
    expect(await response.text()).toBe("content of c.html");
  });

  it("answers HEAD without a body and refuses other methods", async () => {
    const head = await fetch(`${base}/oidc`, { method: "HEAD" });
    expect(head.status).toBe(200);
    expect(head.headers.get("content-length")).toBe(String("content of oidc.html".length));
    expect(await head.text()).toBe("");
    const post = await fetch(`${base}/oidc`, { method: "POST", body: "x" });
    expect(post.status).toBe(405);
    expect(post.headers.get("allow")).toBe("GET, HEAD");
    expectHeaders(post);
  });

  it("serves the association files as JSON", async () => {
    const response = await fetch(`${base}/.well-known/apple-app-site-association`);
    expect(response.headers.get("content-type")).toBe(JSON_TYPE);
    expectHeaders(response);
  });
});
