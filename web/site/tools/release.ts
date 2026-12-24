// SPDX-License-Identifier: AGPL-3.0-only
// The signed list of Android versions (contracts/formats/android-release.md) and the
// package it names, before either goes onto the website. The app refuses a list whose
// signature is wrong and a package that is not the one of the list, so the build refuses
// them first: nothing reaches the website that no phone would install.

import { Buffer } from "node:buffer";
import { createHash } from "node:crypto";
import { createReadStream } from "node:fs";
import { readFile } from "node:fs/promises";
import { WEBSITE_DOMAIN } from "../../shared/constants.ts";
import { PACKAGE_FILE } from "./rules.ts";
import { checkSignature, type JsonObject, PUBLIC_KEY, parseSigned, SIGNATURE } from "./signed.ts";

const LIST_CTX = "usir:android-release:v1";
const NEXT_KEY_CTX = "usir:release-key-rotation:v1";
const MAX_NEXT_KEYS = 16;
/** The app reads no more of a list than this. */
const MAX_BYTES = 64 * 1024;
/** The languages that the notes must have: the website's own. */
const NOTES = { zh: "zh-Hans", en: "en" } as const;

export class ReleaseError extends Error {
  override name = "ReleaseError";
}

export interface AndroidRelease {
  versionCode: number;
  versionName: string;
  /** Where the package is. */
  url: string;
  /** Its file under dist/, when that is on the website itself. */
  file: string | null;
  sha256: string;
  size: number;
  /** The API level that the package needs, when the list says so. */
  minSdk: number | null;
  notes: Readonly<Record<keyof typeof NOTES, string>>;
  /** When it was published, in milliseconds. */
  ts: number;
}

/** What to publish: the list, as it was signed, and the package. */
export interface AndroidFiles {
  release: AndroidRelease;
  list: string;
  package: string;
}

function field<T>(
  object: JsonObject,
  name: string,
  is: (value: unknown) => value is T,
  what: string,
): T {
  const value: unknown = object.get(name);
  if (!is(value)) {
    throw new ReleaseError(`${name} is not ${what}`);
  }
  return value;
}

const isObject = (value: unknown): value is JsonObject => value instanceof Map;
const isList = (value: unknown): value is readonly unknown[] => Array.isArray(value);
const isCount = (value: unknown): value is number => typeof value === "number" && value >= 1;
const isTime = (value: unknown): value is number => typeof value === "number" && value >= 0;
const isText =
  (max: number) =>
  (value: unknown): value is string =>
    typeof value === "string" && value.trim() !== "" && [...value].length <= max;
const matches =
  (pattern: RegExp) =>
  (value: unknown): value is string =>
    typeof value === "string" && pattern.test(value);

function checkVersion(object: JsonObject): void {
  if (object.get("v") !== 1) {
    throw new ReleaseError("v is not 1");
  }
}

/**
 * The key that must have signed the list, found as the app finds it: from the key it
 * trusts, over every later one that the key before it has signed.
 */
function currentKey(list: JsonObject, trusted: string): string {
  if (!list.has("next_keys")) {
    return trusted;
  }
  const changes = field(list, "next_keys", isList, "a list");
  if (changes.length === 0 || changes.length > MAX_NEXT_KEYS) {
    throw new ReleaseError(`next_keys does not have 1 to ${MAX_NEXT_KEYS} keys`);
  }
  let key = trusted;
  for (const change of changes) {
    if (!isObject(change)) {
      throw new ReleaseError("next_keys has something that is no object");
    }
    checkVersion(change);
    field(change, "ts", isTime, "a time");
    field(change, "sig", matches(SIGNATURE), "a signature");
    const next = field(change, "public_key", matches(PUBLIC_KEY), "a public key");
    try {
      checkSignature(change, NEXT_KEY_CTX, key);
    } catch {
      continue; // signed by a key from before: this change is already known
    }
    key = next;
  }
  return key;
}

/** The list, checked like the app does and for what the page shows; or a ReleaseError. */
export function readRelease(text: string, trusted: string): AndroidRelease {
  if (Buffer.byteLength(text) > MAX_BYTES) {
    throw new ReleaseError("the list is longer than 64 KiB");
  }
  const list = parseSigned(text);
  checkSignature(list, LIST_CTX, currentKey(list, trusted));
  checkVersion(list);
  const versionCode = field(list, "version_code", isCount, "a version code");
  if (field(list, "min_version_code", isCount, "a version code") > versionCode) {
    throw new ReleaseError("min_version_code asks for a version that is not there yet");
  }
  const address = field(list, "url", matches(/^https:\/\/[^\s]+$/), "an https address");
  const url = URL.canParse(address) ? new URL(address) : null;
  if (url === null || url.href !== address || `${url.username}${url.password}${url.hash}` !== "") {
    throw new ReleaseError("url is not a plain address");
  }
  const versionName = field(list, "version_name", isText(64), "a text of at most 64 characters");
  const own = url.origin === `https://${WEBSITE_DOMAIN}`;
  const file = own ? `${url.pathname.slice(1)}${url.search}` : null;
  if (file !== null && !(file === `android/usir-${versionName}.apk` && PACKAGE_FILE.test(file))) {
    throw new ReleaseError("url is on the website, but not /android/usir-<version_name>.apk");
  }
  const notes = field(list, "notes", isObject, "an object");
  const note = (language: string): string =>
    field(notes, language, isText(4000), "a text of at most 4000 characters");
  for (const language of notes.keys()) {
    note(language); // the app refuses the whole list for one bad note, whatever its language
  }
  return {
    versionCode,
    versionName,
    url: address,
    file,
    sha256: field(list, "sha256", matches(/^[0-9a-f]{64}$/), "a SHA-256 in lower-case hex"),
    size: field(list, "size", isCount, "a number of bytes"),
    minSdk: list.has("min_sdk") ? field(list, "min_sdk", isCount, "an API level") : null,
    notes: { zh: note(NOTES.zh), en: note(NOTES.en) },
    ts: field(list, "ts", isTime, "a time"),
  };
}

/** Reads and checks the two files; throws when they do not belong together. */
export async function readAndroidFiles(
  listPath: string,
  packagePath: string,
  trusted: string,
): Promise<AndroidFiles> {
  const list = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(
    await readFile(listPath),
  );
  const release = readRelease(list, trusted);
  const hash = createHash("sha256");
  let size = 0;
  for await (const chunk of createReadStream(packagePath)) {
    size += Buffer.byteLength(chunk);
    hash.update(chunk);
  }
  if (size !== release.size || hash.digest("hex") !== release.sha256) {
    throw new ReleaseError("the package is not the one of the list: other size or SHA-256");
  }
  return { release, list, package: packagePath };
}
