// SPDX-License-Identifier: AGPL-3.0-only
// The release of the server that the project has signed last, from the list that the
// installer has checked and kept (contracts/formats/server-release.md). The guide for
// people with a server of their own gives the SHA-256 of its install.sh: before a first
// installation, that is the one thing to compare the script with that is not in the
// repository as well. So the build checks the signature again, as every reader of the list
// does. Tested with the vectors of contracts/testvectors/server-release/.

import { Buffer } from "node:buffer";
import { readFile } from "node:fs/promises";
import {
  canonicalJson,
  checkSignature,
  type Json,
  type JsonObject,
  PUBLIC_KEY,
  parseSigned,
  SignedError,
} from "./signed.ts";

const LIST_CTX = "usir:server-release:v1";
const KEYS_CTX = "usir:server-release-keys:v1";
const MAX_BYTES = 64 * 1024;

export type Refusal = "not_a_manifest" | "wrong_ctx" | "bad_signature" | "bad_field";

export class ServerReleaseError extends Error {
  override name = "ServerReleaseError";
  readonly reason: Refusal;

  constructor(reason: Refusal) {
    super(`the signed list of the server's release is refused: ${reason}`);
    this.reason = reason;
  }
}

export interface ServerRelease {
  release: number;
  /** YYYY-MM-DD. */
  date: string;
  installSha256: string;
}

const text = (pattern: RegExp) => (value: Json | undefined) =>
  typeof value === "string" && pattern.test(value);
const number = (low: number) => (value: Json | undefined) =>
  typeof value === "number" && value >= low;

const FIELDS: Readonly<Record<string, (value: Json | undefined) => boolean>> = {
  archive_sha256: text(/^[0-9a-f]{64}$/),
  archive_size: number(1),
  commit: text(/^[0-9a-f]{40}$/),
  date: text(/^20[0-9]{2}-[0-9]{2}-[0-9]{2}$/),
  install_sha256: text(/^[0-9a-f]{64}$/),
  release: number(1),
  security: number(0),
};

const isKey = (value: Json): value is string => typeof value === "string" && PUBLIC_KEY.test(value);

/** Whether one of the keys has signed the object for this purpose. */
function signedBy(object: JsonObject, ctx: string, keys: readonly string[]): boolean {
  return keys.some((key) => {
    try {
      checkSignature(object, ctx, key);
      return true;
    } catch (error) {
      if (error instanceof SignedError) {
        return false;
      }
      throw error;
    }
  });
}

/**
 * The pair of which one must have signed the list: from the pair that this version knows,
 * over every later one that a key of the pair before it has signed.
 */
function currentKeys(list: JsonObject, trusted: readonly string[]): readonly string[] {
  const changes = list.has("next_keys") ? list.get("next_keys") : [];
  if (!Array.isArray(changes)) {
    throw new ServerReleaseError("not_a_manifest");
  }
  let keys = trusted;
  for (const change of changes as readonly Json[]) {
    if (!(change instanceof Map) || [...change.keys()].join() !== "ctx,keys,sig") {
      throw new ServerReleaseError("not_a_manifest");
    }
    if (signedBy(change, KEYS_CTX, keys)) {
      const next: Json = change.get("keys");
      if (!Array.isArray(next) || next.length !== 2 || !next.every(isKey)) {
        throw new ServerReleaseError("not_a_manifest");
      }
      keys = next;
    } // else it is from before the keys of this version
  }
  return keys;
}

/** What the page shows of the list; or a ServerReleaseError. */
export function readServerRelease(file: string, trusted: readonly string[]): ServerRelease {
  let list: JsonObject;
  try {
    list = parseSigned(file);
  } catch {
    throw new ServerReleaseError("not_a_manifest");
  }
  // One line of canonical JSON, in which the keys are in order: sig is the last of them.
  if (
    Buffer.byteLength(file) > MAX_BYTES ||
    `${canonicalJson(list)}\n` !== file ||
    [...list.keys()].at(-1) !== "sig"
  ) {
    throw new ServerReleaseError("not_a_manifest");
  }
  if (list.get("ctx") !== LIST_CTX) {
    throw new ServerReleaseError("wrong_ctx");
  }
  if (!signedBy(list, LIST_CTX, currentKeys(list, trusted))) {
    throw new ServerReleaseError("bad_signature");
  }
  if (!Object.entries(FIELDS).every(([name, holds]) => holds(list.get(name)))) {
    throw new ServerReleaseError("bad_field");
  }
  return {
    release: list.get("release") as number,
    date: list.get("date") as string,
    installSha256: list.get("install_sha256") as string,
  };
}

export async function readServerReleaseFile(
  path: string,
  trusted: readonly string[],
): Promise<ServerRelease> {
  const bytes = await readFile(path);
  return readServerRelease(
    new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(bytes),
    trusted,
  );
}
