// SPDX-License-Identifier: AGPL-3.0-only
// The proof of work that the auth API asks for before it sends a code (schema Challenge
// of contracts/http/client-auth.yaml): find a solution, here an 8-byte big-endian
// counter from 0, such that Argon2id("usir:pow:v1" ‖ solution, salt, t, m, p = 1,
// 32 bytes) starts with `difficulty` zero bits. Argon2id is @noble/hashes (MIT, plain
// JavaScript), so the page needs no WebAssembly and its policy stays as strict as the
// others'. Between tries the search gives the page back its turn, so that it can show
// how far it is and stays usable.

import { argon2id } from "@noble/hashes/argon2.js";
import { decodeB64url, encodeB64url } from "./links.ts";

export interface ChallengeParams {
  memory_kib: number;
  iterations: number;
  parallelism: number;
  hash_bytes: number;
  /** 16 bytes, base64url. */
  salt: string;
  difficulty: number;
}

const PREFIX = new TextEncoder().encode("usir:pow:v1");

/** The 8-byte big-endian counter, the solution of try number `n`. */
export function solutionBytes(n: number): Uint8Array {
  const bytes = new Uint8Array(8);
  new DataView(bytes.buffer).setBigUint64(0, BigInt(n));
  return bytes;
}

export function leadingZeroBits(hash: Uint8Array): number {
  let bits = 0;
  for (const byte of hash) {
    if (byte === 0) {
      bits += 8;
      continue;
    }
    return bits + Math.clz32(byte) - 24;
  }
  return bits;
}

/** The hash of one try. */
export function hashOf(params: ChallengeParams, solution: Uint8Array): Uint8Array {
  const password = new Uint8Array(PREFIX.length + solution.length);
  password.set(PREFIX);
  password.set(solution, PREFIX.length);
  return argon2id(password, decodeB64url(params.salt) ?? new Uint8Array(), {
    t: params.iterations,
    m: params.memory_kib,
    p: 1,
    dkLen: 32,
  });
}

export class ChallengeUnsupported extends Error {
  override name = "ChallengeUnsupported";
}

/** Refuses what the contract does not allow, rather than working on it in vain. */
function check(params: ChallengeParams): void {
  const whole = (n: unknown, low: number, high: number) =>
    Number.isInteger(n) && (n as number) >= low && (n as number) <= high;
  if (
    !whole(params.memory_kib, 8, 1024 * 1024) ||
    !whole(params.iterations, 1, 64) ||
    params.parallelism !== 1 ||
    params.hash_bytes !== 32 ||
    !whole(params.difficulty, 0, 32) ||
    decodeB64url(params.salt)?.length !== 16
  ) {
    throw new ChallengeUnsupported("a challenge outside the contract");
  }
}

export interface Search {
  /** Called before each try, with its number from 0. */
  onTry?: (n: number) => void;
  /** Gives the page its turn between tries. */
  pause?: () => Promise<void>;
  /** Stops the search (an AbortSignal's `aborted`, or the challenge's expiry). */
  stopped?: () => boolean;
}

export class SearchStopped extends Error {
  override name = "SearchStopped";
}

/** The first solution, as base64url (the ChallengeAnswer's `solution`). */
export async function solve(params: ChallengeParams, search: Search = {}): Promise<string> {
  check(params);
  const pause = search.pause ?? (() => new Promise<void>((done) => setTimeout(done, 0)));
  for (let n = 0; n < 2 ** 40; n += 1) {
    if (search.stopped?.()) {
      throw new SearchStopped("stopped");
    }
    search.onTry?.(n);
    const solution = solutionBytes(n);
    if (leadingZeroBits(hashOf(params, solution)) >= params.difficulty) {
      return encodeB64url(solution);
    }
    await pause();
  }
  throw new SearchStopped("no solution");
}
