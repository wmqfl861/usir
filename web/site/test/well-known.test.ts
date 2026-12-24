// @vitest-environment node
// SPDX-License-Identifier: AGPL-3.0-only
// The association files: one for each platform whose value is in contracts/constants.yaml
// (WP9 puts the certificates and the Team ID there), with the whole paths /u, /c and
// /oidc only.

import { describe, expect, it } from "vitest";
import * as constants from "../../shared/constants.ts";
import { APP_PATHS, associationFromConstants, wellKnownFiles } from "../tools/well-known.ts";

const CERT = Array(32).fill("AB").join(":");

describe("associationFromConstants", () => {
  it("takes what the constants have, for one file each", () => {
    const association = associationFromConstants(constants);
    expect(association.appId).toBe(constants.APP_ID);
    expect([...wellKnownFiles(association).keys()]).toEqual([
      ...("ANDROID_CERT_SHA256" in constants ? [".well-known/assetlinks.json"] : []),
      ...("APPLE_TEAM_ID" in constants ? [".well-known/apple-app-site-association"] : []),
    ]);
  });

  it("takes the app ID alone, for no file", () => {
    const association = associationFromConstants({ APP_ID: "org.usir.app" });
    expect(association).toEqual({
      appId: "org.usir.app",
      androidCertSha256: [],
      appleTeamId: null,
    });
    expect(wellKnownFiles(association).size).toBe(0);
  });

  it("takes the certificates and the Team ID once they are there", () => {
    expect(
      associationFromConstants({
        APP_ID: "org.usir.app",
        ANDROID_CERT_SHA256: [CERT],
        APPLE_TEAM_ID: "ABCDE12345",
      }),
    ).toEqual({ appId: "org.usir.app", androidCertSha256: [CERT], appleTeamId: "ABCDE12345" });
  });

  it.each([
    [{ APP_ID: "Org.Usir" }, "APP_ID"],
    [{ APP_ID: "org.usir.app", ANDROID_CERT_SHA256: "AB" }, "ANDROID_CERT_SHA256"],
    [{ APP_ID: "org.usir.app", ANDROID_CERT_SHA256: [CERT.toLowerCase()] }, "ANDROID_CERT_SHA256"],
    [{ APP_ID: "org.usir.app", ANDROID_CERT_SHA256: [CERT.slice(3)] }, "ANDROID_CERT_SHA256"],
    [{ APP_ID: "org.usir.app", APPLE_TEAM_ID: "abcde12345" }, "APPLE_TEAM_ID"],
    [{ APP_ID: "org.usir.app", APPLE_TEAM_ID: "ABCDE1234" }, "APPLE_TEAM_ID"],
  ])("refuses %j", (values, name) => {
    expect(() => associationFromConstants(values)).toThrow(name);
  });
});

describe("wellKnownFiles", () => {
  const files = wellKnownFiles({
    appId: "org.usir.app",
    androidCertSha256: [CERT],
    appleTeamId: "ABCDE12345",
  });

  it("names the Android app by its package and certificates only", () => {
    expect(JSON.parse(files.get(".well-known/assetlinks.json") ?? "")).toEqual([
      {
        relation: ["delegate_permission/common.handle_all_urls"],
        target: {
          namespace: "android_app",
          package_name: "org.usir.app",
          sha256_cert_fingerprints: [CERT],
        },
      },
    ]);
  });

  it("gives iOS the three whole paths, no wildcards", () => {
    expect(APP_PATHS).toEqual(["/u", "/c", "/oidc"]);
    expect(JSON.parse(files.get(".well-known/apple-app-site-association") ?? "")).toEqual({
      applinks: {
        details: [
          {
            appIDs: ["ABCDE12345.org.usir.app"],
            components: [{ "/": "/u" }, { "/": "/c" }, { "/": "/oidc" }],
          },
        ],
      },
    });
    expect(files.get(".well-known/apple-app-site-association")).not.toMatch(/[*?]/);
  });

  it("builds only what has its values", () => {
    expect([
      ...wellKnownFiles({
        appId: "org.usir.app",
        androidCertSha256: [CERT],
        appleTeamId: null,
      }).keys(),
    ]).toEqual([".well-known/assetlinks.json"]);
    expect([
      ...wellKnownFiles({
        appId: "org.usir.app",
        androidCertSha256: [],
        appleTeamId: "ABCDE12345",
      }).keys(),
    ]).toEqual([".well-known/apple-app-site-association"]);
  });
});
