// SPDX-License-Identifier: AGPL-3.0-only
// The pages of the website and the frame around them. Every page is one HTML file with
// its style and script inline, so that opening it is the only request it makes; the
// Content-Security-Policy in the page lets in exactly that style and script (by their
// SHA-256) and nothing else: no other script, style, font, frame or connection, and no
// form. The one exception is the account deletion page, which may connect to the
// server's client API and to nothing else. The header of the same name that the web
// server adds (tools/rules.ts) carries frame-ancestors, which a policy in the page
// cannot.

import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { WEBSITE_DOMAIN } from "../../shared/constants.ts";
import { PROVIDERS, type Provider } from "../src/reauth.ts";
import { DELETION, LANDING, OIDC, providerName } from "../src/strings.ts";
import type { SiteConfig } from "./config.ts";
import { downloadContent, downloadSummary, downloadTitle } from "./download.ts";
import { codeDrawing, drawing, drawingFile, ICON_FILE } from "./drawings.ts";
import { readFacts } from "./facts.ts";
import { type Html, html, raw } from "./html.ts";
import { type Document, type Known, markdown } from "./markdown.ts";
import { readPicture } from "./pictures.ts";
import { PREVIEW_FILE } from "./rules.ts";

export type ScriptName = "landing" | "oidc" | "delete-account";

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
  /** The one origin the script may connect to: the server's client API. */
  connect?: string;
  /** Kept out of search engines: the pages that only make sense with a link. */
  noindex?: boolean;
  /** What a chat shows of a link to the page, and a search engine below its title. */
  preview?: Preview;
}

export interface Preview {
  title: string;
  text: string;
}

export interface Assets {
  css: string;
  /** The icon of every page, as a data: address: a page is all that a browser asks for. */
  icon: string;
  scripts: Readonly<Record<ScriptName, string>>;
}

export function sha256Source(text: string): string {
  return `'sha256-${createHash("sha256").update(text, "utf8").digest("base64")}'`;
}

/** The policy of a page with this inline style and (optionally) script and origin. */
export function contentSecurityPolicy(
  css: string,
  script: string | undefined,
  connect?: string,
): string {
  return [
    "default-src 'none'",
    `style-src ${sha256Source(css)}`,
    ...(script === undefined ? [] : [`script-src ${sha256Source(script)}`]),
    ...(connect === undefined ? [] : [`connect-src ${connect}`]),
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

/**
 * How a chat shows a link to the page: its servers fetch the page and the picture, and
 * the page itself loads none of it. There is no og:url on purpose: an app that went by it
 * would lose what a link to /u or /c has after its "#", which is all that matters there.
 */
function previewTags(preview: Preview): Html {
  return html`<meta name="description" content="${preview.text}">
<meta property="og:type" content="website">
<meta property="og:site_name" content="U社">
<meta property="og:title" content="${preview.title}">
<meta property="og:description" content="${preview.text}">
<meta property="og:image" content="https://${WEBSITE_DOMAIN}/${PREVIEW_FILE}">
<meta name="twitter:card" content="summary_large_image">
`;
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
<meta http-equiv="Content-Security-Policy" content="${contentSecurityPolicy(assets.css, script, page.connect)}">
<meta name="referrer" content="no-referrer">
<meta name="viewport" content="width=device-width, initial-scale=1">
${page.noindex ? raw('<meta name="robots" content="noindex">\n') : ""}<title>${page.title}</title>
${page.preview === undefined ? "" : previewTags(page.preview)}<link rel="icon" href="${assets.icon}">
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
// The ordinary pages, one copy per language: Chinese at the root, English under /en/.

/** The source code, and with it the descriptions of the protocols (docs/protocol/). */
export const SOURCE = "https://github.com/wmqfl861/usir";

export type Language = "zh" | "en";

export const LANGUAGES: readonly Language[] = ["zh", "en"];

interface Site {
  lang: Page["lang"];
  prefix: string;
  download: string;
  source: string;
  /** The link to the same page in the other language. */
  other: { lang: Page["lang"]; name: string };
  /** The note on a page whose text is not final. */
  draft: string;
  /**
   * What a screen reader calls the three lists of links of a page: at the top, of its
   * sections, and at the bottom.
   */
  bar: string;
  contents: string;
  pages: string;
}

const SITE: Readonly<Record<Language, Site>> = {
  zh: {
    lang: "zh-CN",
    prefix: "",
    download: "下载",
    source: "源代码",
    other: { lang: "en", name: "English" },
    draft: "草稿：这一页还没有定稿。",
    bar: "下载和语言",
    contents: "这一页的内容",
    pages: "全部页面",
  },
  en: {
    lang: "en",
    prefix: "/en",
    download: "Download",
    source: "Source code",
    other: { lang: "zh-CN", name: "中文" },
    draft: "Draft: this page is not final yet.",
    bar: "Download and language",
    contents: "On this page",
    pages: "All pages",
  },
};

/** The address of the same page in the other language. */
export function counterpart(language: Language, path: string): string {
  if (language === "zh") {
    return path === "/" ? "/en/" : `/en${path}`;
  }
  return path === "/en/" ? "/" : path.slice("/en".length);
}

/**
 * The text pages, each written in content/<language>/<name>.md (tools/markdown.ts says
 * how) and served at /<name> and /en/<name>. The footer of every ordinary page lists
 * them in this order, by their titles, then the deletion page and the source code.
 */
export const TEXT_PAGES = [
  "help",
  "announcements",
  "rules",
  "privacy",
  "appeals",
  "child-safety",
  "self-host",
] as const;

export type TextPage = (typeof TEXT_PAGES)[number];

/** The home page's text, content/<language>/home.md, served at / and /en/. */
export const HOME_PAGE = "home";

export type ContentName = TextPage | typeof HOME_PAGE;

// A path, not a URL: the tests that run in happy-dom have its URL, which Node refuses.
const CONTENT_DIR = join(dirname(fileURLToPath(import.meta.url)), "..", "content");

/** Next to the texts: what they have as {{name}} (tools/facts.ts). */
export const FACTS_FILE = "facts.json";

/** What the ::: blocks of the texts can ask for, in a build for `config`. */
function knownTo(config: Pick<SiteConfig, "serverRelease">): Known {
  const server = config.serverRelease;
  return {
    "server-release":
      server === undefined
        ? null
        : {
            release: String(server.release),
            date: server.date,
            install_sha256: server.installSha256,
          },
  };
}

export function readText(
  language: Language,
  name: ContentName,
  config: Pick<SiteConfig, "serverRelease" | "facts"> = {},
): Document {
  const source = readFileSync(join(CONTENT_DIR, language, `${name}.md`), "utf8");
  const facts = config.facts ?? readFacts(join(CONTENT_DIR, FACTS_FILE), `content/${FACTS_FILE}`);
  return markdown(
    source,
    `content/${language}/${name}.md`,
    knownTo(config),
    facts[language],
    (picture) => readPicture(language, picture),
  );
}

const titles = new Map<string, string>();

/** Read once: every page names all of them. */
function titleOf(language: Language, name: ContentName): string {
  const key = `${language}/${name}`;
  const title = titles.get(key) ?? readText(language, name).title;
  titles.set(key, title);
  return title;
}

const MARK = drawing(ICON_FILE, "mark");

/** The name at the top of a page, which leads home. */
function brand(href: string, id?: string): Html {
  return html`<a class="brand"${id === undefined ? "" : html` id="${id}"`} href="${href}">${MARK}U社</a>`;
}

/** What is on every ordinary page. A `wide` one has room for two columns on a desk. */
function frame(language: Language, path: string, content: Html, wide = false): Html {
  const site = SITE[language];
  const room = raw(wide ? " wide" : "");
  const other = html`<a href="${counterpart(language, path)}" lang="${site.other.lang}" hreflang="${site.other.lang}">${site.other.name}</a>`;
  const links = TEXT_PAGES.map(
    (name) => html`<a href="${site.prefix}/${name}">${titleOf(language, name)}</a>`,
  );
  const deletion = html`<a href="${site.prefix}/${DELETION_PAGE}">${DELETION[language].title}</a>`;
  return html`<header class="bar${room}">${brand(`${site.prefix}/`)}<nav aria-label="${site.bar}"><a href="${site.prefix}/download">${site.download}</a>${other}</nav></header>
<main${wide ? raw(' class="wide"') : ""}>
${content}
</main>
<footer class="foot${room}"><nav aria-label="${site.pages}">${links}${deletion}<a href="${SOURCE}">${site.source}</a></nav><p>U社</p></footer>`;
}

/** What the server's scripts print, which the English page quotes in Chinese. */
const QUOTED = /<code>([^<]*\p{Script=Han}[^<]*)<\/code>/gu;

/** A list of the sections, on a page with this many of them or more. */
const CONTENTS_FROM = 5;

function textPage(language: Language, name: TextPage, config: SiteConfig): Page {
  const site = SITE[language];
  const text = readText(language, name, config);
  const path = `${site.prefix}/${name}`;
  const sections = text.headings.filter((h) => h.level === 2);
  const contents =
    sections.length < CONTENTS_FROM
      ? ""
      : html`<nav class="contents" aria-label="${site.contents}"><p>${site.contents}</p>
<ol>
${sections.map((h) => html`<li><a href="#${h.id ?? ""}">${raw(h.html)}</a></li>\n`)}</ol>
</nav>
`;
  const draft = text.draft ? html`<p class="draft">${site.draft}</p>\n` : "";
  const written =
    language === "zh"
      ? text.body
      : raw(text.body.text.replace(QUOTED, `<code lang="${SITE.zh.lang}">$1</code>`));
  return {
    file: `${language === "zh" ? "" : "en/"}${name}.html`,
    path,
    lang: site.lang,
    title: `${text.title} · U社`,
    body: frame(language, path, html`<h1>${text.title}</h1>\n${draft}${contents}${written}`),
    noindex: text.draft,
    ...previewOf(`${text.title} · U社`, text.summary),
  };
}

const previewOf = (title: string, text: string | null) =>
  text === null ? {} : { preview: { title, text } };

/**
 * What a chat shows of a link to somebody or to a community. It fetches the page without
 * what the link has after its "#", and nobody knows who will read it: in both languages.
 */
const LINK_PREVIEW: Readonly<Record<"u" | "c", Preview>> = {
  u: {
    title: "U社 联系人链接 · U社 contact link",
    text: "用 U社 App 打开，就能向对方发起私聊。Open it in the U社 app to start a private chat.",
  },
  c: {
    title: "U社 社群链接 · U社 community link",
    text: "用 U社 App 打开，就能查看这个社群。Open it in the U社 app to see the community.",
  },
};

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
    preview: LINK_PREVIEW[kind],
    body: html`<header class="bar">${brand("/", "home")}</header>
<main>
<h1 id="title">${words.linkTitle}</h1>
<p id="text">${words.linkText}</p>
<p class="subject" id="subject" hidden></p>
<p class="first" id="first" hidden></p>
<p class="code" id="code" hidden>${codeDrawing(words.code, [])}</p>
<p class="actions"><a class="button" id="open" hidden>${words.open}</a><a class="button secondary" id="download" href="/download">${words.download}</a><button class="button secondary" id="copy" type="button" hidden>${words.copy}</button></p>
<p class="note" id="note" aria-live="polite">${words.noApp}</p>
<p class="subject" id="link" hidden></p>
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
<noscript><p class="note">这个页面要用 JavaScript 把登录结果交回 U社。This page needs JavaScript to hand the login result back to U社.</p></noscript>
</main>`,
};

const BANNER = drawing(drawingFile("banner"), "banner");

/** The section of the home page that shows pages of the app, with room for all of them. */
export const HOME_LOOK = "look";

/** What goes with the other sections of it, by their id. */
export const HOME_DRAWINGS = ["communities", "privacy", "trust", "self-host"] as const;

const SECTION_DRAWINGS = new Map<string, Html>(
  HOME_DRAWINGS.map((id) => [id, drawing(drawingFile(id), "sign")]),
);

/**
 * The home page: what U社 is, the way to the download page and the banner, what the app
 * looks like, each other section of the text in a panel of its own, and the way to the
 * download page again.
 */
function homePage(language: Language, config: SiteConfig): Page {
  const site = SITE[language];
  const text = readText(language, HOME_PAGE, config);
  const path = `${site.prefix}/`;
  const draft = text.draft ? html`<p class="draft">${site.draft}</p>\n` : "";
  const download = html`<p class="actions"><a class="button" href="${site.prefix}/download">${downloadTitle(language)}</a></p>`;
  const look = text.sections.find(({ id }) => id === HOME_LOOK);
  const sections = text.sections.filter((section) => section !== look);
  const panels = sections.map(
    ({ id, body }) => html`<section>${SECTION_DRAWINGS.get(id)}
${body}
</section>
`,
  );
  const content = html`<div class="hero">
<div>
<h1>${text.title}</h1>
${draft}${text.lead}
${download}
</div>
${BANNER}
</div>
${look === undefined ? "" : html`<section class="look">\n${look.body}\n</section>\n`}<div class="panels">
${panels}</div>
${download}`;
  return {
    file: `${language === "zh" ? "" : "en/"}index.html`,
    path,
    lang: site.lang,
    title: text.title,
    body: frame(language, path, content, true),
    noindex: text.draft,
    ...previewOf(text.title, text.summary),
  };
}

function downloadPage(language: Language, config: SiteConfig): Page {
  const site = SITE[language];
  const path = `${site.prefix}/download`;
  return {
    file: `${language === "zh" ? "" : "en/"}download.html`,
    path,
    lang: site.lang,
    title: downloadTitle(language),
    body: frame(language, path, downloadContent(language, config.downloads ?? {})),
    preview: { title: downloadTitle(language), text: downloadSummary(language) },
  };
}

const notFound: Page = {
  file: "404.html",
  path: "/404",
  lang: "zh-CN",
  title: "找不到这个页面 · Page not found",
  noindex: true,
  body: html`<header class="bar">${brand("/")}</header>
<main>
<h1>找不到这个页面</h1>
<p lang="en">Page not found.</p>
<p class="actions"><a class="button secondary" href="/">回到首页</a><a class="button secondary" href="/en/" lang="en">Home</a></p>
</main>`,
};

// ---------------------------------------------------------------------------
// The account deletion page, /delete-account and /en/delete-account (src/deletion.ts).
// Its script is the same in both languages and on every build; what the build is for
// (tools/config.ts) goes into data-* attributes of <body>, and the API's origin into
// the policy. Without JavaScript the page only says how to delete in the app.

export const DELETION_PAGE = "delete-account";

function deletionPage(language: Language, config: SiteConfig): Page {
  const site = SITE[language];
  const words = DELETION[language];
  const path = `${site.prefix}/${DELETION_PAGE}`;
  const providers = PROVIDERS.filter((provider) => config[provider] !== undefined);
  const data: Record<string, string> = { server: config.serverName, api: config.api };
  for (const provider of providers) {
    const { clientId, authorize } = config[provider] ?? { clientId: "", authorize: "" };
    data[`${provider}-client`] = clientId;
    data[`${provider}-authorize`] = authorize;
  }
  const methods = (["email", "phone", ...providers, "key"] as const).map(
    (method) =>
      html`<button type="button" class="button secondary" id="method-${method}" aria-pressed="false">${words.method[method]}</button>`,
  );
  const inApp = html`<p class="first" id="google-in-app" hidden>${words.googleInApp}</p>\n`;
  const providerPanel = (provider: Provider) => html`<section id="${provider}" hidden>
${provider === "google" ? inApp : ""}<p>${words.providerText(providerName(provider))}</p>
<p class="actions"><button type="button" class="button" id="${provider}-go">${words.providerGo(providerName(provider))}</button></p>
</section>
`;
  // The one link on the page that leads off the website, to Apple's own instructions.
  const apple =
    config.apple === undefined
      ? ""
      : html`<p id="done-apple" hidden>${words.doneApple} <a href="${words.doneAppleUrl}">${words.doneAppleLink}</a></p>
`;
  const content = html`<h1>${words.title}</h1>
<section id="intro">
<p>${words.intro}</p>
<ul>
${words.effects.map((effect) => html`<li>${effect}</li>\n`)}</ul>
<p>${words.inApp}</p>
</section>
<noscript><p class="note">${words.noScript}</p></noscript>
<section id="choose" hidden>
<h2>${words.chooseTitle}</h2>
<p>${words.choose}</p>
<p class="actions methods">${methods}</p>
${providers.length < PROVIDERS.length ? html`<p class="note">${words.noProvider}</p>\n` : ""}</section>
<section id="email" hidden>
<p><label for="email-address">${words.emailLabel}</label></p>
<p><input id="email-address" type="email" autocomplete="email" maxlength="320" spellcheck="false" autocapitalize="off"></p>
<p class="actions"><button type="button" class="button" id="email-send">${words.send}</button></p>
</section>
<section id="phone" hidden>
<p><label for="phone-number">${words.phoneLabel}</label></p>
<p class="note" id="phone-note">${words.phoneNote}</p>
<p><input id="phone-number" type="tel" autocomplete="tel" maxlength="32" aria-describedby="phone-note"></p>
<p class="actions"><button type="button" class="button" id="phone-send">${words.send}</button></p>
</section>
${providers.map(providerPanel)}<section id="key" hidden>
${words.keyText.map((text) => html`<p>${text}</p>\n`)}</section>
<section id="code" hidden>
<p id="code-sent"></p>
<p><label for="code-input">${words.codeLabel}</label></p>
<p><input id="code-input" type="text" inputmode="numeric" autocomplete="one-time-code" maxlength="16"></p>
<p class="actions"><button type="button" class="button" id="code-verify">${words.verify}</button><button type="button" class="button secondary" id="code-resend">${words.resend}</button></p>
</section>
<section id="guard" hidden>
<p>${words.guardText}</p>
<p class="note" id="guard-note">${words.guardNote}</p>
<p><label for="guard-input">${words.guardLabel}</label></p>
<p><input id="guard-input" type="password" autocomplete="off" maxlength="256" spellcheck="false" autocapitalize="off" aria-describedby="guard-note"></p>
<p><label class="check"><input id="guard-show" type="checkbox">${words.guardShow}</label></p>
<p class="actions"><button type="button" class="button" id="guard-verify">${words.verify}</button></p>
<p class="note">${words.guardForgotten}</p>
</section>
<section id="confirm" hidden>
<h2>${words.confirmTitle}</h2>
<p>${words.confirmText}</p>
<p class="subject" id="account"></p>
<p id="valid-until"></p>
<p class="actions"><button type="button" class="button danger" id="confirm-go">${words.confirmGo}</button><button type="button" class="button secondary" id="confirm-cancel">${words.cancel}</button></p>
</section>
<section id="done" hidden>
<h2>${words.doneTitle}</h2>
<p id="done-text"></p>
${apple}</section>
<p class="note" id="status" role="status" aria-live="polite"></p>
<p class="problem" id="problem" role="alert" hidden></p>`;
  return {
    file: `${language === "zh" ? "" : "en/"}${DELETION_PAGE}.html`,
    path,
    lang: site.lang,
    title: `${words.title} · U社`,
    data,
    script: "delete-account",
    connect: config.api,
    preview: { title: `${words.title} · U社`, text: words.summary },
    body: frame(language, path, content),
  };
}

/** Every page of a build for `config`. */
export function sitePages(config: SiteConfig): readonly Page[] {
  return [
    landing("u"),
    landing("c"),
    oidcPage,
    ...LANGUAGES.map((language) => homePage(language, config)),
    ...LANGUAGES.map((language) => downloadPage(language, config)),
    ...LANGUAGES.flatMap((language) => TEXT_PAGES.map((name) => textPage(language, name, config))),
    ...LANGUAGES.map((language) => deletionPage(language, config)),
    notFound,
  ];
}
