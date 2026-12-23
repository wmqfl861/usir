// SPDX-License-Identifier: AGPL-3.0-only
// Signs JSON objects the way contracts/formats/signing.md says, with throwaway keys.

import { Buffer } from "node:buffer";
import { createPrivateKey, createPublicKey, sign } from "node:crypto";
import { canonicalJson, parseSigned } from "../tools/signed.ts";

const PKCS8 = Buffer.from("302e020100300506032b657004220420", "hex");

export class TestKey {
  readonly #key: ReturnType<typeof createPrivateKey>;
  readonly publicKey: string;

  /** The key whose 32 bytes count up from `first`. */
  constructor(first: number) {
    const seed = Buffer.from(Array.from({ length: 32 }, (_, i) => (first + i) % 256));
    this.#key = createPrivateKey({
      key: Buffer.concat([PKCS8, seed]),
      format: "der",
      type: "pkcs8",
    });
    this.publicKey = String(createPublicKey(this.#key).export({ format: "jwk" }).x);
  }

  sign<T extends object>(object: T): T & { sig: string } {
    const input = canonicalJson(parseSigned(JSON.stringify(object)));
    return { ...object, sig: sign(null, Buffer.from(input), this.#key).toString("base64url") };
  }
}
