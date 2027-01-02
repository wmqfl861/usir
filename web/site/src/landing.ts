// SPDX-License-Identifier: AGPL-3.0-only
// The pages /u and /c. A phone with the app installed hands these links to the app, so
// whoever sees the page has no app, asked a browser for the page, or is inside another
// app: a chat opens the links that came in it by itself, and lets them open no other app.
// The page reads the link in the browser and shows what it is for, offers to open it in
// the app, to download the app and to copy the link, and says what to do where the app
// does not open. On a computer it draws the link of a community as a QR code for the
// phone. Nothing leaves the browser: the page sends no request of its own, and the
// identifiers after "#" never reach the website.

import { LINK_SCHEME, WEBSITE_DOMAIN } from "../../shared/constants.ts";
import { type ParsedLink, parseWebLink } from "./links.ts";
import { codeBox, codePath, qrCode } from "./qr.ts";
import { DOWNLOAD_PATH, HOME_PATH, LANDING, LANG_TAG, pickLanguage } from "./strings.ts";
import { type Device, shownIn } from "./where.ts";

/** The parts of the page's address that matter: location in the browser. */
export interface Place {
  search: string;
  hash: string;
}

/** The parts of navigator that matter. */
export interface Browser extends Device {
  languages: readonly string[];
}

/** An app that opens takes the page's place well within this time. */
export const OPENS_WITHIN_MS = 2500;

function element(doc: Document, id: string): HTMLElement {
  const found = doc.getElementById(id);
  if (found === null) {
    throw new Error(`the page has no #${id}`);
  }
  return found;
}

/** Shows the QR code of a text, or none; returns whether there is one to see. */
function drawCode(code: HTMLElement, label: string, text: string | null): boolean {
  const squares = text === null ? null : qrCode(text);
  const drawing = code.querySelector("svg");
  drawing?.setAttribute("aria-label", label);
  drawing?.setAttribute("viewBox", codeBox(squares ?? []));
  drawing?.querySelector("path")?.setAttribute("d", codePath(squares ?? []));
  code.hidden = squares === null;
  return squares !== null;
}

/**
 * Fills in the page for the link it was opened with and returns how the link reads.
 * <body data-kind="u|c"> says which page this is, so the answer does not depend on the
 * host or the path this copy of the website is served at.
 */
export function renderLanding(doc: Document, place: Place, browser: Browser): ParsedLink {
  const kind = doc.body.dataset.kind === "c" ? "c" : "u";
  // The link as the app sees it on the official website.
  const address = `https://${WEBSITE_DOMAIN}/${kind}`;
  const parsed = parseWebLink(`${address}${place.search}${place.hash}`, WEBSITE_DOMAIN);
  const language = pickLanguage(browser.languages);
  const words = LANDING[language];
  const where = shownIn(browser);

  doc.documentElement.lang = LANG_TAG[language];
  const title = element(doc, "title");
  const text = element(doc, "text");
  const subject = element(doc, "subject");
  const first = element(doc, "first");
  const open = element(doc, "open") as HTMLAnchorElement;
  const download = element(doc, "download") as HTMLAnchorElement;
  const copy = element(doc, "copy");
  const note = element(doc, "note");
  const link = element(doc, "link");

  const valid = parsed.result === "valid";
  if (valid) {
    const isUser = parsed.kind === "user";
    title.textContent = isUser ? words.userTitle : words.communityTitle;
    text.textContent = isUser ? words.userText : words.communityText;
    subject.textContent = isUser ? parsed.fields.user_id : parsed.fields.server_name;
    open.href = `${LINK_SCHEME}://${kind}${place.hash}`;
  } else {
    title.textContent = words.invalidTitle;
    text.textContent = words.invalidText;
    subject.textContent = "";
    open.removeAttribute("href");
  }
  subject.hidden = !valid;
  // What is copied; it shows when the browser does not let the page do that.
  link.textContent = valid ? `${address}${place.hash}` : "";
  link.hidden = true;
  // Never the code of an account: scanned in the app's check in person, it would vouch
  // for an account that only the sender of the link says is somebody's.
  const forPhone = valid && parsed.kind === "community" && where === "computer";
  const coded = drawCode(element(doc, "code"), words.code, forPhone ? link.textContent : null);
  first.textContent = valid && where !== "browser" ? words.first[where] : "";
  if (coded) {
    first.textContent = words.scan;
  }
  first.hidden = first.textContent === "";
  open.textContent = words.open;
  // Where it is certain that nothing would happen, there is no button for it.
  open.hidden = !valid || where === "wechat" || where === "computer";
  copy.textContent = words.copy;
  copy.hidden = !valid;
  note.textContent = valid && (where === "browser" || where === "computer") ? words.noApp : "";
  note.className = "note";
  (element(doc, "home") as HTMLAnchorElement).href = HOME_PATH[language];
  download.href = DOWNLOAD_PATH[language];
  download.textContent = words.download;
  doc.title = title.textContent;
  doc.body.dataset.result = parsed.result;
  return parsed;
}

/** Copies the way browsers did before there was a clipboard for pages. */
function copySelected(doc: Document, text: string): boolean {
  const field = doc.createElement("textarea");
  field.className = "unseen";
  field.readOnly = true;
  field.value = text;
  doc.body.append(field);
  field.focus({ preventScroll: true });
  field.select();
  try {
    return doc.execCommand("copy");
  } catch {
    return false;
  } finally {
    field.remove();
  }
}

/** Whether the text is on the clipboard now. */
async function copyText(win: Window, text: string): Promise<boolean> {
  try {
    await win.navigator.clipboard.writeText(text);
    return true;
  } catch {
    // Older browsers and the web views of many apps have no such clipboard or refuse it.
    return copySelected(win.document, text);
  }
}

/**
 * Renders the page, now and again whenever only the part after "#" changes, and answers
 * the buttons.
 */
export function startLanding(win: Window): void {
  const doc = win.document;
  const words = LANDING[pickLanguage(win.navigator.languages)];
  const note = element(doc, "note");
  const copy = element(doc, "copy");
  const link = element(doc, "link");
  let waiting: number | undefined;
  const stopWaiting = () => win.clearTimeout(waiting);
  /** What to do next, as easy to see as what to do first. */
  const say = (text: string) => {
    note.textContent = text;
    note.className = "first";
  };
  const render = () => {
    stopWaiting();
    renderLanding(doc, win.location, win.navigator);
  };
  render();
  win.addEventListener("hashchange", render);

  // A page cannot ask whether an app is installed, or hear that none opened: it can
  // only see that it is still there.
  element(doc, "open").addEventListener("click", () => {
    stopWaiting();
    waiting = win.setTimeout(() => say(words.stuck), OPENS_WITHIN_MS);
  });
  doc.addEventListener("visibilitychange", () => {
    if (doc.hidden) {
      stopWaiting();
    }
  });

  copy.addEventListener("click", async () => {
    stopWaiting();
    const copied = await copyText(win, link.textContent);
    copy.focus();
    link.hidden = copied;
    if (copied) {
      say(shownIn(win.navigator) === "computer" ? words.copiedOnComputer : words.copied);
    } else {
      say(words.copyByHand);
    }
  });
}
