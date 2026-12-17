// SPDX-License-Identifier: AGPL-3.0-only
// The backend's pages live below /admin/; the module answers index.html for every path
// there that is not a file, so the page routes by path with the History API.

import { DIRECTORY_PAGES, PAGES } from "./strings.ts";

export const BASE = "/admin/";

export type DirectoryPath = (typeof DIRECTORY_PAGES)[number]["path"];
export type PagePath = (typeof PAGES)[number]["path"] | DirectoryPath;

const ALL: readonly { path: PagePath; title: string }[] = [...PAGES, ...DIRECTORY_PAGES];

/** The page of a path below /admin/, or null for a path that is none of them. */
export function pageOf(pathname: string): PagePath | null {
  if (!pathname.startsWith(BASE)) {
    return null;
  }
  const rest = pathname.slice(BASE.length).replace(/\/+$/, "");
  const page = ALL.find((p) => p.path === rest);
  return page ? page.path : null;
}

export function hrefOf(page: PagePath): string {
  return BASE + page;
}

export function titleOf(page: PagePath | null): string | null {
  return ALL.find((p) => p.path === page)?.title ?? null;
}

export function isDirectoryPage(page: PagePath | null): page is DirectoryPath {
  return DIRECTORY_PAGES.some((p) => p.path === page);
}
