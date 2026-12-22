// SPDX-License-Identifier: AGPL-3.0-only
// The page /oidc (contracts/formats/links.md, "第三方登录的回调"): the sign-in services put
// their answer after "#", and the page hands all of it back to the app. It takes the
// answer out of the address bar and the history first, never reads it, sends it
// anywhere or writes it down, and leaves out whatever came in the query; the app checks
// state and ignores answers to sign-ins it did not start.

import { APP_ID, LINK_SCHEME } from "../../shared/constants.ts";
import { LANG_TAG, OIDC, pickLanguage } from "./strings.ts";

export interface Place {
  pathname: string;
  search: string;
  hash: string;
}

/** The parts of navigator that matter. */
export interface Browser {
  languages: readonly string[];
  userAgent: string;
  maxTouchPoints: number;
  /** Chromium only. */
  userAgentData?: { platform: string };
}

function element(doc: Document, id: string): HTMLElement {
  const found = doc.getElementById(id);
  if (found === null) {
    throw new Error(`the page has no #${id}`);
  }
  return found;
}

/**
 * Whether the browser runs on Android, where a link can name the app it is for. Chromium
 * says so even on a laptop with Android; a tablet that asks for desktop pages says only
 * "Linux", and its touch screen gives it away. A Linux computer with a touch screen is
 * taken for one too and loses nothing: there is no U社 on it to open.
 */
export function onAndroid(browser: Browser): boolean {
  return (
    browser.userAgentData?.platform === "Android" ||
    /\bAndroid\b/.test(browser.userAgent) ||
    (/\bLinux\b/.test(browser.userAgent) && browser.maxTouchPoints > 0)
  );
}

/**
 * The link that gives the answer to the app. On Android it names the app's package, so
 * the system gives the answer to no other app that claims usir://; the answer goes along
 * as the extra "fragment", encoded once more, and the app puts usir://oidc#<the same
 * text> together again. Elsewhere there are no such links, and it is that one itself.
 */
export function appLink(fragment: string, android: boolean): string {
  return android
    ? `intent://oidc#Intent;scheme=${LINK_SCHEME};package=${APP_ID};S.fragment=${encodeURIComponent(fragment)};end`
    : `${LINK_SCHEME}://oidc#${fragment}`;
}

/**
 * Removes the fragment from the address, then opens the app with it. Returns the app's
 * link, or null when there was nothing to hand back. The button stays on the page for
 * when the system does not open the app by itself.
 */
export function handBack(
  doc: Document,
  place: Place,
  history: Pick<History, "replaceState">,
  open: (url: string) => void,
  browser: Browser,
): string | null {
  const fragment = place.hash.startsWith("#") ? place.hash.slice(1) : "";
  history.replaceState(null, "", `${place.pathname}${place.search}`);

  const language = pickLanguage(browser.languages);
  const words = OIDC[language];
  doc.documentElement.lang = LANG_TAG[language];
  const title = element(doc, "title");
  const text = element(doc, "text");
  const button = element(doc, "open") as HTMLAnchorElement;

  if (fragment === "") {
    title.textContent = words.emptyTitle;
    text.textContent = words.emptyText;
    button.hidden = true;
    doc.title = words.emptyTitle;
    return null;
  }
  const target = appLink(fragment, onAndroid(browser));
  title.textContent = words.title;
  text.textContent = words.text;
  button.textContent = words.open;
  button.href = target;
  button.hidden = false;
  doc.title = words.title;
  open(target);
  return target;
}
