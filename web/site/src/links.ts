// SPDX-License-Identifier: AGPL-3.0-only
// Reading user and community links (contracts/formats/links.md, "解析"). The website's
// pages /u and /c must reach the same answer as the core library's open_link, so this
// follows the order of the format exactly; test/links.test.ts runs every vector of
// contracts/testvectors/links/links.json marked "web". The website reads only these two
// kinds: anything else, its own /oidc links included, is not_a_usir_link here (the /oidc
// page hands its fragment back to the app unread). A key identity's user link has a
// third segment, its current key; any other account's has two. Server names are in
// lower case only (account-id.md).

/** The whole link, in UTF-8, may not be longer. */
export const MAX_LINK_BYTES = 8192;
/** Matrix: a user ID or a server name is at most 255 characters. */
const MAX_ID_CHARS = 255;
const KEY_BYTES = 32;

const WEB_KINDS: Readonly<Record<string, "user" | "community">> = {
  "/u": "user",
  "/c": "community",
};

/** May stand unencoded in a fragment (RFC 3986: pchar, "/" and "?"). */
const FRAGMENT_CHAR = /^[A-Za-z0-9\-._~!$&'()*+,;=:@/?]$/;
const HEX_PAIR = /^[0-9A-Fa-f]{2}$/;
const LOCALPART = /^[a-z0-9._=/+-]+$/;
/** The localpart of a key identity (account-id.md): its user link carries the current key. */
const KEY_IDENTITY = /^k[a-z2-7]{32}$/;
/** Lower case only (account-id.md): one way to write each server. */
const SERVER_NAME = /^(?:[a-z0-9.-]+|\[[0-9a-f:.]+\])(?::[0-9]{1,5})?$/;
/**
 * Taken off both ends before anything else ("解析" step 0): tab, line feed, form feed,
 * carriage return and space. Any other white space stays and makes the link malformed.
 */
const AROUND = new Set(["\t", "\n", "\f", "\r", " "]);
const SPACE_ID = /^![A-Za-z0-9_-]{43}$/;
const B64URL = /^[A-Za-z0-9_-]*$/;

export type LinkReason = "not_a_usir_link" | "too_long" | "malformed";

/** A user link's fields; current_key only for a key identity, which always has one. */
export interface UserFields {
  user_id: string;
  master_key: string;
  current_key?: string;
}

export type ParsedLink =
  | { result: "valid"; kind: "user"; fields: UserFields }
  | { result: "valid"; kind: "community"; fields: { server_name: string; space_id: string } }
  | { result: LinkReason };

const utf8 = new TextEncoder();
/**
 * Strict UTF-8 that keeps a byte order mark: a decoder drops a leading U+FEFF unless told
 * not to, which would read a segment the core library refuses (the segment then fails its
 * own check, as in Rust and the reference).
 */
const strictUtf8 = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true });

/** ASCII letters only, the way the format compares schemes and host names. */
function asciiLower(text: string): string {
  return text.replace(/[A-Z]/g, (c) => c.toLowerCase());
}

/**
 * The link without the white space of AROUND at its ends, one step from each end: a
 * regular expression that tries every position of a long run inside the link takes time
 * that grows with the square of its length.
 */
function trimAround(text: string): string {
  let start = 0;
  let end = text.length;
  while (start < end && AROUND.has(text.charAt(start))) {
    start += 1;
  }
  while (end > start && AROUND.has(text.charAt(end - 1))) {
    end -= 1;
  }
  return text.slice(start, end);
}

/** Splits at the first separator, like Python's str.partition. */
function partition(text: string, separator: string): [string, boolean, string] {
  const at = text.indexOf(separator);
  return at < 0 ? [text, false, ""] : [text.slice(0, at), true, text.slice(at + separator.length)];
}

/**
 * One segment after the "#": %XX in either case, otherwise only the characters a fragment
 * may hold; the bytes must be UTF-8. Null when any of that fails.
 */
export function decodeSegment(text: string): string | null {
  const bytes: number[] = [];
  for (let i = 0; i < text.length; ) {
    const c = text.charAt(i);
    if (c === "%") {
      const pair = text.slice(i + 1, i + 3);
      if (!HEX_PAIR.test(pair)) {
        return null;
      }
      bytes.push(Number.parseInt(pair, 16));
      i += 3;
      continue;
    }
    if (!FRAGMENT_CHAR.test(c)) {
      return null;
    }
    bytes.push(c.charCodeAt(0));
    i += 1;
  }
  try {
    return strictUtf8.decode(new Uint8Array(bytes));
  } catch {
    return null;
  }
}

/** Unpadded base64url, decoded strictly: the decoded bytes must encode back to the text. */
export function decodeB64url(text: string): Uint8Array | null {
  if (!B64URL.test(text) || text.length % 4 === 1) {
    return null;
  }
  const standard = text.replace(/-/g, "+").replace(/_/g, "/");
  const binary = atob(standard + "=".repeat((4 - (standard.length % 4)) % 4));
  const bytes = Uint8Array.from(binary, (c) => c.charCodeAt(0));
  const again = btoa(binary).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
  return again === text ? bytes : null;
}

/** Base64url without padding, as the APIs write bytes. */
export function encodeB64url(bytes: Uint8Array): string {
  return btoa(String.fromCharCode(...bytes))
    .replace(/\+/g, "-")
    .replace(/\//g, "_")
    .replace(/=+$/, "");
}

export function isServerName(text: string): boolean {
  return text.length <= MAX_ID_CHARS && SERVER_NAME.test(text);
}

/** A Matrix user ID: "@", a localpart of [a-z0-9._=/+-], ":", a server name, at most 255 characters. */
export function isUserId(text: string): boolean {
  if (text.length > MAX_ID_CHARS || !text.startsWith("@")) {
    return false;
  }
  const [localpart, colon, serverName] = partition(text.slice(1), ":");
  return colon && LOCALPART.test(localpart) && isServerName(serverName);
}

/** A user ID in the form of a key identity, whose user link has three segments. */
export function isKeyIdentity(userId: string): boolean {
  return isUserId(userId) && KEY_IDENTITY.test(partition(userId.slice(1), ":")[0]);
}

function isKey(text: string): boolean {
  return decodeB64url(text)?.length === KEY_BYTES;
}

/** The user link's segments, decoded: two, or three for a key identity. */
function userLink(segments: readonly string[]): ParsedLink {
  const [userId, masterKey, currentKey] = segments;
  if (userId === undefined || masterKey === undefined || !isUserId(userId)) {
    return { result: "malformed" };
  }
  const keyIdentity = isKeyIdentity(userId);
  if (segments.length !== (keyIdentity ? 3 : 2) || !segments.slice(1).every(isKey)) {
    return { result: "malformed" };
  }
  const fields: UserFields = { user_id: userId, master_key: masterKey };
  if (keyIdentity && currentKey !== undefined) {
    fields.current_key = currentKey;
  }
  return { result: "valid", kind: "user", fields };
}

/** The kind of a website link and what follows its "#" (null without one). */
function webKind(
  link: string,
  domain: string,
): [kind: "user" | "community", fragment: string | null] | null {
  const [before, hashMark, fragment] = partition(link, "#");
  const [base] = partition(before, "?");
  const [scheme, separator, rest] = partition(base, "://");
  if (!separator || asciiLower(scheme) !== "https") {
    return null;
  }
  const slash = rest.indexOf("/");
  const host = slash < 0 ? rest : rest.slice(0, slash);
  const path = slash < 0 ? "" : rest.slice(slash);
  const kind = Object.hasOwn(WEB_KINDS, path) ? WEB_KINDS[path] : undefined;
  if (asciiLower(host) !== asciiLower(domain) || kind === undefined) {
    return null;
  }
  return [kind, hashMark ? fragment : null];
}

/** A user or community link of the website on `domain`, or the reason it is not one. */
export function parseWebLink(link: string, domain: string): ParsedLink {
  const trimmed = trimAround(link);
  if (utf8.encode(trimmed).length > MAX_LINK_BYTES) {
    return { result: "too_long" };
  }
  const found = webKind(trimmed, domain);
  if (found === null) {
    return { result: "not_a_usir_link" };
  }
  const [kind, fragment] = found;
  if (!fragment) {
    return { result: "malformed" };
  }
  const decoded = fragment.split("/").map(decodeSegment);
  const segments = decoded.filter((s) => s !== null);
  if (segments.length !== decoded.length) {
    return { result: "malformed" };
  }
  if (kind === "user") {
    return userLink(segments);
  }
  const [serverName, spaceId] = segments;
  return segments.length === 2 &&
    serverName !== undefined &&
    spaceId !== undefined &&
    isServerName(serverName) &&
    SPACE_ID.test(spaceId)
    ? { result: "valid", kind, fields: { server_name: serverName, space_id: spaceId } }
    : { result: "malformed" };
}
