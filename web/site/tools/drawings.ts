// SPDX-License-Identifier: AGPL-3.0-only
// The drawings of the website: SVG files that a page has in it, so that opening the page
// stays the one request that it makes. Nobody hears of them (aria-hidden): what they show
// is said in words next to them. And QR codes (src/qr.ts), which are drawn the same way.

import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { codeBox, codePath } from "../src/qr.ts";
import { type Html, html, raw } from "./html.ts";

// A path, not a URL: the tests that run in happy-dom have its URL, which Node refuses.
const SITE_DIR = join(dirname(fileURLToPath(import.meta.url)), "..");

/** The app's mark, which the console shows too. */
export const ICON_FILE = join(SITE_DIR, "../shared/icon.svg");

/** One of src/drawings/. */
export const drawingFile = (name: string) => join(SITE_DIR, "src/drawings", `${name}.svg`);

/** The SVG of `file` without its comments and line breaks. */
export function readDrawing(file: string): string {
  const source = readFileSync(file, "utf8");
  return source.replace(/<!--[\s\S]*?-->/g, "").replace(/\s*\n\s*/g, "");
}

/** The same as a part of a page, with `className` for the style sheet. */
export function drawing(file: string, className: string): Html {
  const start = /^<svg xmlns="[^"]*"(?: aria-hidden="true")?/;
  return raw(readDrawing(file).replace(start, `<svg class="${className}" aria-hidden="true"`));
}

/** The QR code of these squares; whoever does not see it hears `label` instead. */
export function codeDrawing(label: string, squares: readonly (readonly boolean[])[]): Html {
  return html`<svg role="img" aria-label="${label}" viewBox="${codeBox(squares)}"><path d="${codePath(squares)}"/></svg>`;
}
