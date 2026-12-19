// @vitest-environment node
// SPDX-License-Identifier: AGPL-3.0-only
// The proof of work of the auth API (src/pow.ts) against the solved example of the
// contract (contracts/http/client-auth.yaml, schema Challenge, x-usir-solved-example),
// read from the contract itself.

import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";
import {
  type ChallengeParams,
  ChallengeUnsupported,
  hashOf,
  leadingZeroBits,
  SearchStopped,
  solutionBytes,
  solve,
} from "../src/pow.ts";

const CONTRACT = join(
  dirname(fileURLToPath(import.meta.url)),
  "../../../contracts/http/client-auth.yaml",
);

/** The example's values, from its flow mappings and plain lines. */
function solvedExample(): {
  params: ChallengeParams;
  solution: string;
  passwordHex: string;
  hashHex: string;
} {
  const text = readFileSync(CONTRACT, "utf8");
  const example = text.slice(text.indexOf("x-usir-solved-example:"));
  const value = (pattern: RegExp) => {
    const found = pattern.exec(example)?.[1];
    if (found === undefined) {
      throw new Error(`the contract's example has no ${pattern}`);
    }
    return found;
  };
  const params = Object.fromEntries(
    value(/params: \{([^}]*)\}/)
      .split(",")
      .map((pair) => pair.split(":").map((part) => part.trim()))
      .map(([name = "", raw = ""]) => [name, /^[0-9]+$/.test(raw) ? Number(raw) : raw]),
  ) as unknown as ChallengeParams;
  return {
    params,
    solution: value(/solution: ([A-Za-z0-9_-]+)\}/),
    passwordHex: value(/password_hex: ([0-9a-f]+)/),
    hashHex: value(/hash_hex: ([0-9a-f]+)/),
  };
}

const hex = (bytes: Uint8Array) => Buffer.from(bytes).toString("hex");
const EXAMPLE = solvedExample();

describe("the contract's solved example", () => {
  it("is what the test reads", () => {
    expect(EXAMPLE.params).toEqual({
      memory_kib: 1024,
      iterations: 1,
      parallelism: 1,
      hash_bytes: 32,
      salt: "AAECAwQFBgcICQoLDA0ODw",
      difficulty: 8,
    });
  });

  it("hashes the prefix and the counter to the hash it gives", () => {
    const solution = Buffer.from(EXAMPLE.solution, "base64url");
    expect(`${hex(new TextEncoder().encode("usir:pow:v1"))}${hex(solution)}`).toBe(
      EXAMPLE.passwordHex,
    );
    const hash = hashOf(EXAMPLE.params, new Uint8Array(solution));
    expect(hex(hash)).toBe(EXAMPLE.hashHex);
    expect(leadingZeroBits(hash)).toBeGreaterThanOrEqual(EXAMPLE.params.difficulty);
  });

  it("is the first solution the search finds, with every try reported", async () => {
    const tries: number[] = [];
    let pauses = 0;
    const solution = await solve(EXAMPLE.params, {
      onTry: (n) => tries.push(n),
      pause: async () => {
        pauses += 1;
      },
    });
    expect(solution).toBe(EXAMPLE.solution);
    const last = Number(Buffer.from(solution, "base64url").readBigUInt64BE());
    expect(tries).toEqual([...Array(last + 1).keys()]);
    expect(pauses).toBe(last);
  });
});

describe("the parts", () => {
  it("counts the leading zero bits from the first byte's top bit", () => {
    expect(leadingZeroBits(new Uint8Array([0xff]))).toBe(0);
    expect(leadingZeroBits(new Uint8Array([0x01, 0xff]))).toBe(7);
    expect(leadingZeroBits(new Uint8Array([0x00, 0x80]))).toBe(8);
    expect(leadingZeroBits(new Uint8Array([0x00, 0x00, 0x3f]))).toBe(18);
    expect(leadingZeroBits(new Uint8Array(32))).toBe(256);
  });

  it("writes try n as an 8-byte big-endian counter", () => {
    expect(hex(solutionBytes(0))).toBe("0000000000000000");
    expect(hex(solutionBytes(0x48))).toBe("0000000000000048");
    expect(hex(solutionBytes(2 ** 40 + 1))).toBe("0000010000000001");
  });

  it("takes the first try when the difficulty is 0", async () => {
    const params = { ...EXAMPLE.params, memory_kib: 8, difficulty: 0 };
    expect(await solve(params)).toBe("AAAAAAAAAAA");
  });
});

describe("what it refuses", () => {
  const cases: [string, Partial<ChallengeParams>][] = [
    ["parallelism 2", { parallelism: 2 }],
    ["a hash of 16 bytes", { hash_bytes: 16 }],
    ["difficulty 33", { difficulty: 33 }],
    ["a negative difficulty", { difficulty: -1 }],
    ["memory below 8 KiB", { memory_kib: 4 }],
    ["memory of a fraction", { memory_kib: 1024.5 }],
    ["no iterations", { iterations: 0 }],
    ["a salt of 15 bytes", { salt: "AAECAwQFBgcICQoLDA0O" }],
    ["a salt that is not base64url", { salt: "AAECAwQFBgcICQoLDA0ODw==" }],
  ];
  it.each(cases)("%s, before any try", async (_name, change) => {
    let tries = 0;
    await expect(
      solve({ ...EXAMPLE.params, ...change }, { onTry: () => (tries += 1) }),
    ).rejects.toBeInstanceOf(ChallengeUnsupported);
    expect(tries).toBe(0);
  });

  it("stops when told to, between tries", async () => {
    let tries = 0;
    await expect(
      solve(
        { ...EXAMPLE.params, difficulty: 32 },
        { onTry: () => (tries += 1), stopped: () => tries >= 3, pause: async () => {} },
      ),
    ).rejects.toBeInstanceOf(SearchStopped);
    expect(tries).toBe(3);
  });
});
