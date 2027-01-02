// SPDX-License-Identifier: AGPL-3.0-only
// What somebody reads on a page that its script has filled in.

/** The texts that the page shows, its title first; the one without JavaScript is left out. */
export function readable(doc: Document): string {
  const shown = [...doc.querySelectorAll("body *")]
    .filter((element) => element.closest("noscript, [hidden]") === null)
    .flatMap((element) => [...element.childNodes].filter((node) => node.nodeType === 3));
  return [doc.title, ...shown.map((node) => node.textContent?.trim())].filter(Boolean).join("\n");
}

/** Chinese characters, other than in the name of the app. */
export const CHINESE = /(?<!U)\p{Script=Han}/u;
