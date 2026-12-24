// SPDX-License-Identifier: AGPL-3.0-only
// The website reads user and community links the way the core library does: every
// vector of contracts/testvectors/links/links.json marked "web" gives the same result,
// also after a browser has rewritten the link (WHATWG URL parsing changes the case of
// the scheme and host, drops white space around the link and percent-encodes some
// characters).

import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";
import { WEBSITE_DOMAIN } from "../../shared/constants.ts";
import {
  decodeB64url,
  decodeSegment,
  isKeyIdentity,
  isServerName,
  isUserId,
  parseWebLink,
} from "../src/links.ts";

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
  it("are the 65 links of the website, for its domain", () => {
    expect(VECTORS.website_domain).toBe(WEBSITE_DOMAIN);
    expect(WEB).toHaveLength(65);
    for (const v of WEB) {
      // links.md: the ones that start so once the white space around them is trimmed.
      const trimmed = v.link.replace(/^[\t\n\f\r ]+|[\t\n\f\r ]+$/g, "");
      const at = `https://${WEBSITE_DOMAIN}`;
      expect(trimmed.slice(0, at.length).toLowerCase()).toBe(at);
      expect(trimmed.slice(at.length)).toMatch(/^\/[uc](?:[?#]|$)/);
    }
  });

  it("include a key identity with its current key, and the other accounts without", () => {
    const users = WEB.filter((v) => v.result === "valid" && v.kind === "user");
    expect(users.some((v) => v.fields?.current_key !== undefined)).toBe(true);
    expect(users.some((v) => v.fields?.current_key === undefined)).toBe(true);
    for (const v of users) {
      const userId = v.fields?.user_id ?? "";
      expect(v.fields?.current_key !== undefined).toBe(isKeyIdentity(userId));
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
  const keyIdentity = "@k7i74pbfe7w2cfamlxltam6cp77nysjkf:hs1.usir.test";
  const master = "yoiJflzW2eVz8uMK4Bkpaqqq5utoWxHd-68UGU8sKkY";
  const current = "3OQ1MKwmbXiEN7d9C8Zezapw6KcH-W4g1UZQ_QcdmSc";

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

  it("gives a key identity's current key, and only a key identity has one", () => {
    expect(
      parseWebLink(`https://usir.example/u#${keyIdentity}/${master}/${current}`, "usir.example"),
    ).toEqual({
      result: "valid",
      kind: "user",
      fields: { user_id: keyIdentity, master_key: master, current_key: current },
    });
    for (const fragment of [
      `${keyIdentity}/${master}`,
      `${keyIdentity}/${master}/${current}/${current}`,
      `${keyIdentity}/${master}/`,
      `${user}/${current}`,
    ]) {
      expect(parseWebLink(`https://usir.example/u#${fragment}`, "usir.example")).toEqual({
        result: "malformed",
      });
    }
  });

  it("takes only the five kinds of white space off its ends", () => {
    const link = `https://usir.example/u#${user}`;
    expect(parseWebLink(` \t${link}\r\n\f`, "usir.example").result).toBe("valid");
    for (const around of ["\u00a0", "\u3000", "\u200b", "\v"]) {
      expect(parseWebLink(`${link}${around}`, "usir.example").result).toBe("malformed");
      expect(parseWebLink(`${around}${link}`, "usir.example").result).toBe("not_a_usir_link");
    }
  });

  it("keeps a byte order mark in front of a segment, so the segment does not pass", () => {
    const links: [path: string, segments: string[]][] = [
      ["u", [keyIdentity, master, current]],
      ["c", ["hs1.usir.test", "!t7QH-LvpYdY6kr-pfP1VIL21NUAbREtZSq-WM3eiiFY"]],
    ];
    for (const [path, segments] of links) {
      expect(
        parseWebLink(`https://usir.example/${path}#${segments.join("/")}`, "usir.example").result,
      ).toBe("valid");
      segments.forEach((_, at) => {
        const marked = segments.map((s, i) => (i === at ? `%EF%BB%BF${s}` : s));
        expect(
          parseWebLink(`https://usir.example/${path}#${marked.join("/")}`, "usir.example"),
        ).toEqual({
          result: "malformed",
        });
      });
    }
  });

  it("trims a long run of white space in one pass", () => {
    // A regular expression that tries each position of the run took seconds for this.
    const link = `https://usir.example/u#${" ".repeat(200_000)}${user}`;
    expect(parseWebLink(link, "usir.example")).toEqual({ result: "too_long" });
    // Around the link it is taken off before the length is counted.
    const around = " ".repeat(200_000);
    expect(
      parseWebLink(`${around}https://usir.example/u#${user}${around}`, "usir.example").result,
    ).toBe("valid");
  });

  it("refuses server names with upper-case letters", () => {
    for (const fragment of [
      `@alice:Matrix.example/${master}`,
      `@alice:%5B2001:DB8::1%5D/${master}`,
      `@K7i74pbfe7w2cfamlxltam6cp77nysjkf:hs1.usir.test/${master}/${current}`,
    ]) {
      expect(parseWebLink(`https://usir.example/u#${fragment}`, "usir.example")).toEqual({
        result: "malformed",
      });
    }
    expect(
      parseWebLink(
        "https://usir.example/c#HS1.usir.test/!t7QH-LvpYdY6kr-pfP1VIL21NUAbREtZSq-WM3eiiFY",
        "usir.example",
      ),
    ).toEqual({ result: "malformed" });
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
    // The byte order mark stays, as in the core library.
    expect(decodeSegment("%EF%BB%BF%40alice")).toBe("\uFEFF@alice");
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
    expect(isUserId("@alice:Example.org")).toBe(false);
    expect(isUserId("@alice:[2001:DB8::1]:8448")).toBe(false);
    expect(isUserId("@alice")).toBe(false);
    expect(isUserId(`@${"a".repeat(250)}:x.org`)).toBe(false);
  });

  it("know a server name in lower case only", () => {
    expect(isServerName("hs1.usir.test:8448")).toBe(true);
    expect(isServerName("[2001:db8::2]")).toBe(true);
    expect(isServerName("HS1.usir.test")).toBe(false);
    expect(isServerName("[2001:DB8::2]")).toBe(false);
    expect(isServerName("hs1.usir.test\n")).toBe(false);
  });

  it("know a key identity by its localpart", () => {
    expect(isKeyIdentity("@k7i74pbfe7w2cfamlxltam6cp77nysjkf:hs1.usir.test")).toBe(true);
    expect(isKeyIdentity("@k7i74pbfe7w2cfamlxltam6cp77nysjkfa:hs1.usir.test")).toBe(false);
    expect(isKeyIdentity("@k7i74pbfe7w2cfamlxltam6cp77nysjk1:hs1.usir.test")).toBe(false);
    expect(isKeyIdentity("@uavoakkg7ukj2yunv:hs2.usir.test")).toBe(false);
    expect(isKeyIdentity("@K7i74pbfe7w2cfamlxltam6cp77nysjkf:hs1.usir.test")).toBe(false);
  });
});
