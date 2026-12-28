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
// Every address is https, or http on this machine for the development environment. What
// the download page offers comes from here too; without it, the page says that there is
// nothing yet:
//
//   USIR_SITE_APP_STORE_ID       the app's number in Apple's App Store
//   USIR_SITE_GOOGLE_PLAY        "yes" once the app is on Google Play
//   USIR_SITE_ANDROID_RELEASE    a file: the signed list of versions (tools/release.ts)
//   USIR_SITE_ANDROID_PACKAGE    a file: the package that the list names
//
// And so does what the guide for people with a server of their own says about checking
// the installer; without it, that part is not there:
//
//   USIR_SITE_SERVER_RELEASE     a file: the signed list of the release of the server that
//                                this website comes with (tools/server-release.ts)

import { APP_ID, OFFICIAL_SERVER_NAME } from "../../shared/constants.ts";
import { isServerName } from "../src/links.ts";
import type { Provider, ProviderConfig } from "../src/reauth.ts";
import type { SiteFacts } from "./facts.ts";
import { type AndroidFiles, readAndroidFiles } from "./release.ts";
import { readServerReleaseFile, type ServerRelease } from "./server-release.ts";

export interface SiteConfig {
  serverName: string;
  /** An origin: scheme, host and port, no path. */
  api: string;
  google?: ProviderConfig;
  apple?: ProviderConfig;
  /** What the download page offers; nothing yet without it. */
  downloads?: Downloads;
  /** The signed release of the server that install.sh can be compared with. */
  serverRelease?: ServerRelease;
  /** Who runs the official server and the like; those of content/facts.json without it. */
  facts?: SiteFacts;
}

export interface Downloads {
  /** The app's page in the App Store. */
  appStore?: string;
  /** The app's page on Google Play. */
  googlePlay?: string;
  android?: AndroidFiles;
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
const APP_STORE_ID = /^[1-9][0-9]{5,14}$/;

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
  const downloads = storesFromEnv(env);
  if (Object.keys(downloads).length > 0) {
    config.downloads = downloads;
  }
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

function storesFromEnv(env: Readonly<Record<string, string | undefined>>): Downloads {
  const downloads: Downloads = {};
  const appStoreId = read(env, "USIR_SITE_APP_STORE_ID");
  if (appStoreId !== null) {
    if (!APP_STORE_ID.test(appStoreId)) {
      throw new ConfigError("USIR_SITE_APP_STORE_ID is not a number of the App Store");
    }
    downloads.appStore = `https://apps.apple.com/app/id${appStoreId}`;
  }
  const googlePlay = read(env, "USIR_SITE_GOOGLE_PLAY");
  if (googlePlay !== null) {
    if (googlePlay !== "yes") {
      throw new ConfigError('USIR_SITE_GOOGLE_PLAY is "yes" or not set');
    }
    downloads.googlePlay = `https://play.google.com/store/apps/details?id=${APP_ID}`;
  }
  return downloads;
}

/** The version list and the package, checked with the release key; null without them. */
export async function androidFromEnv(
  env: Readonly<Record<string, string | undefined>>,
  releaseKey: unknown,
): Promise<AndroidFiles | null> {
  const list = read(env, "USIR_SITE_ANDROID_RELEASE");
  const file = read(env, "USIR_SITE_ANDROID_PACKAGE");
  if (list === null && file === null) {
    return null;
  }
  if (list === null || file === null) {
    throw new ConfigError(
      "USIR_SITE_ANDROID_RELEASE and USIR_SITE_ANDROID_PACKAGE go together: the list and its package",
    );
  }
  if (typeof releaseKey !== "string") {
    throw new ConfigError("contracts/constants.yaml has no android_release_key to check the list");
  }
  return readAndroidFiles(list, file, releaseKey);
}

/** The release of the server, checked with the project's keys; null without its list. */
export async function serverReleaseFromEnv(
  env: Readonly<Record<string, string | undefined>>,
  releaseKeys: unknown,
): Promise<ServerRelease | null> {
  const list = read(env, "USIR_SITE_SERVER_RELEASE");
  if (list === null) {
    return null;
  }
  if (!Array.isArray(releaseKeys) || releaseKeys.length === 0) {
    throw new ConfigError("contracts/constants.yaml has no server_release_keys to check the list");
  }
  return readServerReleaseFile(list, releaseKeys);
}

/** The official website, before any value is set. */
export const DEFAULT_CONFIG: SiteConfig = configFromEnv({});
