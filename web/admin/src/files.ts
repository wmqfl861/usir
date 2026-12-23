// SPDX-License-Identifier: AGPL-3.0-only
// The files a reported message names, how an encrypted one is opened, and what a file is.
// Its sender chose everything in the message and in the file. So nothing here goes by the
// name, the type or the size that a message states, only by the bytes; and a message is
// read at least as widely as the app reads it, so that nobody can send a picture that
// everyone sees and the operator does not.

import { parseMxc } from "./governance.ts";

export interface MediaTarget {
  serverName: string;
  mediaId: string;
}

/** What opens an encrypted file: the `file` object of its message (EncryptedFile in Matrix). */
export interface FileKeys {
  key: Bytes;
  iv: Bytes;
  /** The SHA-256 of the file as it is stored, encrypted. */
  sha256: Bytes;
}

export type Bytes = Uint8Array<ArrayBuffer>;

export interface Attachment {
  /** `thumbnail` is the small picture that apps show before the file: a file of its own. */
  part: "file" | "thumbnail";
  /** The address as the message has it. */
  uri: string;
  /** null when the address is none of a Matrix server's files. */
  target: MediaTarget | null;
  /** null for a file sent as it is; `incomplete` when the app cannot open it either. */
  keys: FileKeys | null | "incomplete";
  /** What the sender says about it, each left out when it is not of its kind. */
  name?: string;
  type?: string;
  size?: number;
}

/** The sender chose the content: any part of it can be of any type. */
export function asRecord(value: unknown): Record<string, unknown> | null {
  return typeof value === "object" && value !== null ? (value as Record<string, unknown>) : null;
}

/**
 * The files of a message, the ones an edit puts in their place too. A message can name one
 * both ways, encrypted and not: apps differ in which they show, so both are listed. The
 * module looks in the same places for the files it keeps with a report (kept.py); both
 * are tested with contracts/testvectors/report/attachments.json.
 */
export function attachmentsOf(content: Record<string, unknown> | undefined): Attachment[] {
  const found = new Map<string, Attachment>();
  const add = (part: Attachment["part"], source: unknown, about: Partial<Attachment>) => {
    const encrypted = asRecord(source);
    const uri = encrypted === null ? source : encrypted.url;
    if (typeof uri !== "string") {
      return;
    }
    const keys = encrypted === null ? null : keysOf(encrypted);
    // The same address with another key is another picture.
    const opens = keys === null || keys === "incomplete" ? keys : [[...keys.key], [...keys.iv]];
    const id = JSON.stringify([uri, opens]);
    if (!found.has(id)) {
      found.set(id, { ...about, part, uri, target: parseMxc(uri), keys });
    }
  };
  for (const message of [asRecord(content), asRecord(content?.["m.new_content"])]) {
    if (message !== null) {
      const info = asRecord(message.info);
      const about = { ...aboutOf(info), ...nameOf(message) };
      add("file", message.file, about);
      add("file", message.url, about);
      add("file", message.avatar_url, {});
      const small = aboutOf(asRecord(info?.thumbnail_info));
      add("thumbnail", info?.thumbnail_file, small);
      add("thumbnail", info?.thumbnail_url, small);
    }
  }
  return [...found.values()];
}

function nameOf(message: Record<string, unknown>): Pick<Attachment, "name"> {
  const name = message.filename ?? message.body;
  return typeof name === "string" && name !== "" ? { name } : {};
}

function aboutOf(info: Record<string, unknown> | null): Pick<Attachment, "type" | "size"> {
  const about: Pick<Attachment, "type" | "size"> = {};
  if (typeof info?.mimetype === "string" && info.mimetype !== "") {
    about.type = info.mimetype;
  }
  if (typeof info?.size === "number" && Number.isSafeInteger(info.size) && info.size >= 0) {
    about.size = info.size;
  }
  return about;
}

function keysOf(file: Record<string, unknown>): FileKeys | "incomplete" {
  const key = base64(asRecord(file.key)?.k, 32);
  const iv = base64(file.iv, 16);
  const sha256 = base64(asRecord(file.hashes)?.sha256, 32);
  return key === null || iv === null || sha256 === null ? "incomplete" : { key, iv, sha256 };
}

/** `length` bytes from base64 of either alphabet, padded or not; null for anything else. */
function base64(value: unknown, length: number): Bytes | null {
  if (typeof value !== "string") {
    return null;
  }
  try {
    const text = atob(value.replaceAll("-", "+").replaceAll("_", "/").replace(/=+$/, ""));
    return text.length === length ? Uint8Array.from(text, (char) => char.charCodeAt(0)) : null;
  } catch {
    return null;
  }
}

/** The file inside an encrypted one, or null when these are not the bytes that were sent. */
export async function decryptFile(stored: Bytes, keys: FileKeys): Promise<Bytes | null> {
  const digest = new Uint8Array(await crypto.subtle.digest("SHA-256", stored));
  if (!digest.every((byte, index) => byte === keys.sha256[index])) {
    return null;
  }
  const key = await crypto.subtle.importKey("raw", keys.key, "AES-CTR", false, ["decrypt"]);
  // The app's library counts in all 128 bits of the block (Ctr128BE).
  const way = { name: "AES-CTR", counter: keys.iv, length: 128 };
  return new Uint8Array(await crypto.subtle.decrypt(way, key, stored));
}

/** What the page can show, and the type and the file name extension that go with it. */
export interface Medium {
  shows: "image" | "audio" | "video";
  type: string;
  extension: string;
}

const PNG: Medium = { shows: "image", type: "image/png", extension: "png" };
const JPEG: Medium = { shows: "image", type: "image/jpeg", extension: "jpg" };
const GIF: Medium = { shows: "image", type: "image/gif", extension: "gif" };
const WEBP: Medium = { shows: "image", type: "image/webp", extension: "webp" };
const AVIF: Medium = { shows: "image", type: "image/avif", extension: "avif" };
const HEIC: Medium = { shows: "image", type: "image/heic", extension: "heic" };
const OGG: Medium = { shows: "audio", type: "audio/ogg", extension: "ogg" };
const OGG_VIDEO: Medium = { shows: "video", type: "video/ogg", extension: "ogv" };
const MP3: Medium = { shows: "audio", type: "audio/mpeg", extension: "mp3" };
const AAC: Medium = { shows: "audio", type: "audio/aac", extension: "aac" };
const WAV: Medium = { shows: "audio", type: "audio/wav", extension: "wav" };
const FLAC: Medium = { shows: "audio", type: "audio/flac", extension: "flac" };
const M4A: Medium = { shows: "audio", type: "audio/mp4", extension: "m4a" };
const MP4: Medium = { shows: "video", type: "video/mp4", extension: "mp4" };
const WEBM: Medium = { shows: "video", type: "video/webm", extension: "webm" };

const HEIC_BRANDS = ["heic", "heix", "heim", "heis", "hevc", "mif1", "msf1"];

/**
 * The kind of picture, sound or video these bytes are; null for everything else, which the
 * page does not show: an SVG or a web page, for example, could run a script. A container
 * that can hold sound or video counts as video, or the picture in it would go unseen.
 */
export function mediumOf(bytes: Bytes): Medium | null {
  const text = (from: number, to: number) => String.fromCharCode(...bytes.subarray(from, to));
  const starts = (from: number, sign: string) => text(from, from + sign.length) === sign;
  const [first = 0, second = 0, third = 0] = bytes;
  if (starts(0, "\x89PNG\r\n\x1a\n")) {
    return PNG;
  }
  if (first === 0xff && second === 0xd8 && third === 0xff) {
    return JPEG;
  }
  if (starts(0, "GIF87a") || starts(0, "GIF89a")) {
    return GIF;
  }
  if (starts(0, "RIFF")) {
    return starts(8, "WEBP") ? WEBP : starts(8, "WAVE") ? WAV : null;
  }
  if (starts(4, "ftyp")) {
    const brand = text(8, 12);
    if (brand === "avif" || brand === "avis") {
      return AVIF;
    }
    if (HEIC_BRANDS.includes(brand)) {
      return HEIC;
    }
    return brand === "M4A " ? M4A : MP4;
  }
  if (starts(0, "OggS")) {
    // The first packet, after a page header with one segment, names the codec.
    const sound = ["OpusHead", "\x01vorbis", "\x7fFLAC"].some((sign) => starts(28, sign));
    return sound ? OGG : OGG_VIDEO;
  }
  if (starts(0, "fLaC")) {
    return FLAC;
  }
  if (starts(0, "\x1aE\xdf\xa3")) {
    return WEBM;
  }
  if (first !== 0xff) {
    return starts(0, "ID3") ? MP3 : null;
  }
  // MPEG audio without a tag: eleven bits set, then the layer. AAC frames have layer 0.
  return (second & 0xe6) === 0xe2 ? MP3 : (second & 0xf6) === 0xf0 ? AAC : null;
}

/**
 * The name a file is saved under: nothing of it is the sender's. Without a kind the page
 * knows it ends in .bin, so that no double click runs it.
 */
export function savedName(target: MediaTarget, medium: Medium | null): string {
  return `${target.mediaId}.${medium?.extension ?? "bin"}`;
}
