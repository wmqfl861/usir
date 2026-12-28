// @vitest-environment node
// SPDX-License-Identifier: AGPL-3.0-only
// Which file answers which address, and the headers of every answer: the rules of
// tools/rules.ts, and tools/serve.ts and the ingress proxy of the official server
// following them.

import { readFileSync } from "node:fs";
import { mkdir, mkdtemp, rm, writeFile } from "node:fs/promises";
import type { AddressInfo } from "node:net";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { afterAll, beforeAll, describe, expect, it } from "vitest";
import {
  type Answer,
  HEADERS,
  HTML_TYPE,
  headersOf,
  JSON_TYPE,
  NOT_FOUND,
  PACKAGE_TYPE,
  PNG_TYPE,
  resolve,
} from "../tools/rules.ts";
import { createSiteServer } from "../tools/serve.ts";

const FILES = [
  "index.html",
  "u.html",
  "c.html",
  "oidc.html",
  "download.html",
  "delete-account.html",
  "404.html",
  "en/index.html",
  "en/download.html",
  "en/delete-account.html",
  ".well-known/assetlinks.json",
  ".well-known/apple-app-site-association",
  "android/release.json",
  "android/usir-1.2.0.apk",
  "preview.png",
];
const has = (file: string) => FILES.includes(file);

const NOTHING_THERE = [
  "/android",
  "/android/",
  "/android/release",
  "/android/usir-1.1.0.apk",
  "/android/../android/usir-1.2.0.apk",
  "/android/usir-..apk",
  "/en/android/release.json",
  "/preview",
  "/preview.jpg",
  "/en/preview.png",
  "/u/",
  "/u.html",
  "/U",
  "/index",
  "/index.html",
  "/404",
  "/en/index",
  "/en/404",
  "/en/u",
  "/%75",
  "/../u",
  "/u/../c",
  "//u",
  "/.well-known/",
  "/.well-known/other.json",
  "/nothing",
];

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

  it("serves the version list as JSON and the package as one", () => {
    expect(resolve("/android/release.json", has)).toEqual({
      status: 200,
      file: "android/release.json",
      type: JSON_TYPE,
    });
    expect(resolve("/android/usir-1.2.0.apk", has)).toEqual({
      status: 200,
      file: "android/usir-1.2.0.apk",
      type: PACKAGE_TYPE,
    });
  });

  it("serves the picture of the previews as one", () => {
    const answer = { status: 200, file: "preview.png", type: PNG_TYPE };
    expect(resolve("/preview.png", has)).toEqual(answer);
  });

  it.each(NOTHING_THERE)("%s is not found", (path) => {
    expect(resolve(path, has)).toEqual(NOT_FOUND);
  });

  it("does not serve association files that were not built", () => {
    expect(resolve("/.well-known/assetlinks.json", (f) => f === "404.html")).toEqual(NOT_FOUND);
  });
});

describe("headersOf", () => {
  it.each(FILES.filter((f) => !/oidc|delete-account/.test(f)))("%s: the common headers", (file) => {
    expect(headersOf({ status: 200, file, type: HTML_TYPE })).toEqual(HEADERS);
  });

  it("after a visit only HTTPS will do, for a year, on this name and none below it", () => {
    expect(HEADERS["Strict-Transport-Security"]).toBe(`max-age=${365 * 24 * 60 * 60}`);
  });

  it("a browser and the app ask each time whether there is something new", () => {
    expect(HEADERS["Cache-Control"]).toBe("no-cache");
  });

  it.each(["/oidc", "/delete-account", "/en/delete-account"])(
    "%s: no copy is kept of a page that holds something of the reader's own",
    (path) => {
      const headers = headersOf(resolve(path, has));
      expect(headers["Cache-Control"]).toBe("no-store");
      expect(headers["Referrer-Policy"]).toBe("no-referrer");
      expect(headers["X-Content-Type-Options"]).toBe("nosniff");
      expect(headers["Cross-Origin-Opener-Policy"]).toBe("same-origin");
      expect(headers["Content-Security-Policy"]).toContain("frame-ancestors 'none'");
    },
  );

  it("the callback page's policy lets in what is written in the page, and nothing else", () => {
    const policy = headersOf(resolve("/oidc", has))["Content-Security-Policy"] ?? "";
    expect(policy.split("; ").sort()).toEqual([
      "base-uri 'none'",
      "default-src 'none'",
      "form-action 'none'",
      "frame-ancestors 'none'",
      "img-src data:",
      "script-src 'unsafe-inline'",
      "style-src 'unsafe-inline'",
    ]);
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

  function expectHeaders(
    response: Response,
    headers: Readonly<Record<string, string>> = HEADERS,
  ): void {
    for (const [name, value] of Object.entries(headers)) {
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

  it.each(["/oidc", "/delete-account", "/en/delete-account"])(
    "answers %s with its own headers",
    async (path) => {
      const response = await fetch(`${base}${path}`);
      expect(response.status).toBe(200);
      expectHeaders(response, headersOf(resolve(path, has)));
    },
  );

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

// What Caddy makes of the file is seen for real in tests/e2e/wp1/two_servers.sh. Here the
// file is read, and what it says is compared with tools/rules.ts.
describe("the ingress proxy (server/deploy/ingress/website.caddy)", () => {
  const caddy = readFileSync(
    join(import.meta.dirname, "../../../server/deploy/ingress/website.caddy"),
    "utf8",
  );
  const words = (line: string) =>
    [...line.matchAll(/"([^"]*)"|(\S+)/g)].map((m) => m[1] ?? m[2] ?? "");

  /** The lines of the block that starts with `opening`. */
  function block(opening: string): string[] {
    const start = caddy.indexOf(`${opening} {\n`);
    expect(start).toBeGreaterThan(0);
    const lines = caddy.slice(start).split("\n").slice(1);
    return lines.slice(
      0,
      lines.findIndex((line) => line.trim() === "}"),
    );
  }

  const table = block("map {uri} {website_file} {website_type}").map(words);

  /** As Caddy reads the table: the first line that fits, then whether the file is there. */
  function answer(uri: string): Answer {
    for (const [pattern = "", file = "", type = ""] of table) {
      const match = pattern === "default" ? [] : new RegExp(pattern.slice(1)).exec(uri);
      if (match !== null) {
        const name = file.replace(/\$\{1\}/, match[1] ?? "");
        return has(name) ? { status: 200, file: name, type } : NOT_FOUND;
      }
    }
    return NOT_FOUND;
  }

  const addresses = FILES.map((file) => `/${file.replace(/\.html$/, "")}`);

  it.each(["/", "/en", "/en/", ...addresses, ...NOTHING_THERE])("answers %s the same", (path) => {
    expect(answer(path)).toEqual(resolve(path, has));
    expect(answer(`${path}?x=/u`)).toEqual(resolve(path, has));
  });

  it("sends the same headers", () => {
    const common = Object.fromEntries(block("\t\theader").map(words));
    expect(common).toEqual(HEADERS);
    // The names of the pages that have others, and those headers.
    const pages = new Map(
      [...caddy.matchAll(/@(\w+) vars \{website_file\} (.+)$/gm)].map((m) => [
        m[1],
        words(m[2] ?? ""),
      ]),
    );
    const others = [...caddy.matchAll(/header @(\w+) (.+)$/gm)].filter((m) => pages.has(m[1]));
    for (const file of FILES) {
      const headers = { ...common };
      for (const [, name, header] of others) {
        const [key = "", value = ""] = words(header ?? "");
        if (pages.get(name)?.includes(file)) {
          headers[key] = value;
        }
      }
      expect(headers).toEqual(headersOf({ status: 200, file, type: HTML_TYPE }));
    }
  });
});
