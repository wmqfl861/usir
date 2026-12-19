// SPDX-License-Identifier: AGPL-3.0-only
// Reading user and community links (contracts/formats/links.md, "解析"). The website's
// pages /u and /c must reach the same answer as the core library's open_link, so this
// follows the order of the format exactly; test/links.test.ts runs every vector of
// contracts/testvectors/links/links.json marked "web". The website reads only these two
// kinds: anything else, its own /oidc links included, is not_a_usir_link here (the /oidc
// page hands its fragment back to the app unread).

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
const SERVER_NAME = /^(?:[A-Za-z0-9.-]+|\[[0-9A-Fa-f:.]+\])(?::[0-9]{1,5})?$/;
const SPACE_ID = /^![A-Za-z0-9_-]{43}$/;
const B64URL = /^[A-Za-z0-9_-]*$/;

export type LinkReason = "not_a_usir_link" | "too_long" | "malformed";

export type ParsedLink =
  | { result: "valid"; kind: "user"; fields: { user_id: string; master_key: string } }
  | { result: "valid"; kind: "community"; fields: { server_name: string; space_id: string } }
  | { result: LinkReason };

const utf8 = new TextEncoder();
const strictUtf8 = new TextDecoder("utf-8", { fatal: true });

/** ASCII letters only, the way the format compares schemes and host names. */
function asciiLower(text: string): string {
  return text.replace(/[A-Z]/g, (c) => c.toLowerCase());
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

function isKey(text: string): boolean {
  return decodeB64url(text)?.length === KEY_BYTES;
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
  if (utf8.encode(link).length > MAX_LINK_BYTES) {
    return { result: "too_long" };
  }
  const found = webKind(link, domain);
  if (found === null) {
    return { result: "not_a_usir_link" };
  }
  const [kind, fragment] = found;
  if (!fragment) {
    return { result: "malformed" };
  }
  const segments = fragment.split("/").map(decodeSegment);
  if (segments.length !== 2) {
    return { result: "malformed" };
  }
  const [first, second] = segments;
  if (first == null || second == null) {
    return { result: "malformed" };
  }
  if (kind === "user") {
    return isUserId(first) && isKey(second)
      ? { result: "valid", kind, fields: { user_id: first, master_key: second } }
      : { result: "malformed" };
  }
  return isServerName(first) && SPACE_ID.test(second)
    ? { result: "valid", kind, fields: { server_name: first, space_id: second } }
    : { result: "malformed" };
}
