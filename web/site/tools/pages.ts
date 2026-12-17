// SPDX-License-Identifier: AGPL-3.0-only
// The pages of the website and the frame around them. Every page is one HTML file with
// its style and script inline, so that opening it is the only request it makes; the
// Content-Security-Policy in the page lets in exactly that style and script (by their
// SHA-256) and nothing else: no other script, style, font, frame or connection, and no
// form. The header of the same name that the web server adds (tools/rules.ts) carries
// frame-ancestors, which a policy in the page cannot.

import { createHash } from "node:crypto";
import { LANDING, OIDC } from "../src/strings.ts";
import { type Html, html, raw } from "./html.ts";

export type ScriptName = "landing" | "oidc";

export interface Page {
  /** The file under dist/. */
  file: string;
  /** The address it is served at (tools/rules.ts maps one to the other). */
  path: string;
  lang: "zh-CN" | "en";
  title: string;
  body: Html;
  /** data-* attributes of <body>. */
  data?: Readonly<Record<string, string>>;
  /** The script of src/entries/ that runs on the page. */
  script?: ScriptName;
  /** Kept out of search engines: the pages that only make sense with a link. */
  noindex?: boolean;
}

export interface Assets {
  css: string;
  scripts: Readonly<Record<ScriptName, string>>;
}

export function sha256Source(text: string): string {
  return `'sha256-${createHash("sha256").update(text, "utf8").digest("base64")}'`;
}

/** The policy of a page with this inline style and (optionally) script. */
export function contentSecurityPolicy(css: string, script: string | undefined): string {
  return [
    "default-src 'none'",
    `style-src ${sha256Source(css)}`,
    ...(script === undefined ? [] : [`script-src ${sha256Source(script)}`]),
    "img-src data:",
    "base-uri 'none'",
    "form-action 'none'",
    "require-trusted-types-for 'script'",
    "trusted-types 'none'",
  ].join("; ");
}

/** Inline text must not end its own element early. */
function assertInlineSafe(text: string, tag: "script" | "style"): void {
  if (new RegExp(`</${tag}|<!--`, "i").test(text)) {
    throw new Error(`inline ${tag} contains </${tag} or <!--`);
  }
}

export function renderPage(page: Page, assets: Assets): string {
  const script = page.script === undefined ? undefined : assets.scripts[page.script];
  assertInlineSafe(assets.css, "style");
  if (script !== undefined) {
    assertInlineSafe(script, "script");
  }
  const data = Object.entries(page.data ?? {}).map(
    ([name, value]) => html` data-${name}="${value}"`,
  );
  const page_ = html`<!doctype html>
<html lang="${page.lang}">
<head>
<meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="${contentSecurityPolicy(assets.css, script)}">
<meta name="referrer" content="no-referrer">
<meta name="viewport" content="width=device-width, initial-scale=1">
${page.noindex ? raw('<meta name="robots" content="noindex">\n') : ""}<title>${page.title}</title>
<link rel="icon" href="data:,">
<style>${raw(assets.css)}</style>
</head>
<body${data}>
${page.body}
${script === undefined ? "" : html`<script>${raw(script)}</script>\n`}</body>
</html>
`;
  return page_.text;
}

// ---------------------------------------------------------------------------
// The frame of the ordinary pages, one copy per language.

type Language = "zh" | "en";

const SITE: Readonly<
  Record<
    Language,
    { lang: Page["lang"]; prefix: string; home: string; download: string; other: Html }
  >
> = {
  zh: {
    lang: "zh-CN",
    prefix: "",
    home: "首页",
    download: "下载",
    other: html`<a href="/en/" lang="en" hreflang="en">English</a>`,
  },
  en: {
    lang: "en",
    prefix: "/en",
    home: "Home",
    download: "Download",
    other: html`<a href="/" lang="zh-CN" hreflang="zh-CN">中文</a>`,
  },
};

function frame(language: Language, content: Html): Html {
  const site = SITE[language];
  return html`<header class="bar"><a class="brand" href="${site.prefix}/">U社</a><nav><a href="${site.prefix}/download">${site.download}</a>${site.other}</nav></header>
<main>
${content}
</main>
<footer class="foot">U社</footer>`;
}

function landing(kind: "u" | "c"): Page {
  const words = LANDING.zh;
  return {
    file: `${kind}.html`,
    path: `/${kind}`,
    lang: "zh-CN",
    title: words.linkTitle,
    data: { kind },
    script: "landing",
    noindex: true,
    body: html`<header class="bar"><a class="brand" id="home" href="/">U社</a></header>
<main>
<h1 id="title">${words.linkTitle}</h1>
<p id="text">${words.linkText}</p>
<p class="subject" id="subject" hidden></p>
<p class="actions"><a class="button" id="open" hidden>${words.open}</a><a class="button secondary" id="download" href="/download">${words.download}</a></p>
<p class="note" id="note">${words.noApp}</p>
<noscript><p class="note">这个页面在浏览器里读出链接的内容，要用 JavaScript。This page reads the link in your browser and needs JavaScript.</p></noscript>
</main>`,
  };
}

const oidcPage: Page = {
  file: "oidc.html",
  path: "/oidc",
  lang: "zh-CN",
  title: OIDC.zh.title,
  script: "oidc",
  noindex: true,
  body: html`<main>
<h1 id="title">${OIDC.zh.title}</h1>
<p id="text">${OIDC.zh.text}</p>
<p class="actions"><a class="button" id="open" hidden>${OIDC.zh.open}</a></p>
<noscript><p class="note">这个页面要用 JavaScript 把登录结果交回 U社。This page needs JavaScript to hand the sign-in result back to U社.</p></noscript>
</main>`,
};

const HOME: Readonly<Record<Language, Html>> = {
  zh: html`<h1>U社</h1>
<p>官网正在建设中。</p>
<p class="actions"><a class="button" href="/download">下载 U社</a></p>`,
  en: html`<h1>U社</h1>
<p>The website is under construction.</p>
<p class="actions"><a class="button" href="/en/download">Get U社</a></p>`,
};

const DOWNLOAD: Readonly<Record<Language, Html>> = {
  zh: html`<h1>下载 U社</h1>
<p>U社 还没有正式发布。发布以后，这里会有 Android 安装包、带签名的版本清单和应用商店的链接。</p>`,
  en: html`<h1>Get U社</h1>
<p>U社 has not been released yet. Once it is, this page will have the Android package, the signed list of versions and links to the app stores.</p>`,
};

function ordinary(
  language: Language,
  name: "index" | "download",
  title: string,
  content: Html,
): Page {
  const site = SITE[language];
  const dir = language === "zh" ? "" : "en/";
  return {
    file: `${dir}${name}.html`,
    path: name === "index" ? `${site.prefix}/` : `${site.prefix}/${name}`,
    lang: site.lang,
    title,
    body: frame(language, content),
  };
}

const notFound: Page = {
  file: "404.html",
  path: "/404",
  lang: "zh-CN",
  title: "找不到这个页面 · Page not found",
  noindex: true,
  body: html`<header class="bar"><a class="brand" href="/">U社</a></header>
<main>
<h1>找不到这个页面</h1>
<p lang="en">Page not found.</p>
<p class="actions"><a class="button secondary" href="/">回到首页</a><a class="button secondary" href="/en/" lang="en">Home</a></p>
</main>`,
};

export const PAGES: readonly Page[] = [
  landing("u"),
  landing("c"),
  oidcPage,
  ordinary("zh", "index", "U社", HOME.zh),
  ordinary("en", "index", "U社", HOME.en),
  ordinary("zh", "download", "下载 U社", DOWNLOAD.zh),
  ordinary("en", "download", "Get U社", DOWNLOAD.en),
  notFound,
];
