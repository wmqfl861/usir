// SPDX-License-Identifier: AGPL-3.0-only
// Logging in with the one-time link that the deployer issues on the server's command
// line (`usir-admin link --name <who>`): <public_baseurl>admin/#link=<token>. The token
// sits after "#", so no server or proxy ever logs it. The page takes it out of the
// address bar and the history before anything else, then exchanges it for the session
// cookie (POST /session). The session lasts 8 hours and is not extended.

import { type AdminApi, ApiError } from "./api.ts";

/** Base64url, as the module makes it; the contract allows at most 512 characters. */
const TOKEN_RE = /^[A-Za-z0-9_-]{1,512}$/;
const LINK_PREFIX = "#link=";

export interface Session {
  /** The name the login link was issued for; the governance log records it. */
  actor: string;
  expiresTs: number;
}

/** Whether there is a login link in the address, of whatever kind. */
export function hasLink(location: Location): boolean {
  return location.hash.startsWith(LINK_PREFIX);
}

/**
 * The token of a login link in the address, removed from the address bar and the
 * history at once, whether it looks right or not. null when the address has none.
 */
export function takeLinkToken(location: Location, history: History): string | null {
  if (!hasLink(location)) {
    return null;
  }
  const token = location.hash.slice(LINK_PREFIX.length);
  history.replaceState(null, "", location.pathname + location.search);
  return TOKEN_RE.test(token) ? token : "";
}

export async function logIn(api: AdminApi, token: string): Promise<void> {
  await api.call("POST", "/session", { v: 1, link_token: token });
}

/** The current session, or null without one. */
export async function currentSession(api: AdminApi): Promise<Session | null> {
  try {
    const body = await api.call<{ actor: string; expires_ts: number }>("GET", "/session");
    return { actor: body.actor, expiresTs: body.expires_ts };
  } catch (error) {
    if (error instanceof ApiError && error.needsLogin) {
      return null;
    }
    throw error;
  }
}

/** Everybody who is logged in, the newest first (admin-auth.yaml, listAdminSessions). */
export interface OpenSessions {
  items: {
    actor: string;
    created_ts: number;
    expires_ts: number;
    /** Whether it is the one this page uses. */
    current: boolean;
  }[];
}

export const SESSIONS_PATH = "/sessions";

/** Ends every login to the backend, this one too, and voids the links made so far. */
export async function endAllSessions(api: AdminApi): Promise<void> {
  await api.call("DELETE", SESSIONS_PATH);
}

export async function logOut(api: AdminApi): Promise<void> {
  try {
    await api.call("DELETE", "/session");
  } catch (error) {
    if (!(error instanceof ApiError && error.needsLogin)) {
      throw error;
    }
  }
}
