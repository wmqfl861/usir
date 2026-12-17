// SPDX-License-Identifier: AGPL-3.0-only
// What a build of the website is for: the server whose accounts the deletion page
// deletes, the origin of its client API, and the client IDs the page asks Google and
// Apple to sign in for. They come from the environment (README.md, "构建"); a value
// that is wrong stops the build rather than reaching a page.
//
//   USIR_SITE_SERVER_NAME        the server name (default: OFFICIAL_SERVER_NAME)
//   USIR_SITE_API                its client API, an origin (default: https://<server name>)
//   USIR_SITE_GOOGLE_CLIENT_ID   Google's web client ID; without it, no Google button
//   USIR_SITE_GOOGLE_AUTHORIZE   Google's sign-in page (default: AUTHORIZE.google)
//   USIR_SITE_APPLE_CLIENT_ID    Apple's Services ID; without it, no Apple button
//   USIR_SITE_APPLE_AUTHORIZE    Apple's sign-in page (default: AUTHORIZE.apple)
//
// Every address is https, or http on this machine for the development environment.

import { OFFICIAL_SERVER_NAME } from "../../shared/constants.ts";
import { isServerName } from "../src/links.ts";
import type { Provider, ProviderConfig } from "../src/reauth.ts";

export interface SiteConfig {
  serverName: string;
  /** An origin: scheme, host and port, no path. */
  api: string;
  google?: ProviderConfig;
  apple?: ProviderConfig;
}

/** The providers' sign-in pages (their OpenID Connect authorization endpoints). */
export const AUTHORIZE: Readonly<Record<Provider, string>> = {
  google: "https://accounts.google.com/o/oauth2/v2/auth",
  apple: "https://appleid.apple.com/auth/authorize",
};

export class ConfigError extends Error {
  override name = "ConfigError";
}

const LOOPBACK = new Set(["127.0.0.1", "localhost", "[::1]"]);
const CLIENT_ID = /^[A-Za-z0-9._-]{1,200}$/;

function webUrl(name: string, text: string): URL {
  let url: URL;
  try {
    url = new URL(text);
  } catch {
    throw new ConfigError(`${name} is not a URL`);
  }
  const local = url.protocol === "http:" && LOOPBACK.has(url.hostname);
  if (url.protocol !== "https:" && !local) {
    throw new ConfigError(`${name} must be https, or http on this machine`);
  }
  if (url.username !== "" || url.password !== "" || url.search !== "" || url.hash !== "") {
    throw new ConfigError(`${name} must have no user, query or fragment`);
  }
  return url;
}

/** A value that is unset or empty counts as unset. */
function read(env: Readonly<Record<string, string | undefined>>, name: string): string | null {
  const value = env[name];
  return value === undefined || value === "" ? null : value;
}

export function configFromEnv(env: Readonly<Record<string, string | undefined>>): SiteConfig {
  const serverName = read(env, "USIR_SITE_SERVER_NAME") ?? OFFICIAL_SERVER_NAME;
  if (!isServerName(serverName)) {
    throw new ConfigError("USIR_SITE_SERVER_NAME is not a server name");
  }
  const api = webUrl("USIR_SITE_API", read(env, "USIR_SITE_API") ?? `https://${serverName}`);
  if (api.pathname !== "/") {
    throw new ConfigError("USIR_SITE_API is an origin, with no path");
  }
  const config: SiteConfig = { serverName, api: api.origin };
  for (const provider of ["google", "apple"] as const) {
    const prefix = `USIR_SITE_${provider.toUpperCase()}`;
    const clientId = read(env, `${prefix}_CLIENT_ID`);
    const authorize = read(env, `${prefix}_AUTHORIZE`);
    if (clientId === null) {
      if (authorize !== null) {
        throw new ConfigError(`${prefix}_AUTHORIZE without ${prefix}_CLIENT_ID`);
      }
      continue;
    }
    if (!CLIENT_ID.test(clientId)) {
      throw new ConfigError(`${prefix}_CLIENT_ID is not a client ID`);
    }
    const url = webUrl(`${prefix}_AUTHORIZE`, authorize ?? AUTHORIZE[provider]);
    config[provider] = { clientId, authorize: url.toString() };
  }
  return config;
}

/** The official website, before any value is set. */
export const DEFAULT_CONFIG: SiteConfig = configFromEnv({});
