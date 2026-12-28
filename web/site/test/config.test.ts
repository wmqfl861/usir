// @vitest-environment node
// SPDX-License-Identifier: AGPL-3.0-only
// What a build is for (tools/config.ts): the defaults of the official website, the
// development environment's values, and the values that stop a build.

import { describe, expect, it } from "vitest";
import { APP_ID, OFFICIAL_SERVER_NAME } from "../../shared/constants.ts";
import {
  AUTHORIZE,
  androidFromEnv,
  ConfigError,
  configFromEnv,
  DEFAULT_CONFIG,
} from "../tools/config.ts";

describe("the configuration of a build", () => {
  it("is the official server's client API, without Google or Apple, by default", () => {
    expect(DEFAULT_CONFIG).toEqual({
      serverName: OFFICIAL_SERVER_NAME,
      api: `https://${OFFICIAL_SERVER_NAME}`,
    });
    expect(configFromEnv({ USIR_SITE_API: "", USIR_SITE_GOOGLE_CLIENT_ID: "" })).toEqual(
      DEFAULT_CONFIG,
    );
  });

  it("takes the providers' own sign-in pages unless told otherwise", () => {
    const config = configFromEnv({
      USIR_SITE_SERVER_NAME: "chat.example.org",
      USIR_SITE_GOOGLE_CLIENT_ID: "123-abc.apps.googleusercontent.com",
      USIR_SITE_APPLE_CLIENT_ID: "org.example.web",
    });
    expect(config).toEqual({
      serverName: "chat.example.org",
      api: "https://chat.example.org",
      google: { clientId: "123-abc.apps.googleusercontent.com", authorize: AUTHORIZE.google },
      apple: { clientId: "org.example.web", authorize: AUTHORIZE.apple },
    });
  });

  it("takes the development environment's server and stand-ins on this machine", () => {
    const config = configFromEnv({
      USIR_SITE_SERVER_NAME: "hs1.usir.test",
      USIR_SITE_API: "http://127.0.0.1:8008",
      USIR_SITE_GOOGLE_CLIENT_ID: "dev-web.apps.googleusercontent.com",
      USIR_SITE_GOOGLE_AUTHORIZE: "http://127.0.0.1:8090/oidc/google/authorize",
      USIR_SITE_APPLE_CLIENT_ID: "org.usir.dev.web",
      USIR_SITE_APPLE_AUTHORIZE: "http://127.0.0.1:8090/oidc/apple/authorize",
    });
    expect(config.api).toBe("http://127.0.0.1:8008");
    expect(config.google?.authorize).toBe("http://127.0.0.1:8090/oidc/google/authorize");
    expect(config.apple?.clientId).toBe("org.usir.dev.web");
  });

  it("takes the app's pages in the stores, once it is there", () => {
    expect(configFromEnv({ USIR_SITE_APP_STORE_ID: "6451234567" }).downloads).toEqual({
      appStore: "https://apps.apple.com/app/id6451234567",
    });
    expect(configFromEnv({ USIR_SITE_GOOGLE_PLAY: "yes" }).downloads).toEqual({
      googlePlay: `https://play.google.com/store/apps/details?id=${APP_ID}`,
    });
  });

  it.each([
    [{ USIR_SITE_APP_STORE_ID: "id6451234567" }, "not a number of the App Store"],
    [{ USIR_SITE_APP_STORE_ID: "https://apps.apple.com/app/id6451234567" }, "not a number"],
    [{ USIR_SITE_GOOGLE_PLAY: "no" }, "or not set"],
    [{ USIR_SITE_SERVER_NAME: "not a name" }, "not a server name"],
    [{ USIR_SITE_API: "http://chat.example.org" }, "must be https"],
    [{ USIR_SITE_API: "https://chat.example.org/matrix" }, "no path"],
    [{ USIR_SITE_API: "https://user@chat.example.org" }, "no user"],
    [{ USIR_SITE_API: "chat.example.org" }, "not a URL"],
    [{ USIR_SITE_GOOGLE_CLIENT_ID: "a b" }, "not a client ID"],
    [{ USIR_SITE_APPLE_AUTHORIZE: "https://appleid.apple.com/auth/authorize" }, "without"],
    [
      {
        USIR_SITE_GOOGLE_CLIENT_ID: "x.apps.googleusercontent.com",
        USIR_SITE_GOOGLE_AUTHORIZE: "https://accounts.google.com/o/oauth2/v2/auth?hd=x",
      },
      "no user, query or fragment",
    ],
    [
      {
        USIR_SITE_GOOGLE_CLIENT_ID: "x.apps.googleusercontent.com",
        USIR_SITE_GOOGLE_AUTHORIZE: "http://accounts.example/auth",
      },
      "must be https",
    ],
  ])("stops at %j", (env, words) => {
    expect(() => configFromEnv(env)).toThrow(ConfigError);
    expect(() => configFromEnv(env)).toThrow(words);
  });
});

describe("the version list and the package of a build", () => {
  const list = { USIR_SITE_ANDROID_RELEASE: "/nowhere/release.json" };
  const file = { USIR_SITE_ANDROID_PACKAGE: "/nowhere/usir-1.2.0.apk" };

  it("are none by default", async () => {
    expect(await androidFromEnv({}, undefined)).toBeNull();
    expect(await androidFromEnv({ USIR_SITE_ANDROID_RELEASE: "" }, undefined)).toBeNull();
  });

  it("go together, and need the release key", async () => {
    await expect(androidFromEnv(list, "key")).rejects.toThrow("go together");
    await expect(androidFromEnv(file, "key")).rejects.toThrow("go together");
    await expect(androidFromEnv({ ...list, ...file }, undefined)).rejects.toThrow(
      "no android_release_key",
    );
    await expect(androidFromEnv({ ...list, ...file }, "key")).rejects.toThrow("ENOENT");
  });
});
