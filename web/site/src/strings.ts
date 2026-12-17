// SPDX-License-Identifier: AGPL-3.0-only
// The words of the pages that work with the app (/u, /c, /oidc), in both languages: the
// pages are one file each, so their script picks the language the browser asks for.
// The other pages are built once per language and take their words from src/pages.ts.

export type Language = "zh" | "en";

/** The browser's first preference decides: Chinese of any region, otherwise English. */
export function pickLanguage(preferences: readonly string[]): Language {
  const first = preferences[0];
  return first !== undefined && /^zh\b/i.test(first) ? "zh" : "en";
}

/** The lang attribute of each language. */
export const LANG_TAG: Readonly<Record<Language, string>> = { zh: "zh-CN", en: "en" };

/** Where each language's home page is. */
export const HOME_PATH: Readonly<Record<Language, string>> = { zh: "/", en: "/en/" };

/** Where each language's download page is. */
export const DOWNLOAD_PATH: Readonly<Record<Language, string>> = {
  zh: "/download",
  en: "/en/download",
};

export interface LandingWords {
  /** Before the script has read the link, and without JavaScript. */
  linkTitle: string;
  linkText: string;
  userTitle: string;
  userText: string;
  communityTitle: string;
  communityText: string;
  invalidTitle: string;
  invalidText: string;
  open: string;
  download: string;
  noApp: string;
}

export interface OidcWords {
  title: string;
  text: string;
  open: string;
  emptyTitle: string;
  emptyText: string;
}

export const LANDING: Readonly<Record<Language, LandingWords>> = {
  zh: {
    linkTitle: "U社 链接",
    linkText: "这是一个 U社 的链接，要用 U社 App 打开。",
    userTitle: "U社 联系人链接",
    userText: "这是下面这个账号的链接。装好 U社 以后，用 App 打开它就能加对方为联系人。",
    communityTitle: "U社 社群链接",
    communityText:
      "这是下面这台服务器上的一个社群。装好 U社 以后，用 App 打开它就能查看社群的资料。",
    invalidTitle: "链接不完整",
    invalidText: "这个链接不完整或者格式不对。请向发给你链接的人要一个新的。",
    open: "在 U社 里打开",
    download: "下载 U社",
    noApp: "手机上装了 U社 时，这个链接会直接在 App 里打开。",
  },
  en: {
    linkTitle: "U社 link",
    linkText: "This is a U社 link, for the U社 app.",
    userTitle: "U社 contact link",
    userText:
      "This is a link to the account below. Once U社 is installed, open it in the app to add them as a contact.",
    communityTitle: "U社 community link",
    communityText:
      "This is a community on the server below. Once U社 is installed, open it in the app to see the community.",
    invalidTitle: "Incomplete link",
    invalidText:
      "This link is incomplete or not in the right format. Ask whoever sent it for a new one.",
    open: "Open in U社",
    download: "Get U社",
    noApp: "On a phone with U社 installed, this link opens in the app straight away.",
  },
};

export const OIDC: Readonly<Record<Language, OidcWords>> = {
  zh: {
    title: "回到 U社",
    text: "正在把登录结果交回 U社。如果 App 没有自动打开，请点下面的按钮。",
    open: "回到 U社",
    emptyTitle: "没有登录结果",
    emptyText: "这个页面只用于在 U社 里用第三方账号登录。请回到 App 重新登录。",
  },
  en: {
    title: "Back to U社",
    text: "Handing the sign-in result back to U社. If the app does not open by itself, tap the button below.",
    open: "Back to U社",
    emptyTitle: "No sign-in result",
    emptyText:
      "This page is only for signing in to U社 with another account. Go back to the app and sign in again.",
  },
};
