// @vitest-environment node
// SPDX-License-Identifier: AGPL-3.0-only
// What npm run build writes: every page is one file whose policy lets in exactly its
// own inline style and script, and nothing on any page loads anything from anywhere.
// The account deletion page alone may connect, and only to the server's client API.

import { createHash } from "node:crypto";
import { mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { OFFICIAL_SERVER_NAME, WEBSITE_DOMAIN } from "../../shared/constants.ts";
import { buildSite, loadIcon } from "../tools/build.ts";
import { DEFAULT_CONFIG, type Downloads, type SiteConfig } from "../tools/config.ts";
import { drawing, drawingFile, ICON_FILE } from "../tools/drawings.ts";
import {
  HOME_DRAWINGS,
  HOME_LOOK,
  HOME_PAGE,
  LANGUAGES,
  readText,
  SOURCE,
  sitePages,
} from "../tools/pages.ts";
import { readPicture } from "../tools/pictures.ts";
import { PREVIEW_FILE, resolve } from "../tools/rules.ts";
import { type AppAssociation, wellKnownFiles } from "../tools/well-known.ts";
import { FILLED, MAIL } from "./filled.ts";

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

const PAGES = sitePages(DEFAULT_CONFIG);
const API = `https://${OFFICIAL_SERVER_NAME}`;

let dir: string;
let files: string[];
const pages = new Map<string, string>();
/** Of every page, and in it: the browser asks for nothing but the page. */
const icon = loadIcon();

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
  it("are the pages and one picture, and no association files while the app has none", () => {
    expect(files).toEqual([...PAGES.map((p) => p.file), PREVIEW_FILE].sort());
    expect(files).toEqual([
      "404.html",
      "announcements.html",
      "appeals.html",
      "c.html",
      "child-safety.html",
      "delete-account.html",
      "download.html",
      "en/announcements.html",
      "en/appeals.html",
      "en/child-safety.html",
      "en/delete-account.html",
      "en/download.html",
      "en/help.html",
      "en/index.html",
      "en/privacy.html",
      "en/rules.html",
      "en/self-host.html",
      "help.html",
      "index.html",
      "oidc.html",
      "preview.png",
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
    if (page.script === "delete-account") {
      expect(page.connect).toBe(API);
      expect(csp.get("connect-src")).toEqual([page.connect]);
    } else {
      expect(page.connect).toBeUndefined();
      expect(csp.has("connect-src")).toBe(false);
    }
    if (page.script === undefined) {
      expect(scripts).toEqual([]);
      expect(csp.has("script-src")).toBe(false);
    } else {
      expect(scripts).toHaveLength(1);
      expect(csp.get("script-src")).toEqual(scripts.map(sha256));
    }
    for (const [name, values] of csp) {
      for (const value of name === "connect-src" ? [] : values) {
        expect(value).not.toMatch(/unsafe|'self'|\*|https?:/);
      }
    }
  });

  it("loads nothing: no external picture or link, no frame, form, font or import", () => {
    // The pages of the app are in the home page itself.
    const page_ = text().replaceAll(
      /<img src="data:image\/webp;base64,[A-Za-z0-9+/]+=*" width="\d+" height="\d+" alt="[^"]+">/g,
      "",
    );
    expect(page_ !== text()).toBe(file.endsWith("index.html"));
    expect(page_).not.toMatch(/\ssrc(?:set)?=/i);
    expect(page_).not.toMatch(/<(?:iframe|object|embed|form|img|base|video|audio|source)\b/i);
    expect(page_).not.toMatch(/\son[a-z]+=/i);
    expect([...page_.matchAll(/<link\b[^>]*>/g)].map((m) => m[0])).toEqual([
      `<link rel="icon" href="${icon}">`,
    ]);
    for (const css of inline(page_, "style")) {
      expect(css).not.toMatch(/@import|url\(|@font-face/i);
    }
  });

  it("links only to pages that exist, to their sections and to the source code", () => {
    const has = (f: string) => files.includes(f);
    for (const [, href = ""] of text().matchAll(/href="([^"]*)"/g)) {
      if (href === icon || href === SOURCE) {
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
    const sends = page.script === "delete-account";
    it(
      sends
        ? "has a script that can only fetch, and keeps nothing"
        : "has a script that cannot send or keep anything",
      () => {
        const [script = ""] = inline(text(), "script");
        expect(script).not.toMatch(
          /XMLHttpRequest|sendBeacon|WebSocket|EventSource|localStorage|sessionStorage|indexedDB|document\.cookie|console\.|innerHTML|outerHTML|insertAdjacentHTML|document\.write|eval\(|Function\(|import\(|WebAssembly|postMessage|window\.name/,
        );
        expect(/fetch/.test(script)).toBe(sends);
      },
    );
  }
});

/** The tags of an SVG. */
const tags = (svg: string) => [...svg.matchAll(/<[a-z][^>]*>/gi)].map((m) => m[0]);

describe("the icon", () => {
  it("is web/shared/icon.svg", async () => {
    const [head = "", body = ""] = icon.split(",");
    expect(head).toBe("data:image/svg+xml;base64");
    const drawn = Buffer.from(body, "base64").toString("utf8");
    const source = await readFile(join(import.meta.dirname, "../../shared/icon.svg"), "utf8");
    expect(tags(drawn)).toEqual(tags(source));
    expect(drawn).not.toContain("<!--");
  });

  it("is next to the name at the top of every page but the callback page", () => {
    const top = `>${drawing(ICON_FILE, "mark").text}U社</a>`;
    for (const page of PAGES) {
      const count = (pages.get(page.file) ?? "").split(top).length - 1;
      expect(count, page.file).toBe(page.path === "/oidc" ? 0 : 1);
    }
  });
});

describe("the drawings", () => {
  it("only draw: nothing in them runs, is fetched or is read out", () => {
    const shapes = "svg defs linearGradient stop clipPath g path rect circle".split(" ");
    for (const file of [ICON_FILE, ...["banner", ...HOME_DRAWINGS].map(drawingFile)]) {
      const svg = drawing(file, "some-name").text;
      expect(svg, file).toMatch(/^<svg class="some-name" aria-hidden="true" viewBox="/);
      for (const tag of tags(svg)) {
        expect(shapes, file).toContain(/^<([a-z]+)/i.exec(tag)?.[1]);
      }
      expect(svg, file).not.toMatch(/<!--|href|\son[a-z]+=|style=|\/\/|xmlns/i);
      for (const [, id = ""] of svg.matchAll(/url\(#([^)]*)\)/g)) {
        expect(svg, file).toContain(` id="${id}"`);
      }
    }
  });

  it("share no id on the page that has them all", () => {
    for (const file of ["index.html", "en/index.html"]) {
      const ids = [...(pages.get(file) ?? "").matchAll(/ id="([^"]*)"/g)].map((m) => m[1]);
      expect(ids).toContain("banner-back");
      expect(new Set(ids).size, file).toBe(ids.length);
    }
  });
});

describe("what a chat shows of a link", () => {
  const metaOf = (page: string) =>
    new Map(
      [...page.matchAll(/<meta (?:name|property)="([^"]*)" content="([^"]*)">/g)].map(
        ([, name = "", content = ""]) => [name, decode(content)],
      ),
    );

  it("is the title, a sentence and a picture, for every page that somebody would send", () => {
    for (const page of PAGES) {
      const meta = metaOf(pages.get(page.file) ?? "");
      if (["/oidc", "/404"].includes(page.path)) {
        expect(page.preview, page.file).toBeUndefined();
        expect([...meta.keys()].join(" "), page.file).not.toMatch(/og:|twitter:|description/);
        continue;
      }
      expect(meta.get("og:title"), page.file).toBe(page.preview?.title);
      expect(meta.get("og:description"), page.file).toBe(page.preview?.text);
      expect(meta.get("description"), page.file).toBe(page.preview?.text);
      expect(page.preview?.text, page.file).toMatch(/^[^<>{}]{15,400}$/);
      expect(meta.get("og:image"), page.file).toBe(`https://${WEBSITE_DOMAIN}/${PREVIEW_FILE}`);
      expect(meta.get("twitter:card"), page.file).toBe("summary_large_image");
      if (page.script !== "landing") {
        expect(page.preview?.title, page.file).toBe(page.title);
      }
    }
  });

  it("does not say where the page is, or a chat could drop the rest of the link", () => {
    for (const [file, page] of pages) {
      expect(page, file).not.toMatch(/og:url|canonical/);
    }
  });

  it("says in both languages what a link to somebody or to a community is", () => {
    for (const [file, zh, en] of [
      ["u.html", "联系人", "contact"],
      ["c.html", "社群", "community"],
    ] as const) {
      const meta = metaOf(pages.get(file) ?? "");
      expect(meta.get("og:title"), file).toBe(`U社 ${zh}链接 · U社 ${en} link`);
      expect(meta.get("og:description"), file).toMatch(
        /^用 U社 App 打开，.+。Open it in the U社 app /,
      );
    }
  });

  it("has the banner of the app in Google Play for its picture", async () => {
    const banner = new URL("../../../docs/stores/google/banner.png", import.meta.url);
    expect((await readFile(join(dir, PREVIEW_FILE))).equals(await readFile(banner))).toBe(true);
  });
});

describe("somebody who cannot see the page, or has no mouse", () => {
  it("is told the lists of links apart", () => {
    for (const [file, page] of pages) {
      const lists = page.match(/<nav\b[^>]*>/g) ?? [];
      const names = lists.map((list) => / aria-label="([^"]+)"/.exec(list)?.[1]);
      expect(names, file).not.toContain(undefined);
      expect(new Set(names).size, file).toBe(names.length);
    }
  });

  it("gets to the end of a command that is wider than the screen", () => {
    expect(pages.get("self-host.html")).toContain("<pre");
    for (const [file, page] of pages) {
      expect(page.match(/<pre(?! tabindex="0")/g), file).toBeNull();
    }
  });
});

describe("the source code", () => {
  it("is linked at the bottom of every ordinary page", () => {
    for (const page of PAGES.filter((p) => !["/u", "/c", "/oidc", "/404"].includes(p.path))) {
      const [foot] = /<footer\b.*<\/footer>/.exec(pages.get(page.file) ?? "") ?? [];
      expect(foot, page.file).toContain(`<a href="${SOURCE}">`);
    }
  });

  it("is where a server gets its own from", async () => {
    const path = new URL("../../../server/deploy/install.sh", import.meta.url);
    const installer = await readFile(path, "utf8");
    expect(SOURCE).toBe(`https://github.com/${/^REPOSITORY=(.+)$/m.exec(installer)?.[1]}`);
  });
});

describe("the home page", () => {
  it.each([
    ["index.html", "zh", ""],
    ["en/index.html", "en", "/en"],
  ] as const)(
    "%s says what U社 is, shows the app, then has a panel for each other section",
    (file, language, prefix) => {
      const page = pages.get(file) ?? "";
      const text = readText(language, HOME_PAGE);
      const [, main = ""] = /<main class="wide">\n([\s\S]*)\n<\/main>/.exec(page) ?? [];
      const [top = "", panels = ""] = main.split('<div class="panels">\n');
      const [hero = "", look = ""] = top.split('<section class="look">\n');
      const download = `<p class="actions"><a class="button" href="${prefix}/download">[^<]+</a></p>`;
      expect(hero).toMatch(/^<div class="hero">\n<div>\n<h1>U社<\/h1>\n<p>U社 /);
      expect(hero).toContain(text.lead.text);
      expect(hero).toMatch(new RegExp(download));
      expect(hero).toContain(drawing(drawingFile("banner"), "banner").text);
      expect(text.sections.map((s) => s.id)).toEqual([HOME_LOOK, ...HOME_DRAWINGS]);
      const [shown, ...others] = text.sections;
      expect(look).toBe(`${shown?.body.text}\n</section>\n`);
      const sections = panels.split("<section>").slice(1);
      expect(sections).toHaveLength(HOME_DRAWINGS.length);
      for (const [i, { id, body }] of others.entries()) {
        expect(body.text).toMatch(new RegExp(`^<h2 id="${id}">`));
        const sign = drawing(drawingFile(id), "sign").text;
        expect(sections[i], id).toMatch(/<\/section>\n/);
        expect(sections[i], id).toContain(`${sign}\n${body.text}\n`);
      }
      // Once more below them all, where a phone has scrolled past the first.
      expect(panels).toMatch(new RegExp(`</div>\n${download}$`));
      expect(page).not.toContain('<meta name="robots"');
    },
  );

  it("shows each page of the app in the language of the page, and stays small", () => {
    const [zh = [], en = []] = LANGUAGES.map((language) => {
      const page = pages.get(language === "zh" ? "index.html" : "en/index.html") ?? "";
      expect(Buffer.byteLength(page), language).toBeLessThan(300_000);
      const addresses = [...page.matchAll(/<img src="([^"]*)"/g)].map(([, address]) => address);
      const { pictures } = readText(language, HOME_PAGE);
      expect(addresses).toEqual(pictures.map((name) => readPicture(language, name)?.address));
      return addresses;
    });
    expect(zh).toHaveLength(4);
    expect(new Set([...zh, ...en]).size).toBe(8);
  });
});

describe("the pages with a script", () => {
  it("are /u, /c and /oidc, kept out of search engines, and the deletion page", () => {
    const withScript = PAGES.filter((p) => p.script !== undefined).map((p) => p.path);
    expect(withScript).toEqual(["/u", "/c", "/oidc", "/delete-account", "/en/delete-account"]);
    const app = ["/u", "/c", "/oidc"];
    for (const page of PAGES) {
      const html = pages.get(page.file) ?? "";
      const noindex = html.includes('<meta name="robots" content="noindex">');
      const draft = html.includes('<p class="draft">');
      expect(noindex, page.file).toBe(app.includes(page.path) || page.file === "404.html" || draft);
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

describe("a build that is told who runs the official server", () => {
  const NAMES = ["appeals", "child-safety", "help", "privacy", "rules"];
  const FILES = [...NAMES, ...NAMES.map((name) => `en/${name}`)].map((name) => `${name}.html`);

  it("has the five pages about it finished, and changes no other", async () => {
    const other = await mkdtemp(join(tmpdir(), "usir-site-"));
    try {
      expect(await buildSite(other, NO_APP_YET, { ...DEFAULT_CONFIG, facts: FILLED })).toEqual(
        files,
      );
      const changed = [];
      for (const file of [...pages.keys()].sort()) {
        if ((await readFile(join(other, file), "utf8")) !== pages.get(file)) {
          changed.push(file);
        }
      }
      expect(changed.sort()).toEqual([...FILES].sort());
      for (const file of FILES) {
        const [draft, page] = [pages.get(file) ?? "", await readFile(join(other, file), "utf8")];
        expect(draft, file).toContain('<p class="draft">');
        expect(draft, file).toContain('<meta name="robots" content="noindex">');
        expect(page, file).not.toMatch(/class="draft"|<meta name="robots"|待定|To be decided/);
        // Off the website it links to the mailbox alone, and in its footer to the source code.
        const away = [...page.matchAll(/href="([^"]*)"/g)]
          .map((m) => m[1] ?? "")
          .filter((href) => !/^[/#]/.test(href) && href !== icon);
        expect(new Set(away), file).toEqual(new Set([`mailto:${MAIL}`, SOURCE]));
      }
    } finally {
      await rm(other, { recursive: true, force: true });
    }
  }, 60_000);
});

describe("a build with the app in it", () => {
  const PACKAGE = Buffer.from("not really a package");
  const LIST = '{"v":1}';
  const downloads = (url: string, path: string, file: string | null): Downloads => ({
    appStore: "https://apps.apple.com/app/id6451234567",
    googlePlay: "https://play.google.com/store/apps/details?id=org.usir.app",
    android: {
      list: LIST,
      package: path,
      release: {
        versionCode: 12,
        versionName: "1.2.0",
        url,
        file,
        sha256: createHash("sha256").update(PACKAGE).digest("hex"),
        size: PACKAGE.length,
        minSdk: 26,
        notes: { zh: "修好了几个问题", en: "Several fixes" },
        ts: 0,
      },
    },
  });

  it("tells who hosts their own server what the script of a signed release has to be", async () => {
    const other = await mkdtemp(join(tmpdir(), "usir-site-"));
    try {
      const release = { release: 7, date: "2027-01-10", installSha256: "ab".repeat(32) };
      const built = await buildSite(other, NO_APP_YET, {
        ...DEFAULT_CONFIG,
        serverRelease: release,
      });
      expect(built).toEqual(files);
      const changed = [];
      for (const file of [...pages.keys()].sort()) {
        if ((await readFile(join(other, file), "utf8")) !== pages.get(file)) {
          changed.push(file);
        }
      }
      expect(changed).toEqual(["en/self-host.html", "self-host.html"]);
      for (const file of changed) {
        expect(await readFile(join(other, file), "utf8")).toContain(release.installSha256);
      }
    } finally {
      await rm(other, { recursive: true, force: true });
    }
  }, 60_000);

  it("publishes the list as it was signed, and the package beside it", async () => {
    const other = await mkdtemp(join(tmpdir(), "usir-site-"));
    const out = join(other, "dist");
    const path = join(other, "app-release.apk");
    try {
      await writeFile(path, PACKAGE);
      const file = "android/usir-1.2.0.apk";
      const built = await buildSite(out, NO_APP_YET, {
        ...DEFAULT_CONFIG,
        downloads: downloads(`https://usir.example/${file}`, path, file),
      });
      expect(built).toEqual([...files, "android/release.json", file].sort());
      expect(await readFile(join(out, "android/release.json"), "utf8")).toBe(LIST);
      expect(await readFile(join(out, file))).toEqual(PACKAGE);

      const elsewhere = "https://files.example.net/usir.apk";
      const without = await buildSite(out, NO_APP_YET, {
        ...DEFAULT_CONFIG,
        downloads: downloads(elsewhere, path, null),
      });
      expect(without).toEqual([...files, "android/release.json"].sort());
      const page = await readFile(join(out, "download.html"), "utf8");
      expect(page).toContain(`href="${elsewhere}"`);
      expect(inline(page, "script")).toEqual([]);
      expect(policy(page).has("connect-src")).toBe(false);
    } finally {
      await rm(other, { recursive: true, force: true });
    }
  }, 60_000);
});

describe("a build for another server", () => {
  const OTHER: SiteConfig = {
    serverName: "chat.example.org",
    api: "https://matrix.chat.example.org:8448",
    google: {
      clientId: "web.apps.example",
      authorize: "https://accounts.google.com/o/oauth2/v2/auth",
    },
    apple: { clientId: "org.example.web", authorize: "https://appleid.apple.com/auth/authorize" },
  };

  it("tells the deletion page its server and providers, and lets it connect only there", async () => {
    const other = await mkdtemp(join(tmpdir(), "usir-site-"));
    try {
      await buildSite(other, NO_APP_YET, OTHER);
      for (const file of ["delete-account.html", "en/delete-account.html"]) {
        const page = await readFile(join(other, file), "utf8");
        expect(policy(page).get("connect-src")).toEqual(["https://matrix.chat.example.org:8448"]);
        expect(page).toContain(
          '<body data-server="chat.example.org" data-api="https://matrix.chat.example.org:8448" data-google-client="web.apps.example" data-google-authorize="https://accounts.google.com/o/oauth2/v2/auth" data-apple-client="org.example.web" data-apple-authorize="https://appleid.apple.com/auth/authorize">',
        );
        expect(page).toContain('id="method-google"');
        expect(page).toContain('id="apple-go"');
        // The same script on every build: what differs is in <body>.
        expect(inline(page, "script")).toEqual(inline(pages.get(file) ?? "", "script"));
        // Off the website it links to Apple's own instructions, and in its footer to the
        // source code.
        const away = [...page.matchAll(/href="([^"]*)"/g)]
          .map((m) => m[1] ?? "")
          .filter((href) => !/^[/#]/.test(href) && href !== icon);
        expect(away).toEqual([
          `https://support.apple.com/${file.startsWith("en/") ? "en-us" : "zh-cn"}/102571`,
          SOURCE,
        ]);
      }
      const official = pages.get("delete-account.html") ?? "";
      expect(official).toContain(`<body data-server="${OFFICIAL_SERVER_NAME}" data-api="${API}">`);
      expect(official).not.toContain('id="method-google"');
    } finally {
      await rm(other, { recursive: true, force: true });
    }
  }, 60_000);
});
