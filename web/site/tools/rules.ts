// SPDX-License-Identifier: AGPL-3.0-only
// How a web server serves dist/: which file answers which address, and the headers of
// every answer. tools/serve.ts follows these rules; a server in production must follow
// the same ones (README.md, "上线"), and test/rules.test.ts pins them down.
//
// The pages that work with the app are answered at their exact paths, /u, /c and
// /oidc, with no redirect to another spelling: the app registers these paths and the
// links carry everything after "#". Nothing else is guessed: /u/, /u.html and /index
// are not found.

/** Headers of every answer. The pages carry the rest of their policy themselves. */
export const HEADERS: Readonly<Record<string, string>> = {
  "Content-Security-Policy": "frame-ancestors 'none'",
  "Referrer-Policy": "no-referrer",
  "X-Content-Type-Options": "nosniff",
  "Cross-Origin-Opener-Policy": "same-origin",
};

export const HTML_TYPE = "text/html; charset=utf-8";
export const JSON_TYPE = "application/json";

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
  } else if (WELL_KNOWN.has(pathname)) {
    file = pathname.slice(1);
    type = JSON_TYPE;
  } else if (PAGE.test(pathname) && !/\/(?:index|404)$/.test(pathname)) {
    file = `${pathname.slice(1)}.html`;
  }
  return file !== null && has(file) ? { status: 200, file, type } : NOT_FOUND;
}
