// SPDX-License-Identifier: AGPL-3.0-only
// The files under /.well-known/ that let a phone hand the website's /u, /c and /oidc to
// the app (contracts/formats/links.md, "链接的行为"). Their values are public and come from
// contracts/constants.yaml (web/shared/constants.ts): the app ID now, the signing
// certificates' SHA-256 fingerprints and Apple's Team ID once WP9 has added them as
// android_cert_sha256 and apple_team_id. Until a value is there, its file is not built,
// so no phone is told about an app that does not exist yet.

/** The paths a phone may hand to the app: whole paths, never a prefix. */
export const APP_PATHS: readonly string[] = ["/u", "/c", "/oidc"];

export interface AppAssociation {
  /** Android package name and iOS bundle ID. */
  appId: string;
  /** SHA-256 of each certificate the Android app is signed with, as AA:BB:...: 32 pairs. */
  androidCertSha256: readonly string[];
  /** Apple's Team ID of the developer account, 10 characters. */
  appleTeamId: string | null;
}

const APP_ID = /^[a-z][a-z0-9_]*(\.[a-z][a-z0-9_]*)+$/;
const FINGERPRINT = /^[0-9A-F]{2}(:[0-9A-F]{2}){31}$/;
const TEAM_ID = /^[A-Z0-9]{10}$/;

/** What web/shared/constants.ts has, checked; absent values stay absent. */
export function associationFromConstants(
  values: Readonly<Record<string, unknown>>,
): AppAssociation {
  const appId = values.APP_ID;
  if (typeof appId !== "string" || !APP_ID.test(appId)) {
    throw new Error("APP_ID is not an application ID");
  }
  const certs = values.ANDROID_CERT_SHA256 ?? [];
  if (!Array.isArray(certs) || !certs.every((c) => typeof c === "string" && FINGERPRINT.test(c))) {
    throw new Error("ANDROID_CERT_SHA256 is not a list of SHA-256 fingerprints written AA:BB:...");
  }
  const teamId = values.APPLE_TEAM_ID ?? null;
  if (teamId !== null && (typeof teamId !== "string" || !TEAM_ID.test(teamId))) {
    throw new Error("APPLE_TEAM_ID is not 10 capital letters and digits");
  }
  return { appId, androidCertSha256: certs as string[], appleTeamId: teamId };
}

/** File under dist/ to its content. */
export function wellKnownFiles(association: AppAssociation): Map<string, string> {
  const files = new Map<string, string>();
  if (association.androidCertSha256.length > 0) {
    // The paths are limited in the app's manifest (android:path), not here.
    const statements = [
      {
        relation: ["delegate_permission/common.handle_all_urls"],
        target: {
          namespace: "android_app",
          package_name: association.appId,
          sha256_cert_fingerprints: association.androidCertSha256,
        },
      },
    ];
    files.set(".well-known/assetlinks.json", `${JSON.stringify(statements, null, 2)}\n`);
  }
  if (association.appleTeamId !== null) {
    const site = {
      applinks: {
        details: [
          {
            appIDs: [`${association.appleTeamId}.${association.appId}`],
            components: APP_PATHS.map((path) => ({ "/": path })),
          },
        ],
      },
    };
    files.set(".well-known/apple-app-site-association", `${JSON.stringify(site, null, 2)}\n`);
  }
  return files;
}
