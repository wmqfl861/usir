// SPDX-License-Identifier: AGPL-3.0-only
// Which files a message names, opening an encrypted one, and telling what a file is.
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";
import {
  attachmentsOf,
  type Bytes,
  decryptFile,
  type FileKeys,
  mediumOf,
  savedName,
} from "../src/files.ts";

const bytes = (...values: number[]): Bytes => Uint8Array.from(values);
const ascii = (text: string): Bytes => Uint8Array.from(text, (char) => char.charCodeAt(0));

/** What the tests of the app's library (matrix-sdk-crypto) decrypt: one file, its `file`. */
const SAMPLE = bytes(
  ...[179, 154, 118, 127, 186, 127, 110, 33, 203, 33, 33, 134, 67],
  ...[100, 173, 46, 235, 27, 215, 172, 36, 26, 75, 47, 33, 160],
);
const SAMPLE_FILE = {
  v: "v2",
  url: "mxc://hs1.usir.test/AbCdEf",
  key: {
    kty: "oct",
    alg: "A256CTR",
    ext: true,
    k: "Voq2nkPme_x8no5-Tjq_laDAdxE6iDbxnlQXxwFPgE4",
    key_ops: ["decrypt", "encrypt"],
  },
  iv: "i0DovxYdJEcAAAAAAAAAAA",
  hashes: { sha256: "ANdt819a8bZl4jKy3Z+jcqtiNICa2y0AW4BBJ/iQRAU" },
};

function keysOf(file: unknown): FileKeys {
  const keys = attachmentsOf({ file })[0]?.keys;
  if (keys === null || keys === undefined || keys === "incomplete") {
    throw new Error("no keys");
  }
  return keys;
}

/** Messages, each with the files that the module keeps when it is reported. */
const REPORTED = JSON.parse(
  readFileSync(
    resolve(import.meta.dirname, "../../../contracts/testvectors/report/attachments.json"),
    "utf8",
  ),
) as {
  messages: {
    id: string;
    content: Record<string, unknown>;
    files: { server_name: string; media_id: string }[];
  }[];
};

describe("the files of a message", () => {
  it("are those the module keeps when it is reported", () => {
    expect(REPORTED.messages.length).toBeGreaterThan(30);
    for (const { id, content, files } of REPORTED.messages) {
      const listed = attachmentsOf(content).flatMap(({ target }) =>
        target === null ? [] : [`${target.serverName}/${target.mediaId}`],
      );
      expect([...new Set(listed)], id).toEqual(
        files.map((file) => `${file.server_name}/${file.media_id}`),
      );
    }
  });

  it.each([
    ["no content", undefined],
    ["a text", { msgtype: "m.text", body: "你好" }],
    ["nothing where a file would be", { url: null, file: null, info: null, "m.new_content": null }],
    ["other things there", { url: 5, file: { key: {}, iv: "" }, info: "x", "m.new_content": 1 }],
    ["and in place of a thumbnail", { info: { thumbnail_url: true, thumbnail_file: [] } }],
  ])("are none with %s", (_what, content) => {
    expect(attachmentsOf(content)).toEqual([]);
  });

  it("come with what the sender says about them", () => {
    const content = {
      msgtype: "m.image",
      body: "看这张",
      filename: "cat.jpg",
      url: "mxc://hs1.usir.test/AbCdEf",
      info: {
        mimetype: "image/jpeg",
        size: 2_400_000,
        thumbnail_url: "mxc://hs1.usir.test/Small",
        thumbnail_info: { mimetype: "image/webp", size: 9_000 },
      },
    };
    expect(attachmentsOf(content)).toEqual([
      {
        part: "file",
        uri: "mxc://hs1.usir.test/AbCdEf",
        target: { serverName: "hs1.usir.test", mediaId: "AbCdEf" },
        keys: null,
        name: "cat.jpg",
        type: "image/jpeg",
        size: 2_400_000,
      },
      {
        part: "thumbnail",
        uri: "mxc://hs1.usir.test/Small",
        target: { serverName: "hs1.usir.test", mediaId: "Small" },
        keys: null,
        type: "image/webp",
        size: 9_000,
      },
    ]);
  });

  it("have the body for a name when the message gives none, and nothing that is no claim", () => {
    const url = "mxc://hs1.usir.test/AbCdEf";
    expect(attachmentsOf({ url, body: "语音消息" })[0]?.name).toBe("语音消息");
    for (const odd of [
      { body: 5, info: { size: -1, mimetype: "" } },
      { body: "", info: { size: 1.5, mimetype: ["image/png"] } },
      { info: { size: "9" } },
    ]) {
      const [file] = attachmentsOf({ url, ...odd });
      expect(file).toEqual({
        part: "file",
        uri: url,
        target: { serverName: "hs1.usir.test", mediaId: "AbCdEf" },
        keys: null,
      });
    }
  });

  it("are all there when a message names one both ways, or an edit puts another in its place", () => {
    const thumbnail = { ...SAMPLE_FILE, url: "mxc://hs1.usir.test/Small" };
    const content = {
      file: SAMPLE_FILE,
      url: "mxc://hs1.usir.test/Plain",
      info: { thumbnail_file: thumbnail, thumbnail_url: "mxc://hs1.usir.test/PlainSmall" },
      "m.new_content": {
        file: { ...SAMPLE_FILE, url: "mxc://hs1.usir.test/New" },
        info: { thumbnail_file: thumbnail }, // the same one: listed once
      },
    };
    expect(attachmentsOf(content).map((file) => [file.part, file.uri, file.keys !== null])).toEqual(
      [
        ["file", "mxc://hs1.usir.test/AbCdEf", true],
        ["file", "mxc://hs1.usir.test/Plain", false],
        ["thumbnail", "mxc://hs1.usir.test/Small", true],
        ["thumbnail", "mxc://hs1.usir.test/PlainSmall", false],
        ["file", "mxc://hs1.usir.test/New", true],
      ],
    );
  });

  it("are two when one address comes with two keys: each opens another picture", () => {
    const other = { ...SAMPLE_FILE, key: { ...SAMPLE_FILE.key, k: "A".repeat(43) } };
    const files = attachmentsOf({ file: SAMPLE_FILE, "m.new_content": { file: other } });
    expect(files.map((file) => file.uri)).toEqual([SAMPLE_FILE.url, SAMPLE_FILE.url]);
  });

  it("include a picture of a room or a member", () => {
    expect(attachmentsOf({ avatar_url: "mxc://hs1.usir.test/Face" })).toMatchObject([
      { part: "file", uri: "mxc://hs1.usir.test/Face", keys: null },
    ]);
  });

  it("can have an address that is not a server's file: it is shown, never opened", () => {
    for (const uri of ["https://evil.example/x.png", "mxc://hs1.usir.test/a/../b", "data:,x"]) {
      expect(attachmentsOf({ url: uri })).toMatchObject([{ uri, target: null }]);
    }
  });

  it("say so when their key is no use, to the app neither", () => {
    for (const change of [
      { key: { k: "short" } },
      { key: null },
      { iv: "i0DovxYdJEc" },
      { iv: 7 },
      { hashes: {} },
      { hashes: { sha256: "!" } },
    ]) {
      expect(attachmentsOf({ file: { ...SAMPLE_FILE, ...change } })[0]?.keys).toBe("incomplete");
    }
  });
});

describe("an encrypted file", () => {
  it("opens the way the app's library opens it", async () => {
    const opened = await decryptFile(SAMPLE, keysOf(SAMPLE_FILE));
    expect(opened).toEqual(ascii("It's a secret to everybody"));
  });

  it("opens with padded base64 and with either alphabet, as in the app", async () => {
    const file = {
      ...SAMPLE_FILE,
      key: { k: `${SAMPLE_FILE.key.k.replaceAll("_", "/").replaceAll("-", "+")}=` },
      iv: `${SAMPLE_FILE.iv}==`,
      hashes: { sha256: `${SAMPLE_FILE.hashes.sha256}=` },
    };
    expect(await decryptFile(SAMPLE, keysOf(file))).toEqual(ascii("It's a secret to everybody"));
  });

  it("does not open when the bytes are not the ones that were sent", async () => {
    const changed = SAMPLE.slice();
    changed[25] = 161;
    expect(await decryptFile(changed, keysOf(SAMPLE_FILE))).toBeNull();
    expect(await decryptFile(SAMPLE.slice(0, 25), keysOf(SAMPLE_FILE))).toBeNull();
    expect(await decryptFile(bytes(), keysOf(SAMPLE_FILE))).toBeNull();
  });

  it("counts on past the last block number, as the app's library does", async () => {
    // 48 zero bytes with a counter that starts at its highest value: block 2 has counter 0.
    const key = await crypto.subtle.importKey("raw", new Uint8Array(32), "AES-CTR", false, [
      "encrypt",
    ]);
    const block = async (counter: Bytes) =>
      new Uint8Array(
        await crypto.subtle.encrypt(
          { name: "AES-CTR", counter, length: 64 },
          key,
          new Uint8Array(16),
        ),
      );
    const last = new Uint8Array(16).fill(255);
    const one = new Uint8Array(16);
    one[15] = 1;
    const expected = [last, new Uint8Array(16), one];
    const stream = (await Promise.all(expected.map(block))).flatMap((part) => [...part]);
    const stored = new Uint8Array(48);
    const sha256 = new Uint8Array(await crypto.subtle.digest("SHA-256", stored));
    const opened = await decryptFile(stored, { key: new Uint8Array(32), iv: last, sha256 });
    expect(opened).toEqual(Uint8Array.from(stream));
  });
});

describe("what a file is", () => {
  const box = (brand: string) => ascii(`\x00\x00\x00\x1cftyp${brand}\x00\x00\x02\x00`);
  const ogg = (packet: string) => ascii(`OggS${"\x00".repeat(22)}\x01\x13${packet}`);

  it.each([
    ["image/png", "image", ascii("\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR")],
    ["image/jpeg", "image", bytes(0xff, 0xd8, 0xff, 0xe0, 0, 16)],
    ["image/gif", "image", ascii("GIF89a\x01\x00\x01\x00")],
    ["image/gif", "image", ascii("GIF87a\x01\x00\x01\x00")],
    ["image/webp", "image", ascii("RIFF\x24\x00\x00\x00WEBPVP8 ")],
    ["image/avif", "image", box("avif")],
    ["image/heic", "image", box("heic")],
    ["image/heic", "image", box("mif1")],
    ["audio/ogg", "audio", ogg("OpusHead\x01\x01")],
    ["audio/ogg", "audio", ogg("\x01vorbis\x00")],
    ["video/ogg", "video", ogg("\x80theora\x03")],
    ["audio/mpeg", "audio", ascii("ID3\x04\x00\x00")],
    ["audio/mpeg", "audio", bytes(0xff, 0xfb, 0x90, 0x64)],
    ["audio/aac", "audio", bytes(0xff, 0xf1, 0x50, 0x80)],
    ["audio/wav", "audio", ascii("RIFF\x24\x00\x00\x00WAVEfmt ")],
    ["audio/flac", "audio", ascii("fLaC\x00\x00\x00\x22")],
    ["audio/mp4", "audio", box("M4A ")],
    // Either could hold sound alone; a picture in it must not go unseen.
    ["video/mp4", "video", box("isom")],
    ["video/mp4", "video", box("mp42")],
    ["video/webm", "video", bytes(0x1a, 0x45, 0xdf, 0xa3, 0x9f)],
  ])("%s", (type, shows, file) => {
    expect(mediumOf(file)).toMatchObject({ type, shows });
  });

  it.each([
    ["nothing", bytes()],
    ["a single byte", bytes(0xff)],
    ["an SVG, which can hold a script", ascii('<svg xmlns="http://www.w3.org/2000/svg"/>')],
    ["a web page", ascii("<!DOCTYPE html><script>alert(1)</script>")],
    ["a PDF", ascii("%PDF-1.7")],
    ["a program", ascii("MZ\x90\x00")],
    ["a text in UTF-16", bytes(0xff, 0xfe, 0x60, 0x4f)],
    ["another RIFF file", ascii("RIFF\x24\x00\x00\x00AVI LIST")],
  ])("unknown for %s", (_what, file) => {
    expect(mediumOf(file)).toBeNull();
  });

  it("gives the saved file a name that is not its sender's", () => {
    const target = { serverName: "hs1.usir.test", mediaId: "AbCdEf" };
    expect(savedName(target, mediumOf(ascii("GIF89a")))).toBe("AbCdEf.gif");
    expect(savedName(target, null)).toBe("AbCdEf.bin");
  });
});
