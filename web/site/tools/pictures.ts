// SPDX-License-Identifier: AGPL-3.0-only
// Pages of the app, as pictures.sh next to this file draws them. A page of the website that
// shows one has it in itself, so that opening the page stays the one request that it makes.

import { existsSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

// A path, not a URL: the tests that run in happy-dom have its URL, which Node refuses.
const PICTURES = join(dirname(fileURLToPath(import.meta.url)), "..", "src/pictures");

export interface Picture {
  /** The file, as a data: address. */
  address: string;
  width: number;
  height: number;
}

/** The file of a page of the app, in a language. */
export const pictureFile = (language: string, name: string) =>
  join(PICTURES, language, `${name}.webp`);

/** Null when there is none of that name. */
export function readPicture(language: string, name: string): Picture | null {
  const file = pictureFile(language, name);
  if (!existsSync(file)) {
    return null;
  }
  const bytes = readFileSync(file);
  // RFC 9649, "Simple File Format (Lossy)": the only kind that pictures.sh writes.
  if (bytes.toString("latin1", 8, 16) !== "WEBPVP8 " || bytes.readUIntBE(23, 3) !== 0x9d012a) {
    throw new Error(`${file} is not a lossy WebP file`);
  }
  return {
    address: `data:image/webp;base64,${bytes.toString("base64")}`,
    width: bytes.readUInt16LE(26) & 0x3fff,
    height: bytes.readUInt16LE(28) & 0x3fff,
  };
}
