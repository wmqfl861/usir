// @vitest-environment node
// SPDX-License-Identifier: AGPL-3.0-only
// The check of signed objects (tools/signed.ts) against the vectors of
// contracts/testvectors/signing/, the same as on the servers and in the app.

import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { canonicalJson, checkSignature, parseSigned, SignedError } from "../tools/signed.ts";

const vectors = (name: string) =>
  JSON.parse(
    readFileSync(
      new URL(`../../../contracts/testvectors/signing/${name}.json`, import.meta.url),
      "utf8",
    ),
  );

interface CanonicalCase {
  id: string;
  input: string;
  canonical?: string;
}

interface VerifyCase {
  id: string;
  expected_ctx: string;
  public_key: string;
  object?: unknown;
  input?: string;
  result: string;
}

const CANONICAL: CanonicalCase[] = vectors("canonical-json").cases;
const VERIFY: VerifyCase[] = vectors("ed25519").verify;

describe("canonical JSON", () => {
  it("has vectors of both kinds", () => {
    expect(CANONICAL.filter((c) => c.canonical !== undefined).length).toBeGreaterThan(5);
    expect(CANONICAL.filter((c) => c.canonical === undefined).length).toBeGreaterThan(5);
  });

  it.each(CANONICAL.map((c) => [c.id, c] as const))("%s", (_, { input, canonical }) => {
    if (canonical === undefined) {
      expect(() => parseSigned(input)).toThrow(SignedError);
    } else {
      expect(canonicalJson(parseSigned(input))).toBe(canonical);
    }
  });

  it.each([
    "",
    "[]",
    "1",
    "{",
    '{"a":1',
    '{"a":1,}',
    '{"a":[1,]}',
    '{"a" 1}',
    "{a:1}",
    '{"a":01}',
    '{"a":truee}',
    '{"a":"\n"}',
    '{"a":"\\x"}',
    '{"a":1}{}',
    "\ufeff{}",
  ])("refuses %j", (input) => {
    expect(() => parseSigned(input)).toThrow(SignedError);
  });

  it("gives no meaning to a key", () => {
    const text = '{"__proto__":{"a":1},"constructor":2}';
    expect(canonicalJson(parseSigned(text))).toBe(text);
  });
});

describe("signatures", () => {
  it("has vectors that are valid and vectors that are not", () => {
    const results = VERIFY.map((c) => c.result);
    expect(results.filter((r) => r === "valid").length).toBeGreaterThan(2);
    expect(results.filter((r) => r !== "valid").length).toBeGreaterThan(10);
  });

  it.each(VERIFY.map((c) => [c.id, c] as const))("%s", (_, c) => {
    const check = () =>
      checkSignature(
        parseSigned(c.input ?? JSON.stringify(c.object)),
        c.expected_ctx,
        c.public_key,
      );
    if (c.result === "valid") {
      expect(check).not.toThrow();
    } else {
      expect(check).toThrow(SignedError);
    }
  });

  it.each(["", "AAAA", `${"A".repeat(42)}B`, `${"A".repeat(43)}=`])(
    "refuses %j as a public key",
    (key) => {
      const object = parseSigned(JSON.stringify(VERIFY[0]?.object));
      expect(() => checkSignature(object, "usir:test:v1", key)).toThrow(SignedError);
    },
  );
});
