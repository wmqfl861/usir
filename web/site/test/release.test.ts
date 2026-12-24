// @vitest-environment node
// SPDX-License-Identifier: AGPL-3.0-only
// The signed list of Android versions and its package (tools/release.ts): what goes onto
// the website, and what stops the build, by contracts/formats/android-release.md.

import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { WEBSITE_DOMAIN } from "../../shared/constants.ts";
import { ReleaseError, readAndroidFiles, readRelease } from "../tools/release.ts";
import { PUBLIC_KEY, SIGNATURE, SignedError } from "../tools/signed.ts";
import { TestKey } from "./signing.ts";

const SCHEMA = JSON.parse(
  readFileSync(
    new URL("../../../contracts/formats/android-release.schema.json", import.meta.url),
    "utf8",
  ),
);
interface ListCase {
  id: string;
  trusted: string;
  text: string;
  error?: string;
}
const VECTORS: ListCase[] = JSON.parse(
  readFileSync(
    new URL("../../../contracts/testvectors/android-release/list.json", import.meta.url),
    "utf8",
  ),
).read;
const PACKAGE = Buffer.from("PK\u0003\u0004 not really a package");

const HERE = `https://${WEBSITE_DOMAIN}`;

const first = new TestKey(0);
const second = new TestKey(32);
const third = new TestKey(64);

const VERSION = {
  v: 1,
  ctx: "usir:android-release:v1",
  version_code: 12,
  version_name: "1.2.0",
  url: `${HERE}/android/usir-1.2.0.apk`,
  sha256: createHash("sha256").update(PACKAGE).digest("hex"),
  size: PACKAGE.length,
  min_version_code: 3,
  notes: { "zh-Hans": "修好了几个问题", en: "Several fixes" },
  ts: Date.UTC(2027, 0, 5, 12),
};

const change = (by: TestKey, to: TestKey) =>
  by.sign({ v: 1, ctx: "usir:release-key-rotation:v1", public_key: to.publicKey, ts: 1 });
const signed = (by: TestKey, fields: object = {}) =>
  JSON.stringify(by.sign({ ...VERSION, ...fields }));
const read = (text: string, trusted: TestKey = first) => readRelease(text, trusted.publicKey);

describe("the list", () => {
  // The app also reads the lists of a later version of the format, by what it knows of
  // them. The website has nobody publish one before the build knows it as well.
  it.each(VECTORS)("$id: what the app refuses does not get onto the website", (vector) => {
    const read = () => readRelease(vector.text, vector.trusted);
    if (vector.error !== undefined || vector.id.endsWith("later-version")) {
      expect(read).toThrow();
    } else {
      expect(read).not.toThrow();
    }
  });

  it("gives what the page shows", () => {
    expect(read(signed(first))).toEqual({
      versionCode: 12,
      versionName: "1.2.0",
      url: VERSION.url,
      file: "android/usir-1.2.0.apk",
      sha256: VERSION.sha256,
      size: PACKAGE.length,
      minSdk: null,
      notes: { zh: "修好了几个问题", en: "Several fixes" },
      ts: VERSION.ts,
    });
    expect(read(signed(first, { min_sdk: 26 })).minSdk).toBe(26);
  });

  it("may name a package elsewhere, which is then not a file of the website", () => {
    const url = "https://files.example.net/u/usir-1.2.0.apk";
    expect(read(signed(first, { url }))).toMatchObject({ url, file: null });
  });

  it("is refused when another key signed it, or when it was changed", () => {
    expect(() => read(signed(second))).toThrow(SignedError);
    const text = signed(first);
    for (const [from, to] of [
      ['"version_code":12', '"version_code":13'],
      ["修好了", "加上了"],
      ["usir-1.2.0.apk", "usir-1.2.1.apk"],
      ["usir:android-release:v1", "usir:android-release:v2"],
    ] as const) {
      expect(text).toContain(from);
      expect(() => read(text.replace(from, to)), to).toThrow(SignedError);
    }
  });

  it("may have fields from later, and languages the website does not have", () => {
    const text = signed(first, { extra: 1, notes: { ...VERSION.notes, ja: "修正" } });
    expect(read(text).versionName).toBe("1.2.0");
  });

  it("is no longer than the app reads", () => {
    const padded = (bytes: number) => {
      const text = signed(first);
      return text + " ".repeat(bytes - Buffer.byteLength(text));
    };
    expect(read(padded(64 * 1024)).versionCode).toBe(12);
    expect(() => read(padded(64 * 1024 + 1))).toThrow("64 KiB");
  });

  it.each<[string, object]>([
    ["v is not 1", { v: 2 }],
    ["version_code", { version_code: 0 }],
    ["version_code", { version_code: "12" }],
    ["version_name", { version_name: " " }],
    ["version_name", { version_name: "1".repeat(65) }],
    ["min_version_code is not", { min_version_code: 0 }],
    ["not there yet", { min_version_code: 13 }],
    ["url is not an https", { url: `http://${WEBSITE_DOMAIN}/android/usir-1.2.0.apk` }],
    ["url is not an https", { url: "https://" }],
    ["url is not an https", { url: "javascript:alert(1)" }],
    ["plain address", { url: "https://user@files.example.net/usir.apk" }],
    ["plain address", { url: "https://files.example.net/usir.apk#now" }],
    ["plain address", { url: "https://files.example.net/a/../usir.apk" }],
    ["on the website, but not", { url: `${HERE}/usir-1.2.0.apk` }],
    ["on the website, but not", { url: `${HERE}/android/usir-1.1.0.apk` }],
    ["on the website, but not", { version_name: "1.2 0" }],
    ["on the website, but not", { url: `${HERE}/android/usir-1.2.0.zip` }],
    ["on the website, but not", { url: `${HERE}/android/usir-1.2.0.apk?x=1` }],
    ["on the website, but not", { url: `${HERE}/android/x/usir-1.2.0.apk` }],
    ["sha256", { sha256: "AB".repeat(32) }],
    ["size", { size: 0 }],
    ["zh-Hans", { notes: { en: "Several fixes" } }],
    ["en is not", { notes: { "zh-Hans": "修好了几个问题", en: "" } }],
    ["en is not", { notes: { "zh-Hans": "修好了几个问题", en: "x".repeat(4001) } }],
    ["notes is not", { notes: "修好了几个问题" }],
    ["ts", { ts: -1 }],
  ])("stops the build: %s", (words, fields) => {
    expect(() => read(signed(first, fields))).toThrow(ReleaseError);
    expect(() => read(signed(first, fields))).toThrow(words);
  });
});

describe("a change of the release key", () => {
  it("is followed from the key of the build, once or twice", () => {
    const once = signed(second, { next_keys: [change(first, second)] });
    expect(read(once).versionCode).toBe(12);
    const twice = signed(third, { next_keys: [change(first, second), change(second, third)] });
    expect(read(twice).versionCode).toBe(12);
  });

  it("is passed over when the build has the later key already", () => {
    const next_keys = [change(first, second), change(second, third)];
    expect(read(signed(third, { next_keys }), second).versionCode).toBe(12);
    expect(read(signed(third, { next_keys }), third).versionCode).toBe(12);
  });

  it("puts an end to lists by the key before it", () => {
    const next_keys = [change(first, second)];
    expect(() => read(signed(first, { next_keys }))).toThrow(SignedError);
  });

  it("does nothing when a stranger signed it", () => {
    const next_keys = [change(third, second)];
    expect(() => read(signed(second, { next_keys }))).toThrow(SignedError);
    expect(read(signed(first, { next_keys })).versionCode).toBe(12);
  });

  it("does nothing when it was signed for another purpose", () => {
    const other = first.sign({ ...change(first, second), ctx: "usir:key-rotation:v1" });
    expect(() => read(signed(second, { next_keys: [other] }))).toThrow(SignedError);
  });

  it("cannot come in the wrong order", () => {
    const next_keys = [change(second, third), change(first, second)];
    expect(() => read(signed(third, { next_keys }))).toThrow(SignedError);
  });

  it.each<[string, unknown]>([
    ["a list", {}],
    ["1 to 16", []],
    ["1 to 16", Array.from({ length: 17 }, () => change(first, first))],
    ["no object", [1]],
    ["v is not 1", [{ ...change(first, second), v: 2 }]],
    ["public_key", [{ ...change(first, second), public_key: "AAAA" }]],
    ["sig", [{ ...change(first, second), sig: "AAAA" }]],
    ["ts", [{ ...change(first, second), ts: "1" }]],
  ])("stops the build when it is malformed: %s", (words, next_keys) => {
    expect(() => read(signed(first, { next_keys }))).toThrow(ReleaseError);
    expect(() => read(signed(first, { next_keys }))).toThrow(words);
  });
});

describe("the schema of the contract", () => {
  it("asks for the same as the build", () => {
    const { properties, required } = SCHEMA;
    expect(() => read(JSON.stringify(VERSION)), "sig").toThrow(SignedError);
    for (const name of (required as string[]).filter((name) => name !== "sig")) {
      const { [name]: _, ...rest } = VERSION as Record<string, unknown>;
      expect(() => read(JSON.stringify(first.sign(rest))), name).toThrow();
    }
    expect(properties.notes.required).toEqual(["zh-Hans", "en"]);
    expect(properties.sig.pattern).toBe(SIGNATURE.source);
    const next = properties.next_keys;
    expect([next.minItems, next.maxItems]).toEqual([1, 16]);
    expect(next.items.properties.public_key.pattern).toBe(PUBLIC_KEY.source);
    expect(next.items.properties.sig.pattern).toBe(SIGNATURE.source);
  });

  it("has an example that the build takes", () => {
    // tools/tests/test_examples.py signs with the same key: the bytes 0 to 31.
    for (const example of SCHEMA.examples) {
      expect(read(JSON.stringify(example)).versionName).toBe(example.version_name);
    }
  });
});

describe("the two files", () => {
  let dir: string;
  const at = (name: string) => join(dir, name);

  beforeAll(async () => {
    dir = await mkdtemp(join(tmpdir(), "usir-release-"));
    await writeFile(at("release.json"), signed(first));
    await writeFile(at("usir.apk"), PACKAGE);
    await writeFile(at("other.apk"), Buffer.from(PACKAGE).reverse());
    await writeFile(at("longer.apk"), Buffer.concat([PACKAGE, PACKAGE]));
    await writeFile(at("bom.json"), `\ufeff${signed(first)}`);
    await writeFile(at("latin1.json"), Buffer.from(signed(first, { extra: "é" }), "latin1"));
  });

  afterAll(async () => {
    await rm(dir, { recursive: true, force: true });
  });

  it("go together, and the list is published as it was signed", async () => {
    const files = await readAndroidFiles(at("release.json"), at("usir.apk"), first.publicKey);
    expect(files.list).toBe(signed(first));
    expect(files.package).toBe(at("usir.apk"));
    expect(files.release.versionCode).toBe(12);
  });

  it.each(["other.apk", "longer.apk"])("%s is not the package of the list", async (name) => {
    await expect(readAndroidFiles(at("release.json"), at(name), first.publicKey)).rejects.toThrow(
      "not the one of the list",
    );
  });

  it.each(["bom.json", "latin1.json", "missing.json"])("%s stops the build", async (name) => {
    await expect(readAndroidFiles(at(name), at("usir.apk"), first.publicKey)).rejects.toThrow();
  });
});
