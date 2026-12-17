// @vitest-environment node
// SPDX-License-Identifier: AGPL-3.0-only
// What npm run build writes: every page is one file whose policy lets in exactly its
// own inline style and script, and nothing on any page loads anything from anywhere.

import { createHash } from "node:crypto";
import { mkdtemp, readFile, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { buildSite } from "../tools/build.ts";
import { PAGES } from "../tools/pages.ts";
import { resolve } from "../tools/rules.ts";
import { type AppAssociation, wellKnownFiles } from "../tools/well-known.ts";

const NO_APP_YET: AppAssociation = {
  appId: "org.usir.app",
  androidCertSha256: [],
  appleTeamId: null,
};
const APP: AppAssociation = {
  appId: "org.usir.app",
  androidCertSha256: [Array(32).fill("AB").join(":"), Array(32).fill("0C").join(":")],
  appleTeamId: "ABCDE12345",
};

let dir: string;
let files: string[];
const pages = new Map<string, string>();

beforeAll(async () => {
  dir = await mkdtemp(join(tmpdir(), "usir-site-"));
  files = await buildSite(dir, NO_APP_YET);
  for (const page of PAGES) {
    pages.set(page.file, await readFile(join(dir, page.file), "utf8"));
  }
}, 60_000);

afterAll(async () => {
  await rm(dir, { recursive: true, force: true });
});

const sha256 = (text: string) =>
  `'sha256-${createHash("sha256").update(text, "utf8").digest("base64")}'`;
const decode = (text: string) =>
  text
    .replace(/&#39;/g, "'")
    .replace(/&quot;/g, '"')
    .replace(/&amp;/g, "&");

function policy(page: string): Map<string, string[]> {
  const match = /<meta http-equiv="Content-Security-Policy" content="([^"]*)">/.exec(page);
  expect(match).not.toBeNull();
  return new Map(
    decode(match?.[1] ?? "")
      .split(";")
      .map((d) => d.trim().split(/\s+/))
      .map(([name = "", ...values]) => [name, values]),
  );
}

function inline(page: string, tag: "style" | "script"): string[] {
  return [...page.matchAll(new RegExp(`<${tag}>([\\s\\S]*?)</${tag}>`, "g"))].map(
    (m) => m[1] ?? "",
  );
}

describe("the files", () => {
  it("are the pages, and no association files while the app has none", () => {
    expect(files).toEqual(PAGES.map((p) => p.file).sort());
    expect(files).toEqual([
      "404.html",
      "announcements.html",
      "appeals.html",
      "c.html",
      "download.html",
      "en/announcements.html",
      "en/appeals.html",
      "en/download.html",
      "en/index.html",
      "en/privacy.html",
      "en/rules.html",
      "en/self-host.html",
      "index.html",
      "oidc.html",
      "privacy.html",
      "rules.html",
      "self-host.html",
      "u.html",
    ]);
  });

  it("include the association files once the values are there", async () => {
    const other = await mkdtemp(join(tmpdir(), "usir-site-"));
    try {
      const built = await buildSite(other, APP);
      expect(built).toContain(".well-known/assetlinks.json");
      expect(built).toContain(".well-known/apple-app-site-association");
      for (const [file, content] of wellKnownFiles(APP)) {
        expect(await readFile(join(other, file), "utf8")).toBe(content);
      }
    } finally {
      await rm(other, { recursive: true, force: true });
    }
  }, 60_000);
});

describe.each(PAGES.map((p) => [p.file, p] as const))("%s", (file, page) => {
  const text = () => pages.get(file) ?? "";

  it("puts its policy first, before any style or script", () => {
    const head = text().slice(0, text().indexOf("<style>"));
    expect(text().startsWith("<!doctype html>\n")).toBe(true);
    expect(head).toMatch(
      /^<!doctype html>\n<html lang="[^"]+">\n<head>\n<meta charset="utf-8">\n<meta http-equiv="Content-Security-Policy"/,
    );
    expect(head).toContain('<meta name="referrer" content="no-referrer">');
  });

  it("lets in exactly its inline style and script", () => {
    const csp = policy(text());
    const styles = inline(text(), "style");
    const scripts = inline(text(), "script");
    expect(styles).toHaveLength(1);
    expect(csp.get("default-src")).toEqual(["'none'"]);
    expect(csp.get("style-src")).toEqual(styles.map(sha256));
    expect(csp.get("img-src")).toEqual(["data:"]);
    expect(csp.get("base-uri")).toEqual(["'none'"]);
    expect(csp.get("form-action")).toEqual(["'none'"]);
    expect(csp.get("require-trusted-types-for")).toEqual(["'script'"]);
    expect(csp.has("connect-src")).toBe(false);
    if (page.script === undefined) {
      expect(scripts).toEqual([]);
      expect(csp.has("script-src")).toBe(false);
    } else {
      expect(scripts).toHaveLength(1);
      expect(csp.get("script-src")).toEqual(scripts.map(sha256));
    }
    for (const values of csp.values()) {
      for (const value of values) {
        expect(value).not.toMatch(/unsafe|'self'|\*|https?:/);
      }
    }
  });

  it("loads nothing: no src, no external link, no frame, form, font or import", () => {
    const page_ = text();
    expect(page_).not.toMatch(/\ssrc=/i);
    expect(page_).not.toMatch(/<(?:iframe|object|embed|form|img|base|video|audio|source)\b/i);
    expect(page_).not.toMatch(/\son[a-z]+=/i);
    expect([...page_.matchAll(/<link\b[^>]*>/g)].map((m) => m[0])).toEqual([
      '<link rel="icon" href="data:,">',
    ]);
    for (const css of inline(page_, "style")) {
      expect(css).not.toMatch(/@import|url\(|@font-face/i);
    }
  });

  it("links only to pages that exist and to their sections", () => {
    const has = (f: string) => files.includes(f);
    for (const [, href = ""] of text().matchAll(/href="([^"]*)"/g)) {
      if (href === "data:,") {
        continue;
      }
      const [path = "", id] = href.split("#");
      const answer = path === "" ? { status: 200, file } : resolve(path, has);
      expect(path === "" || path.startsWith("/"), href).toBe(true);
      expect(answer.status, href).toBe(200);
      if (id !== undefined) {
        expect(pages.get(answer.file), href).toContain(` id="${id}"`);
      }
    }
  });

  if (page.script !== undefined) {
    it("has a script that cannot send or keep anything", () => {
      const [script = ""] = inline(text(), "script");
      expect(script).not.toMatch(
        /fetch|XMLHttpRequest|sendBeacon|WebSocket|EventSource|localStorage|sessionStorage|indexedDB|console\.|innerHTML|document\.write|eval\(|Function\(|import\(/,
      );
    });
  }
});

describe("the pages that work with the app", () => {
  it("are /u, /c and /oidc, the only pages with a script, kept out of search engines", () => {
    const withScript = PAGES.filter((p) => p.script !== undefined).map((p) => p.path);
    expect(withScript).toEqual(["/u", "/c", "/oidc"]);
    for (const page of PAGES) {
      const html = pages.get(page.file) ?? "";
      const noindex = html.includes('<meta name="robots" content="noindex">');
      const draft = html.includes('<p class="draft">');
      expect(noindex, page.file).toBe(
        page.script !== undefined || page.file === "404.html" || draft,
      );
    }
    expect(pages.get("u.html")).toContain('<body data-kind="u">');
    expect(pages.get("c.html")).toContain('<body data-kind="c">');
  });

  it("each answer at their path", () => {
    const has = (f: string) => files.includes(f);
    for (const page of PAGES.filter((p) => p.file !== "404.html")) {
      expect(resolve(page.path, has)).toMatchObject({ status: 200, file: page.file });
    }
  });
});
