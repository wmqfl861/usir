// SPDX-License-Identifier: AGPL-3.0-only
// The operator's announcements as admin-governance.yaml gives them, and what the page works
// out from them: their order, lengths as the module counts them, and the size every app
// downloads with server_info (client-auth.yaml, WP1).

/** admin-governance.yaml Announcement, the same object as in server_info. */
export interface Announcement {
  id: string;
  ts: number;
  title?: string;
  body: string;
  lang?: string;
}

/** The body of publishAnnouncement and updateAnnouncement. */
export interface AnnouncementFields {
  v: 1;
  body: string;
  title?: string;
  lang?: string;
}

export const MAX_ANNOUNCEMENTS = 10;
export const MAX_TITLE = 200;
export const MAX_BODY = 10_000;
/** Together, as server_info carries them: compact JSON in UTF-8. */
export const MAX_TOTAL_BYTES = 65_536;

/** Newest first by ts, then by id, as the module lists them. */
export function newestFirst(items: readonly Announcement[]): Announcement[] {
  return [...items].sort((a, b) => b.ts - a.ts || (a.id < b.id ? -1 : a.id > b.id ? 1 : 0));
}

/** Characters as the module and JSON Schema count them: code points, not UTF-16 units. */
export function lengthOf(text: string): number {
  return [...text].length;
}

/** The list as server_info carries it, in bytes; the module's count is the one that holds. */
export function sizeOf(items: readonly Announcement[]): number {
  const entries = newestFirst(items).map(({ id, ts, title, body, lang }) => ({
    id,
    ts,
    ...(title === undefined ? {} : { title }),
    body,
    ...(lang === undefined ? {} : { lang }),
  }));
  return new TextEncoder().encode(JSON.stringify(entries)).length;
}

/**
 * What the form sends: title and body trimmed, title and lang left out when empty; null
 * when there is no body.
 */
export function fieldsOf(title: string, body: string, lang: string): AnnouncementFields | null {
  const text = body.trim();
  if (text === "") {
    return null;
  }
  const heading = title.trim();
  return {
    v: 1,
    body: text,
    ...(heading === "" ? {} : { title: heading }),
    ...(lang === "" ? {} : { lang }),
  };
}
