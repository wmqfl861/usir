// @vitest-environment node
// SPDX-License-Identifier: AGPL-3.0-only
// The download page (tools/download.ts): what it says and links to, for everything that
// there may be of the app.

import { describe, expect, it } from "vitest";
import { WEBSITE_DOMAIN } from "../../shared/constants.ts";
import type { Downloads } from "../tools/config.ts";
import { downloadContent } from "../tools/download.ts";
import { LANGUAGES, type Language, sitePages } from "../tools/pages.ts";
import { readCode, squaresOf } from "./qr-reader.ts";

const APP_STORE = "https://apps.apple.com/app/id6451234567";
const GOOGLE_PLAY = "https://play.google.com/store/apps/details?id=org.usir.app";
const PACKAGE = "https://usir.example/android/usir-1.2.0.apk";

const android = (
  notes: string,
  minSdk: number | null = null,
): NonNullable<Downloads["android"]> => ({
  list: "",
  package: "",
  release: {
    versionCode: 12,
    versionName: "1.2.0",
    url: PACKAGE,
    file: "android/usir-1.2.0.apk",
    sha256: "ab".repeat(32),
    size: 48_300_000,
    minSdk,
    notes: { zh: notes, en: notes },
    ts: Date.UTC(2027, 0, 5, 23, 59),
  },
});

const page = (language: Language, downloads: Downloads) =>
  downloadContent(language, downloads).text;
const links = (text: string) => [...text.matchAll(/href="([^"]*)"/g)].map((m) => m[1]);
/** What a phone reads from the QR code on the page. */
const scan = (text: string) => {
  const [, box = "", path = ""] = text.match(/viewBox="([^"]*)"><path d="([^"]*)"/) ?? [];
  return readCode(squaresOf(path, box));
};

describe.each(LANGUAGES)("%s", (language) => {
  it("says that there is nothing yet", () => {
    const text = page(language, {});
    expect(text).toContain(language === "zh" ? "还没有正式发布" : "has not been released yet");
    expect(links(text)).toEqual([]);
    expect(text).not.toContain("<h2");
    expect(text).not.toContain("<svg");
  });

  it("offers the stores and the package, the package first", () => {
    const text = page(language, {
      appStore: APP_STORE,
      googlePlay: GOOGLE_PLAY,
      android: android("修好了几个问题"),
    });
    expect(links(text)).toEqual([APP_STORE, PACKAGE, GOOGLE_PLAY, "/android/release.json"]);
    expect(text).toContain("48.3 MB");
    expect(text).toContain("1.2.0");
    expect(text).toContain(language === "zh" ? "2027年1月5日" : "5 January 2027");
    expect(text).toContain(`<p class="subject">${"ab".repeat(32)}</p>`);
    expect(text).toContain("<p>修好了几个问题</p>");
    expect(text).toContain("NEXT");
    // What stands in the way most often: the browser inside a chat app, and the phone.
    expect(text).toContain(language === "zh" ? "在微信这样的 App 里" : "such as WeChat");
    expect(text).toContain(language === "zh" ? "华为" : "Huawei");
    // Whoever came from somebody's link has to go back to it.
    expect(text).toContain(language === "zh" ? "再点一次那个链接" : "tap it once more");
    expect(text).not.toMatch(/undefined|null|\[object/);
  });

  it("says which of the two is not there", () => {
    const iphone = page(language, { appStore: APP_STORE });
    expect(links(iphone)).toEqual([APP_STORE]);
    expect(iphone).toContain(language === "zh" ? "Android 版还没有发布" : "for Android yet");
    const onlyPackage = page(language, { android: android("修好了几个问题") });
    expect(links(onlyPackage)).toEqual([PACKAGE, "/android/release.json"]);
    expect(onlyPackage).toContain(language === "zh" ? "iPhone 版还没有发布" : "for iPhone yet");
    // Which of the two to take is only a question when there are both.
    expect(onlyPackage).not.toContain("Google Play");
    expect(links(page(language, { googlePlay: GOOGLE_PLAY }))).toEqual([GOOGLE_PLAY]);
  });

  it("says which Android the package needs, as phones call it, when the list does", () => {
    const needs = (minSdk: number | null) =>
      page(language, { android: android("1", minSdk) }).match(/Android [A-Z0-9.]+(?: \d+)?/)?.[0];
    expect([24, 28, 32, 37].map(needs)).toEqual([
      "Android 7.0",
      "Android 9",
      "Android 12L",
      "Android 17",
    ]);
    // One from after this page was written.
    expect(needs(99)).toBe("Android API 99");
    expect(needs(null)).toBeUndefined();
  });

  it("shows notes of several lines as a list, and nothing in them as HTML", () => {
    const text = page(language, {
      android: android("- 修好了 <b>登录</b>\r\n\n  * 图片更快\n<script>alert(1)</script>"),
    });
    expect(text).toContain(
      "<ul>\n<li>修好了 &lt;b&gt;登录&lt;/b&gt;</li>\n<li>图片更快</li>\n<li>&lt;script&gt;alert(1)&lt;/script&gt;</li>\n</ul>",
    );
  });
});

it("the two languages say the same, with the same links and sections", () => {
  const downloads = { appStore: APP_STORE, googlePlay: GOOGLE_PLAY, android: android("1", 26) };
  const shape = (language: Language) => page(language, downloads).match(/<[a-z0-9]+[ >]/g);
  expect(shape("en")).toEqual(shape("zh"));
  const english = page("en", { ...downloads, android: android("Fixes", 26) });
  expect(english.replaceAll("U社", "")).not.toMatch(/\p{Script=Han}/u);
});

it("stands at /download and /en/download, for search engines too", () => {
  const pages = sitePages({
    serverName: "usir.example",
    api: "https://usir.example",
    downloads: { appStore: APP_STORE },
  }).filter((p) => p.path.endsWith("/download"));
  expect(pages.map((p) => p.path)).toEqual(["/download", "/en/download"]);
  for (const { body, noindex, path, script } of pages) {
    expect(body.text).toContain(APP_STORE);
    // On a computer, the way to the same page on the phone.
    expect(scan(body.text)).toBe(`https://${WEBSITE_DOMAIN}${path}`);
    expect(noindex ?? false).toBe(false);
    expect(script).toBeUndefined();
  }
});
