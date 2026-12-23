// SPDX-License-Identifier: AGPL-3.0-only
// Checks a signed JSON object as contracts/formats/signing.md says: canonical JSON of the
// object without its `sig`, and strict Ed25519. Tested with the vectors of
// contracts/testvectors/signing/.

import { Buffer } from "node:buffer";
import { createPublicKey, verify } from "node:crypto";

export type Json = null | boolean | number | string | readonly Json[] | JsonObject;
/** A Map, so that no key means anything to JavaScript (`__proto__`). */
export type JsonObject = ReadonlyMap<string, Json>;

export class SignedError extends Error {
  override name = "SignedError";
}

const MAX_DEPTH = 128;

/** One token after white space: punctuation, a string, a number or a word. */
const TOKEN =
  /[ \t\n\r]*(?:([{}[\],:])|("(?:[^"\\\p{Cc}]|[\u007f-\u009f]|\\(?:["\\/bfnrt]|u[0-9a-fA-F]{4}))*")|(-?(?:0|[1-9][0-9]*)(?![0-9.eE]))|(true|false|null)(?![A-Za-z]))/uy;

/** The JSON text of a signed object; what canonical JSON does not allow is refused. */
export function parseSigned(text: string): JsonObject {
  let at = 0;
  const next = (): RegExpExecArray => {
    TOKEN.lastIndex = at;
    const token = TOKEN.exec(text);
    if (token === null) {
      throw new SignedError(`not canonical JSON at character ${at}`);
    }
    at = TOKEN.lastIndex;
    return token;
  };
  const string = (token: RegExpExecArray): string => {
    if (token[2] === undefined) {
      throw new SignedError(`a key is missing at character ${at}`);
    }
    const value: string = JSON.parse(token[2]);
    if (/\p{Surrogate}/u.test(value)) {
      throw new SignedError("a string is not valid Unicode");
    }
    return value;
  };
  const punctuation = (allowed: string): string => {
    const mark = next()[1];
    if (mark === undefined || !allowed.includes(mark)) {
      throw new SignedError(`expected ${[...allowed].join(" or ")} at character ${at}`);
    }
    return mark;
  };
  const peeksAt = (mark: string): boolean => {
    const before = at;
    const found = next()[1] === mark;
    if (!found) {
      at = before;
    }
    return found;
  };
  /** `depth`: how many objects and lists the value stands in. */
  const value = (token: RegExpExecArray, depth: number): Json => {
    if ((token[1] === "{" || token[1] === "[") && depth === MAX_DEPTH) {
      throw new SignedError(`nested deeper than ${MAX_DEPTH}`);
    }
    if (token[1] === "{") {
      const object = new Map<string, Json>();
      if (!peeksAt("}")) {
        do {
          const key = string(next());
          if (object.has(key)) {
            throw new SignedError("a key stands twice in one object");
          }
          punctuation(":");
          object.set(key, value(next(), depth + 1));
        } while (punctuation(",}") === ",");
      }
      return object;
    }
    if (token[1] === "[") {
      const list: Json[] = [];
      if (!peeksAt("]")) {
        do {
          list.push(value(next(), depth + 1));
        } while (punctuation(",]") === ",");
      }
      return list;
    }
    if (token[3] !== undefined) {
      const number = Number(token[3]);
      if (!Number.isSafeInteger(number)) {
        throw new SignedError("an integer is out of range");
      }
      return number;
    }
    if (token[4] !== undefined) {
      return JSON.parse(token[4]);
    }
    return string(token);
  };
  const parsed = value(next(), 0);
  if (/[^ \t\n\r]/.test(text.slice(at))) {
    throw new SignedError("something follows the object");
  }
  if (!(parsed instanceof Map)) {
    throw new SignedError("not a JSON object");
  }
  return parsed;
}

/** Canonical JSON: keys in the order of their code points, which is that of their UTF-8. */
export function canonicalJson(value: Json): string {
  if (Array.isArray(value)) {
    return `[${value.map(canonicalJson).join(",")}]`;
  }
  if (value instanceof Map) {
    const entries = [...(value as JsonObject)].sort(([a], [b]) =>
      Buffer.compare(Buffer.from(a), Buffer.from(b)),
    );
    return `{${entries.map(([k, v]) => `${JSON.stringify(k)}:${canonicalJson(v)}`).join(",")}}`;
  }
  return JSON.stringify(value);
}

/** 32 and 64 bytes as unpadded base64url, the unused bits of the last character zero. */
export const PUBLIC_KEY = /^[A-Za-z0-9_-]{42}[AEIMQUYcgkosw048]$/;
export const SIGNATURE = /^[A-Za-z0-9_-]{85}[AQgw]$/;

/** The points of small order, in every encoding there is, without the sign bit. */
const SMALL_ORDER = new Set([
  "0000000000000000000000000000000000000000000000000000000000000000",
  "0100000000000000000000000000000000000000000000000000000000000000",
  "26e8958fc2b227b045c3f489f2ef98f0d5dfac05d3c63339b13802886d53fc05",
  "c7176a703d4dd84fba3c0b760d10670f2a2053fa2c39ccc64ec7fd7792ac037a",
  "ecffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff7f",
  "edffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff7f",
  "eeffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff7f",
]);

function hasSmallOrder(point: Buffer): boolean {
  const y = Buffer.from(point);
  y.writeUInt8(y.readUInt8(31) & 0x7f, 31);
  return SMALL_ORDER.has(y.toString("hex"));
}

/** Throws unless `publicKey` signed the object for this purpose. */
export function checkSignature(object: JsonObject, ctx: string, publicKey: string): void {
  if (object.get("ctx") !== ctx) {
    throw new SignedError(`ctx is not ${ctx}`);
  }
  const sig = object.get("sig");
  if (typeof sig !== "string" || !SIGNATURE.test(sig)) {
    throw new SignedError("sig is not an Ed25519 signature in unpadded base64url");
  }
  if (!PUBLIC_KEY.test(publicKey)) {
    throw new SignedError("the public key is not 32 bytes in unpadded base64url");
  }
  const signature = Buffer.from(sig, "base64url");
  const signed = new Map([...object].filter(([key]) => key !== "sig"));
  // OpenSSL checks S < L and the equation without the cofactor, but takes keys and R of
  // small order, which signing.md does not.
  const refused =
    hasSmallOrder(Buffer.from(publicKey, "base64url")) || hasSmallOrder(signature.subarray(0, 32));
  const key = createPublicKey({
    key: { kty: "OKP", crv: "Ed25519", x: publicKey },
    format: "jwk",
  });
  if (refused || !verify(null, Buffer.from(canonicalJson(signed)), key, signature)) {
    throw new SignedError("the signature is not by this key");
  }
}
