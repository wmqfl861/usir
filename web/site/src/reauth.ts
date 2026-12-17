// SPDX-License-Identifier: AGPL-3.0-only
// What the account deletion page does in the browser for a second verification with
// Google or Apple (contracts/http/client-auth.yaml, reauth/start and reauth/verify):
// the nonce (contracts/formats/oidc-nonce.md, "二次验证"), the address of the provider's
// sign-in page, asked the way the web flow of contracts/formats/links.md asks
// ("第三方登录的回调"), and reading the answer the provider puts after "#", by the same
// rules as the core library.
//
// The page keeps nothing while the browser is at Google or Apple, so `state` is the
// reauth_id itself: 32 random bytes from the server, used once, and what the page needs
// when it comes back. Holding it is worth nothing without an identity token whose nonce
// was made from it, and the credential that comes out deletes nothing until the person
// has seen the account and confirmed.

import { sha256 } from "@noble/hashes/sha2.js";
import { decodeB64url, decodeSegment, encodeB64url } from "./links.ts";

export type Provider = "google" | "apple";

export const PROVIDERS: readonly Provider[] = ["google", "apple"];

/** A provider's sign-in page, and the client ID the page is registered with there. */
export interface ProviderConfig {
  clientId: string;
  authorize: string;
}

const LABEL = new TextEncoder().encode("usir:oidc-reauth:v1");
const ID_BYTES = 32;

/** The 32 bytes of a reauth_id, or null when it is not their unpadded base64url. */
export function reauthBytes(reauthId: string): Uint8Array | null {
  const bytes = decodeB64url(reauthId);
  return bytes !== null && bytes.length === ID_BYTES ? bytes : null;
}

/** base64url(SHA-256("usir:oidc-reauth:v1" ‖ reauth_id ‖ server name)). */
export function reauthNonce(reauthId: string, serverName: string): string {
  const id = reauthBytes(reauthId);
  if (id === null) {
    throw new Error("reauth_id is not 32 bytes of base64url");
  }
  const name = new TextEncoder().encode(serverName);
  const preimage = new Uint8Array(LABEL.length + id.length + name.length);
  preimage.set(LABEL);
  preimage.set(id, LABEL.length);
  preimage.set(name, LABEL.length + id.length);
  return encodeB64url(sha256(preimage));
}

/**
 * The provider's sign-in page for this verification. It answers at `redirectUri` with
 * the identity token after "#": Google with response_type=id_token and scope "openid
 * email", asked to let the person choose the account; Apple with "code id_token" in
 * the fragment and no scope (links.md says why).
 */
export function authorizeUrl(
  provider: Provider,
  config: ProviderConfig,
  redirectUri: string,
  reauthId: string,
  serverName: string,
): string {
  const url = new URL(config.authorize);
  const query = url.searchParams;
  query.set("client_id", config.clientId);
  query.set("redirect_uri", redirectUri);
  if (provider === "google") {
    query.set("response_type", "id_token");
    query.set("scope", "openid email");
    query.set("prompt", "select_account");
  } else {
    query.set("response_type", "code id_token");
    query.set("response_mode", "fragment");
  }
  query.set("nonce", reauthNonce(reauthId, serverName));
  query.set("state", reauthId);
  return url.toString();
}

export type Callback = { state: string; idToken: string } | { state: string; error: string };

const JWT = /^[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+$/;
/** RFC 6749, 4.2.2.1: %x20-21 / %x23-5B / %x5D-7E, here 1 to 128 of them. */
const OAUTH_ERROR = /^[\x20\x21\x23-\x5B\x5D-\x7E]{1,128}$/;

/**
 * The provider's answer, the text after "#" (links.md: items split at "&", empty ones
 * skipped, name and value split at the first "=", "+" a space, then strict percent
 * decoding). Null when it is not one: no state or two, a state that is not 32 bytes,
 * neither or both of id_token and error, either one twice or out of shape, or any item
 * that does not decode. Other items are not read.
 */
export function parseCallback(fragment: string): Callback | null {
  const found: Record<"state" | "id_token" | "error", string | undefined> = {
    state: undefined,
    id_token: undefined,
    error: undefined,
  };
  for (const item of fragment.split("&")) {
    if (item === "") {
      continue;
    }
    const at = item.indexOf("=");
    const name = decodeSegment((at < 0 ? item : item.slice(0, at)).replace(/\+/g, "%20"));
    const value = decodeSegment((at < 0 ? "" : item.slice(at + 1)).replace(/\+/g, "%20"));
    if (name === null || value === null) {
      return null;
    }
    if (name === "state" || name === "id_token" || name === "error") {
      if (found[name] !== undefined) {
        return null;
      }
      found[name] = value;
    }
  }
  const { state, id_token: idToken, error } = found;
  if (state === undefined || reauthBytes(state) === null) {
    return null;
  }
  if (idToken !== undefined && error === undefined && JWT.test(idToken)) {
    return { state, idToken };
  }
  if (error !== undefined && idToken === undefined && OAUTH_ERROR.test(error)) {
    return { state, error };
  }
  return null;
}
