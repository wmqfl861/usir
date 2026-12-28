// SPDX-License-Identifier: AGPL-3.0-only
// How a web server serves dist/: which file answers which address, and the headers of
// every answer. tools/serve.ts follows these rules, and so does the ingress proxy of the
// official server (server/deploy/ingress/website.caddy); test/rules.test.ts pins them
// down and compares the two.
//
// The pages that work with the app are answered at their exact paths, /u, /c and
// /oidc, with no redirect to another spelling: the app registers these paths and the
// links carry everything after "#". Nothing else is guessed: /u/, /u.html and /index
// are not found.

/**
 * Headers of every answer. The pages carry the rest of their policy themselves. A browser
 * that has been here does not ask over plain HTTP again for a year, where anybody on the
 * way could answer; over plain HTTP, as on a developer's machine, it ignores that header.
 * It asks each time whether a page has changed: who opens the rules or the announcements
 * sees them as they are now, and the app gets the list of versions of now.
 */
export const HEADERS: Readonly<Record<string, string>> = {
  "Strict-Transport-Security": "max-age=31536000",
  "Content-Security-Policy": "frame-ancestors 'none'",
  "Referrer-Policy": "no-referrer",
  "X-Content-Type-Options": "nosniff",
  "Cross-Origin-Opener-Policy": "same-origin",
  "Cache-Control": "no-cache",
};

/**
 * What some pages' answers carry besides, or instead. No copy is kept of the pages that
 * hold something of the reader's own while they are open: the callback page the sign-in
 * answer, the deletion page an address, a code and an account.
 *
 * The callback page's policy stands in its header too (contracts/formats/links.md,
 * "回调页的要求"). This one names no hashes, so that it stays the same from build to build:
 * it lets in what is written in the page and nothing from elsewhere, and the page's own
 * policy, in force at the same time, narrows that to the one script and style of the
 * build.
 */
const PAGE_HEADERS: Readonly<Record<string, Readonly<Record<string, string>>>> = {
  "oidc.html": {
    "Content-Security-Policy":
      "default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; img-src data:; base-uri 'none'; form-action 'none'; frame-ancestors 'none'",
    "Cache-Control": "no-store",
  },
  "delete-account.html": { "Cache-Control": "no-store" },
  "en/delete-account.html": { "Cache-Control": "no-store" },
};

export const HTML_TYPE = "text/html; charset=utf-8";
export const JSON_TYPE = "application/json";
export const PACKAGE_TYPE = "application/vnd.android.package-archive";
export const PNG_TYPE = "image/png";

/**
 * The signed list of Android versions. The app looks for it at this address for good, as
 * the address is part of every version (contracts/formats/android-release.md).
 */
export const LIST_FILE = "android/release.json";
/** The Android packages, when they are on the website itself. */
export const PACKAGE_FILE = /^android\/usir-[0-9A-Za-z][0-9A-Za-z.-]*\.apk$/;

/** The picture next to a link to this website in a chat (tools/pages.ts). No page has it. */
export const PREVIEW_FILE = "preview.png";

/** The files the app association needs, served as JSON. */
const WELL_KNOWN = new Set([
  "/.well-known/assetlinks.json",
  "/.well-known/apple-app-site-association",
]);

const PAGE = /^\/(?:en\/)?[a-z0-9]+(?:-[a-z0-9]+)*$/;

export interface Answer {
  status: 200 | 404;
  /** The file under dist/. */
  file: string;
  type: string;
}

export const NOT_FOUND: Answer = { status: 404, file: "404.html", type: HTML_TYPE };

/** The headers an answer carries, but for its type and length. */
export function headersOf(answer: Answer): Readonly<Record<string, string>> {
  return { ...HEADERS, ...PAGE_HEADERS[answer.file] };
}

/**
 * The answer to a GET of `pathname` (as sent, not percent-decoded), given the files
 * dist/ has.
 */
export function resolve(pathname: string, has: (file: string) => boolean): Answer {
  let file: string | null = null;
  let type = HTML_TYPE;
  if (pathname === "/") {
    file = "index.html";
  } else if (pathname === "/en" || pathname === "/en/") {
    file = "en/index.html";
  } else if (WELL_KNOWN.has(pathname) || pathname === `/${LIST_FILE}`) {
    file = pathname.slice(1);
    type = JSON_TYPE;
  } else if (PACKAGE_FILE.test(pathname.slice(1))) {
    file = pathname.slice(1);
    type = PACKAGE_TYPE;
  } else if (pathname === `/${PREVIEW_FILE}`) {
    file = PREVIEW_FILE;
    type = PNG_TYPE;
  } else if (PAGE.test(pathname) && !/\/(?:index|404)$/.test(pathname)) {
    file = `${pathname.slice(1)}.html`;
  }
  return file !== null && has(file) ? { status: 200, file, type } : NOT_FOUND;
}
