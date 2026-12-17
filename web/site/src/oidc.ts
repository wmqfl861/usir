// SPDX-License-Identifier: AGPL-3.0-only
// The page /oidc (contracts/formats/links.md, "第三方登录的回调"): the sign-in services put
// their answer after "#", and the page hands all of it back to the app as
// usir://oidc#<the same text>. It takes the answer out of the address bar and the
// history first, never reads it, sends it anywhere or writes it down; the app checks
// state and ignores answers to sign-ins it did not start.

import { LINK_SCHEME } from "../../shared/constants.ts";
import { LANG_TAG, OIDC, pickLanguage } from "./strings.ts";

export interface Place {
  pathname: string;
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
 * Removes the fragment from the address, then opens the app with it. Returns the app's
 * link, or null when there was nothing to hand back. The button stays on the page for
 * when the system does not open the app by itself.
 */
export function handBack(
  doc: Document,
  place: Place,
  history: Pick<History, "replaceState">,
  open: (url: string) => void,
  preferences: readonly string[],
): string | null {
  const fragment = place.hash.startsWith("#") ? place.hash.slice(1) : "";
  history.replaceState(null, "", `${place.pathname}${place.search}`);

  const language = pickLanguage(preferences);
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
  const target = `${LINK_SCHEME}://oidc#${fragment}`;
  title.textContent = words.title;
  text.textContent = words.text;
  button.textContent = words.open;
  button.href = target;
  button.hidden = false;
  doc.title = words.title;
  open(target);
  return target;
}
