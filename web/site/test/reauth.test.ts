// @vitest-environment node
// SPDX-License-Identifier: AGPL-3.0-only
// The second verification with Google or Apple (src/reauth.ts): the nonce against the
// vectors of contracts/testvectors/oidc-nonce/reauth.json, the providers' sign-in
// addresses as contracts/formats/links.md asks for them, and the answer after "#" read
// like the core library reads it, against every callback vector of
// contracts/testvectors/links/links.json.

import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";
import { authorizeUrl, parseCallback, reauthBytes, reauthNonce } from "../src/reauth.ts";

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "../../..");
const read = (path: string) => JSON.parse(readFileSync(join(ROOT, path), "utf8"));

interface NonceCase {
  id: string;
  reauth_id: string;
  server_name: string;
  nonce: string;
  login_nonce: string;
}
const NONCES: NonceCase[] = read("contracts/testvectors/oidc-nonce/reauth.json").cases;

interface LinkCase {
  id: string;
  link: string;
  result: string;
  kind?: string;
  fields?: { state: string; id_token?: string; error?: string };
}
const CALLBACKS: LinkCase[] = (read("contracts/testvectors/links/links.json").parse as LinkCase[])
  .filter((v) => /\/\/oidc#|\/oidc#/.test(v.link))
  .filter((v) => v.result === "malformed" || v.kind === "oidc");

const ID = "EHaRVVhQM477fnq4d5PZIkidD_0fzoQ0v-mDa0Y-YqA";
const TOKEN = "eyJhbGciOiJSUzI1NiJ9.eyJzdWIiOiJ0ZXN0In0.dGVzdC1zaWduYXR1cmU";

describe("the nonce", () => {
  it.each(NONCES.map((c) => [c.id, c] as const))("%s", (_id, c) => {
    expect(reauthNonce(c.reauth_id, c.server_name)).toBe(c.nonce);
    expect(c.nonce).not.toBe(c.login_nonce);
  });

  it("are all the vectors", () => {
    expect(NONCES.length).toBeGreaterThanOrEqual(9);
  });

  it("needs a reauth_id of 32 bytes", () => {
    expect(reauthBytes(ID)?.length).toBe(32);
    expect(reauthBytes(ID.slice(0, -1))).toBeNull();
    expect(reauthBytes(`${ID}AA`)).toBeNull();
    expect(reauthBytes(`${ID.slice(0, -1)}B`)).toBeNull(); // not canonical
    expect(() => reauthNonce("short", "hs1.usir.test")).toThrow();
  });
});

describe("the sign-in address", () => {
  const BACK = "https://usir.example/delete-account";

  it("asks Google for an identity token after #, letting the person pick the account", () => {
    const url = new URL(
      authorizeUrl(
        "google",
        { clientId: "web.apps.example", authorize: "https://accounts.google.com/o/oauth2/v2/auth" },
        BACK,
        ID,
        "usir.example",
      ),
    );
    expect(`${url.origin}${url.pathname}`).toBe("https://accounts.google.com/o/oauth2/v2/auth");
    expect(Object.fromEntries(url.searchParams)).toEqual({
      client_id: "web.apps.example",
      redirect_uri: BACK,
      response_type: "id_token",
      scope: "openid email",
      prompt: "select_account",
      nonce: reauthNonce(ID, "usir.example"),
      state: ID,
    });
  });

  it("asks Apple for code and identity token after #, with no scope", () => {
    const url = new URL(
      authorizeUrl(
        "apple",
        { clientId: "org.usir.web", authorize: "https://appleid.apple.com/auth/authorize" },
        BACK,
        ID,
        "usir.example",
      ),
    );
    expect(`${url.origin}${url.pathname}`).toBe("https://appleid.apple.com/auth/authorize");
    expect(Object.fromEntries(url.searchParams)).toEqual({
      client_id: "org.usir.web",
      redirect_uri: BACK,
      response_type: "code id_token",
      response_mode: "fragment",
      nonce: reauthNonce(ID, "usir.example"),
      state: ID,
    });
  });
});

describe("the answer after #", () => {
  it.each(CALLBACKS.map((v) => [v.id, v] as const))("%s", (_id, v) => {
    const fragment = v.link.slice(v.link.indexOf("#") + 1);
    const parsed = parseCallback(fragment);
    if (v.result === "malformed") {
      expect(parsed).toBeNull();
    } else if (v.fields?.id_token !== undefined) {
      expect(parsed).toEqual({ state: v.fields.state, idToken: v.fields.id_token });
    } else {
      expect(parsed).toEqual({ state: v.fields?.state, error: v.fields?.error });
    }
  });

  it("are all the callback vectors", () => {
    expect(CALLBACKS.length).toBeGreaterThanOrEqual(19);
  });

  it("refuses any item that does not decode, even one it does not read", () => {
    expect(parseCallback(`state=${ID}&id_token=${TOKEN}`)).toEqual({ state: ID, idToken: TOKEN });
    expect(parseCallback(`state=${ID}&id_token=${TOKEN}&x=%zz`)).toBeNull();
    expect(parseCallback(`state=${ID}&id_token=${TOKEN}&x=%FF`)).toBeNull();
    expect(parseCallback(`state=${ID}&id_token=${TOKEN}&x=[]`)).toBeNull();
  });

  it("reads names and values encoded or not, and + as a space", () => {
    expect(parseCallback(`%73tate=${ID}&error=access+denied`)).toEqual({
      state: ID,
      error: "access denied",
    });
    expect(parseCallback(`state=${ID}&error`)).toBeNull(); // an empty error
  });

  it("keeps a byte order mark where it is, as the core library and the reference do", () => {
    // links.md: decoding drops no character, so a marked name is no state
    // and a marked value is no state or token.
    expect(parseCallback(`%EF%BB%BFstate=${ID}&id_token=${TOKEN}`)).toBeNull();
    expect(parseCallback(`state=${ID}&id_token=%EF%BB%BF${TOKEN}`)).toBeNull();
    expect(parseCallback(`state=%EF%BB%BF${ID}&id_token=${TOKEN}`)).toBeNull();
  });
});
