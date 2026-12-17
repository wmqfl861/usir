// SPDX-License-Identifier: AGPL-3.0-only
// The website reads user and community links the way the core library does: every
// vector of contracts/testvectors/links/links.json marked "web" gives the same result,
// also after a browser has rewritten the link (WHATWG URL parsing changes the case of
// the scheme and host and percent-encodes some characters).

import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";
import { WEBSITE_DOMAIN } from "../../shared/constants.ts";
import { decodeB64url, decodeSegment, isUserId, parseWebLink } from "../src/links.ts";

interface Vector {
  id: string;
  link: string;
  web?: boolean;
  result: string;
  kind?: string;
  fields?: Record<string, string>;
}

const HERE = dirname(fileURLToPath(import.meta.url));
const VECTORS = JSON.parse(
  readFileSync(join(HERE, "../../../contracts/testvectors/links/links.json"), "utf8"),
) as { website_domain: string; parse: Vector[] };
const WEB = VECTORS.parse.filter((v) => v.web === true);

function expected(v: Vector): unknown {
  return v.result === "valid"
    ? { result: "valid", kind: v.kind, fields: v.fields }
    : { result: v.result };
}

describe("the web vectors of links.json", () => {
  it("are the 46 links of the website, for its domain", () => {
    expect(VECTORS.website_domain).toBe(WEBSITE_DOMAIN);
    expect(WEB).toHaveLength(46);
    for (const v of WEB) {
      expect(v.link.toLowerCase()).toMatch(/^https:\/\/usir\.example\/[uc](?:[?#]|$)/);
    }
  });

  it.each(WEB.map((v) => [v.id, v] as const))("%s", (_id, v) => {
    expect(parseWebLink(v.link, WEBSITE_DOMAIN)).toEqual(expected(v));
  });

  it.each(WEB.map((v) => [v.id, v] as const))("%s, as a browser rewrites it", (_id, v) => {
    // A browser that cannot parse the link never opens the page.
    const rewritten = URL.canParse(v.link) ? new URL(v.link).href : null;
    if (rewritten !== null) {
      expect(parseWebLink(rewritten, WEBSITE_DOMAIN)).toEqual(expected(v));
    }
  });
});

describe("parseWebLink", () => {
  const user = "@uavoakkg7ukj2yunv:hs2.usir.test/yoiJflzW2eVz8uMK4Bkpaqqq5utoWxHd-68UGU8sKkY";

  it("reads only this website's /u and /c", () => {
    expect(parseWebLink(`https://usir.example/u#${user}`, "usir.example").result).toBe("valid");
    for (const other of [
      `https://other.example/u#${user}`,
      `http://usir.example/u#${user}`,
      `https://usir.example:443/u#${user}`,
      `https://someone@usir.example/u#${user}`,
      `https://usir.example/u/#${user}`,
      `https://usir.example/U#${user}`,
      `https://usir.example/oidc#state=x`,
      `usir://u#${user}`,
      "not a link",
    ]) {
      expect(parseWebLink(other, "usir.example")).toEqual({ result: "not_a_usir_link" });
    }
  });

  it("ignores the query and compares scheme and host without case", () => {
    expect(parseWebLink(`HTTPS://USIR.Example/u?utm_source=chat#${user}`, "usir.example")).toEqual({
      result: "valid",
      kind: "user",
      fields: {
        user_id: "@uavoakkg7ukj2yunv:hs2.usir.test",
        master_key: "yoiJflzW2eVz8uMK4Bkpaqqq5utoWxHd-68UGU8sKkY",
      },
    });
  });

  it("counts the length in UTF-8 bytes", () => {
    const base = "https://usir.example/u#";
    const fits = base + "a".repeat(8192 - base.length);
    expect(parseWebLink(fits, "usir.example").result).toBe("malformed");
    expect(parseWebLink(`${fits}a`, "usir.example").result).toBe("too_long");
    // Each "é" is two bytes.
    const wide = base + "é".repeat(Math.ceil((8193 - base.length) / 2));
    expect(wide.length).toBeLessThan(8192);
    expect(parseWebLink(wide, "usir.example").result).toBe("too_long");
  });
});

describe("the pieces", () => {
  it("decode segments the way the format says", () => {
    expect(decodeSegment("%40alice%3Aexample.org")).toBe("@alice:example.org");
    expect(decodeSegment("%e4%b8%ad")).toBe("中");
    expect(decodeSegment("a%2")).toBeNull();
    expect(decodeSegment("%FF")).toBeNull();
    expect(decodeSegment("a b")).toBeNull();
    expect(decodeSegment("中")).toBeNull();
    expect(decodeSegment("[")).toBeNull();
  });

  it("decode base64url strictly", () => {
    expect(decodeB64url("AQID")).toEqual(new Uint8Array([1, 2, 3]));
    expect(decodeB64url("AQI")).toEqual(new Uint8Array([1, 2]));
    expect(decodeB64url("AQI=")).toBeNull();
    expect(decodeB64url("AQJ")).toBeNull();
    expect(decodeB64url("A")).toBeNull();
    expect(decodeB64url("+/+/")).toBeNull();
    expect(decodeB64url("-_-_")).toEqual(new Uint8Array([0xfb, 0xff, 0xbf]));
  });

  it("know a Matrix user ID", () => {
    expect(isUserId("@alice:example.org")).toBe(true);
    expect(isUserId("@alice:[2001:db8::1]:8448")).toBe(true);
    expect(isUserId("@Alice:example.org")).toBe(false);
    expect(isUserId("@alice")).toBe(false);
    expect(isUserId(`@${"a".repeat(250)}:x.org`)).toBe(false);
  });
});
