// SPDX-License-Identifier: AGPL-3.0-only
// The backend's pages live below /admin/; the module answers index.html for every path
// there that is not a file, so the page routes by path with the History API.

import { PAGES } from "./strings.ts";

export const BASE = "/admin/";

export type PagePath = (typeof PAGES)[number]["path"];

/** The page of a path below /admin/, or null for a path that is none of them. */
export function pageOf(pathname: string): PagePath | null {
  if (!pathname.startsWith(BASE)) {
    return null;
  }
  const rest = pathname.slice(BASE.length).replace(/\/+$/, "");
  const page = PAGES.find((p) => p.path === rest);
  return page ? page.path : null;
}

export function hrefOf(page: PagePath): string {
  return BASE + page;
}
