// SPDX-License-Identifier: AGPL-3.0-only
// The pages /u and /c: a phone with the app installed hands these links to the app, so
// whoever sees the page has no app (or opened the link in a browser). The page reads
// the link in the browser and shows what it is for, offers to open it in the app and
// to download the app. Nothing leaves the browser: the page sends no request of its
// own, and the identifiers after "#" never reach the website.

import { LINK_SCHEME, WEBSITE_DOMAIN } from "../../shared/constants.ts";
import { type ParsedLink, parseWebLink } from "./links.ts";
import { DOWNLOAD_PATH, HOME_PATH, LANDING, LANG_TAG, pickLanguage } from "./strings.ts";

/** The parts of the page's address that matter: location in the browser. */
export interface Place {
  search: string;
  hash: string;
}

function element(doc: Document, id: string): HTMLElement {
  const found = doc.getElementById(id);
  if (found === null) {
    throw new Error(`the page has no #${id}`);
  }
  return found;
}

/**
 * Fills in the page for the link it was opened with and returns how the link reads.
 * <body data-kind="u|c"> says which page this is, so the answer does not depend on the
 * host or the path this copy of the website is served at.
 */
export function renderLanding(
  doc: Document,
  place: Place,
  preferences: readonly string[],
): ParsedLink {
  const kind = doc.body.dataset.kind === "c" ? "c" : "u";
  // The link as the app sees it on the official website.
  const link = `https://${WEBSITE_DOMAIN}/${kind}${place.search}${place.hash}`;
  const parsed = parseWebLink(link, WEBSITE_DOMAIN);
  const language = pickLanguage(preferences);
  const words = LANDING[language];

  doc.documentElement.lang = LANG_TAG[language];
  const title = element(doc, "title");
  const text = element(doc, "text");
  const subject = element(doc, "subject");
  const open = element(doc, "open") as HTMLAnchorElement;
  const download = element(doc, "download") as HTMLAnchorElement;

  if (parsed.result === "valid") {
    const isUser = parsed.kind === "user";
    title.textContent = isUser ? words.userTitle : words.communityTitle;
    text.textContent = isUser ? words.userText : words.communityText;
    subject.textContent = isUser ? parsed.fields.user_id : parsed.fields.server_name;
    subject.hidden = false;
    open.href = `${LINK_SCHEME}://${kind}${place.hash}`;
    open.textContent = words.open;
    open.hidden = false;
  } else {
    title.textContent = words.invalidTitle;
    text.textContent = words.invalidText;
    subject.textContent = "";
    subject.hidden = true;
    open.removeAttribute("href");
    open.hidden = true;
  }
  (element(doc, "home") as HTMLAnchorElement).href = HOME_PATH[language];
  download.href = DOWNLOAD_PATH[language];
  download.textContent = words.download;
  element(doc, "note").textContent = words.noApp;
  doc.title = title.textContent;
  doc.body.dataset.result = parsed.result;
  return parsed;
}

/** Renders the page now and again whenever only the part after "#" changes. */
export function startLanding(win: Window): void {
  const render = () => {
    renderLanding(win.document, win.location, win.navigator.languages);
  };
  render();
  win.addEventListener("hashchange", render);
}
