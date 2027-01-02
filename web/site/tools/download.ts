// SPDX-License-Identifier: AGPL-3.0-only
// What stands on the download page, /download and /en/download: where to get the app, as
// far as it can be had (tools/config.ts). The page has no script, and its links to the
// stores load nothing until someone follows them. On a computer, where the app does not
// run, the page shows its own address as a QR code for the phone.

import { WEBSITE_DOMAIN } from "../../shared/constants.ts";
import { qrCode } from "../src/qr.ts";
import { DOWNLOAD_PATH } from "../src/strings.ts";
import type { Downloads } from "./config.ts";
import { codeDrawing } from "./drawings.ts";
import { type Html, html } from "./html.ts";
import type { AndroidRelease } from "./release.ts";
import { LIST_FILE } from "./rules.ts";

interface Words {
  title: string;
  /** What the page is, for whoever sees a link to it. */
  summary: string;
  notReleased: string;
  /** On a computer, above the code, and what the code is for whoever does not see it. */
  scan: string;
  code: string;
  appStore: string;
  /** Beside the App Store: where the app is not. */
  appStoreNote: string;
  noIphone: string;
  noAndroid: string;
  package: (size: string) => string;
  googlePlay: string;
  /** Which of the two to take, when there are both. */
  both: string;
  version: (name: string, date: string) => Html;
  /** For whoever has an older phone, before they download it. */
  needs: (android: string) => string;
  notes: string;
  steps: readonly string[];
  check: string;
  hash: string;
  list: Html;
  /** For whoever a link in a chat has brought here: the app keeps it until they log in. */
  back: string;
}

const WORDS: Readonly<Record<"zh" | "en", Words>> = {
  zh: {
    title: "下载 U社",
    summary: "在哪里下载 U社 的 App：App Store、Google Play 和 Android 安装包。",
    notReleased:
      "U社 还没有正式发布。发布以后，这里会有 Android 安装包、带签名的版本清单和应用商店的链接。",
    scan: "U社 是手机上的 App。用手机的相机扫下面的二维码，在手机上打开这一页。",
    code: "这一页的二维码",
    appStore: "在 App Store 里打开",
    appStoreNote: "中国大陆的 App Store 里没有 U社，下载要用其他国家或地区的 Apple 账号。",
    noIphone: "iPhone 版还没有发布。",
    noAndroid: "Android 版还没有发布。",
    package: (size) => `下载安装包（${size}）`,
    googlePlay: "在 Google Play 里打开",
    both: "手机上能用 Google Play 的，从那里安装，消息提醒更及时；不能用的，下载安装包。",
    version: (name, date) => html`安装包的版本是 ${name}，${date}发布。`,
    needs: (android) => `要 Android ${android} 或更新的系统，更旧的手机装不上。`,
    notes: "这一版改了什么",
    steps: [
      "在微信这样的 App 里打开这一页的，那里多半下载不了：先点右上角的 ⋯（更多），选在浏览器里打开。",
      "第一次安装时，手机会问是否允许浏览器安装应用，允许以后才能装。",
      "手机可能再拦一次，说来源不明或者没有检测过，因为 U社 不在它自己的应用商店里。从这里下载的，照提示选继续安装。华为手机不让继续的，先打开“设置”，在“系统和更新”的“纯净模式”里关掉“增强防护”，装好以后再打开。",
      "以后有新版本，App 里会提示，核对过签名才安装，不用再到这里来。",
      "鸿蒙 NEXT 的华为手机不能安装安卓应用，用不了这个安装包。",
    ],
    check: "核对安装包",
    hash: "App 更新时自己会核对。第一次安装想核对的，算一下下载的文件的 SHA-256，要和这里一样：",
    list: html`App 用的是<a href="/${LIST_FILE}">带签名的版本清单</a>。`,
    back: "点了别人发来的链接才到这里的，装好以后再点一次那个链接，登录以后就看得到。",
  },
  en: {
    title: "Get U社",
    summary: "Where to get the U社 app: the App Store, Google Play and a package for Android.",
    notReleased:
      "U社 has not been released yet. Once it is, this page will have the Android package, the signed list of versions and links to the app stores.",
    scan: "U社 is an app for phones. Scan the code below with your phone's camera to open this page there.",
    code: "The QR code of this page",
    appStore: "Open in the App Store",
    appStoreNote:
      "U社 is not in the App Store of mainland China; downloading it takes an Apple account of another country or region.",
    noIphone: "There is no version for iPhone yet.",
    noAndroid: "There is no version for Android yet.",
    package: (size) => `Download the package (${size})`,
    googlePlay: "Open in Google Play",
    both: "If your phone has Google Play, install U社 from there: notifications arrive sooner. If it does not, download the package.",
    version: (name, date) => html`The package is version ${name}, published on ${date}.`,
    needs: (android) => `It needs Android ${android} or later; older phones cannot install it.`,
    notes: "What is new in this version",
    steps: [
      "If this page is open inside another app, such as WeChat, the download may not start there: first tap ⋯ (More) in the corner and choose to open the page in your browser.",
      "The first time, the phone asks whether your browser may install apps; it installs U社 once you allow that.",
      "The phone may warn you once more, that it does not know the source or has not checked the app, because U社 is not in the app store of its maker. If you downloaded the package here, choose to install it anyway. If a Huawei phone does not let you, open its settings, turn off Enhanced protection in System & updates, Pure mode, and turn it on again afterwards.",
      "U社 tells you about new versions itself, and checks their signature before it installs them. You need not come back here.",
      "Huawei phones with HarmonyOS NEXT cannot install Android apps, this package included.",
    ],
    check: "Check the package",
    hash: "U社 checks its updates itself. To check the package before you install it for the first time, compute the SHA-256 of the file. It must be the same as this:",
    list: html`U社 goes by the <a href="/${LIST_FILE}">signed list of versions</a>.`,
    back: "If a link that somebody sent you brought you here, tap it once more when U社 is installed. You see what it is for after you have logged in.",
  },
};

/** What Android calls itself on the phone, by API level. */
const ANDROID_VERSIONS: Readonly<Record<number, string>> = {
  21: "5.0",
  22: "5.1",
  23: "6.0",
  24: "7.0",
  25: "7.1",
  26: "8.0",
  27: "8.1",
  28: "9",
  29: "10",
  30: "11",
  31: "12",
  32: "12L",
  33: "13",
  34: "14",
  35: "15",
  36: "16",
  37: "17",
};

export function downloadTitle(language: "zh" | "en"): string {
  return WORDS[language].title;
}

export function downloadSummary(language: "zh" | "en"): string {
  return WORDS[language].summary;
}

/** In megabytes, as phones count them. */
function megabytes(bytes: number): string {
  return `${Math.max(bytes / 1_000_000, 0.1).toFixed(1)} MB`;
}

/** The day it was published, in UTC. */
function day(language: "zh" | "en", ts: number): string {
  const locale = language === "zh" ? "zh-CN" : "en-GB";
  return new Intl.DateTimeFormat(locale, { dateStyle: "long", timeZone: "UTC" }).format(ts);
}

/** The notes are plain text: one paragraph, or a list when they have several lines. */
function notesOf(text: string): Html {
  const lines = text
    .split(/\r?\n/)
    .map((line) => line.replace(/^\s*[-*•]\s+/, "").trim())
    .filter((line) => line !== "");
  return lines.length === 1
    ? html`<p>${lines[0]}</p>`
    : html`<ul>
${lines.map((line) => html`<li>${line}</li>\n`)}</ul>`;
}

function button(href: string, text: string): Html {
  return html`<a class="button" href="${href}">${text}</a>`;
}

function iphone(words: Words, { appStore }: Downloads): Html {
  if (appStore === undefined) {
    return html`<p>${words.noIphone}</p>`;
  }
  return html`<p class="actions">${button(appStore, words.appStore)}</p>
<p>${words.appStoreNote}</p>`;
}

function androidPackage(language: "zh" | "en", release: AndroidRelease, both: boolean): Html {
  const words = WORDS[language];
  const { minSdk } = release;
  const needs =
    minSdk === null
      ? ""
      : html`<p>${words.needs(ANDROID_VERSIONS[minSdk] ?? `API ${minSdk}`)}</p>\n`;
  return html`<p>${words.version(release.versionName, day(language, release.ts))}</p>
${needs}${both ? html`<p>${words.both}</p>\n` : ""}<ul>
${words.steps.map((step) => html`<li>${step}</li>\n`)}</ul>
<h3>${words.notes}</h3>
${notesOf(release.notes[language])}
<h3>${words.check}</h3>
<p>${words.hash}</p>
<p class="subject">${release.sha256}</p>
<p>${words.list}</p>`;
}

function android(language: "zh" | "en", { googlePlay, android }: Downloads): Html {
  const words = WORDS[language];
  if (googlePlay === undefined && android === undefined) {
    return html`<p>${words.noAndroid}</p>`;
  }
  const store = googlePlay === undefined ? "" : button(googlePlay, words.googlePlay);
  if (android === undefined) {
    return html`<p class="actions">${store}</p>`;
  }
  const { release } = android;
  const file = button(release.url, words.package(megabytes(release.size)));
  return html`<p class="actions">${file}${store}</p>
${androidPackage(language, release, googlePlay !== undefined)}`;
}

/** For whoever reads this on a computer; the style sheet hides it on phones. */
function forComputers(language: "zh" | "en"): Html {
  const words = WORDS[language];
  const squares = qrCode(`https://${WEBSITE_DOMAIN}${DOWNLOAD_PATH[language]}`) ?? [];
  return html`<div class="on-computer">
<p class="first">${words.scan}</p>
<p class="code">${codeDrawing(words.code, squares)}</p>
</div>`;
}

export function downloadContent(language: "zh" | "en", downloads: Downloads): Html {
  const words = WORDS[language];
  const title = html`<h1>${words.title}</h1>`;
  if (Object.keys(downloads).length === 0) {
    return html`${title}
<p>${words.notReleased}</p>`;
  }
  return html`${title}
${forComputers(language)}
<p>${words.back}</p>
<h2 id="iphone">iPhone</h2>
${iphone(words, downloads)}
<h2 id="android">Android</h2>
${android(language, downloads)}`;
}
