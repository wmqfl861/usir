// @vitest-environment node
// SPDX-License-Identifier: AGPL-3.0-only
// The signed list of the server's release (tools/server-release.ts) against the vectors
// that the installer and the module are tested with, and what a build says without the
// project's keys.

import { readFileSync } from "node:fs";
import { mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { ConfigError, serverReleaseFromEnv } from "../tools/config.ts";
import { readServerRelease, ServerReleaseError } from "../tools/server-release.ts";

interface Case {
  id: string;
  trusted: string[];
  text: string;
  manifest?: { release: number; date: string; install_sha256: string };
  error?: string;
}

const CASES: Case[] = JSON.parse(
  readFileSync(
    new URL("../../../contracts/testvectors/server-release/manifest.json", import.meta.url),
    "utf8",
  ),
).read;
const SIGNED = CASES.find((c) => c.id === "signed") as Case;

const reasonOf = (text: string, trusted: readonly string[]) => {
  try {
    readServerRelease(text, trusted);
  } catch (error) {
    expect(error).toBeInstanceOf(ServerReleaseError);
    return (error as ServerReleaseError).reason;
  }
  return null;
};

describe("the list of the server's release", () => {
  it("has vectors of both kinds", () => {
    expect(CASES.filter((c) => c.manifest !== undefined).length).toBeGreaterThan(5);
    expect(CASES.filter((c) => c.error !== undefined).length).toBeGreaterThan(10);
  });

  it.each(CASES.map((c) => [c.id, c] as const))("is read like the vectors say: %s", (_, c) => {
    if (c.manifest === undefined) {
      expect(reasonOf(c.text, c.trusted)).toBe(c.error);
      return;
    }
    expect(readServerRelease(c.text, c.trusted)).toEqual({
      release: c.manifest.release,
      date: c.manifest.date,
      installSha256: c.manifest.install_sha256,
    });
  });

  it("is refused when it is too long, or when nobody is trusted", () => {
    const long = `{"a":"${"x".repeat(64 * 1024)}","sig":"x"}\n`;
    expect(reasonOf(long, SIGNED.trusted)).toBe("not_a_manifest");
    expect(reasonOf(SIGNED.text, [])).toBe("bad_signature");
  });
});

describe("the build", () => {
  let dir = "";
  let env = {};
  beforeAll(async () => {
    dir = await mkdtemp(join(tmpdir(), "usir-site-"));
    env = { USIR_SITE_SERVER_RELEASE: join(dir, "signed-release.json") };
    await writeFile(join(dir, "signed-release.json"), SIGNED.text);
  });
  afterAll(() => rm(dir, { recursive: true, force: true }));

  it("takes the release from the file that it is given", async () => {
    expect(await serverReleaseFromEnv(env, SIGNED.trusted)).toMatchObject({
      release: SIGNED.manifest?.release,
    });
    expect(await serverReleaseFromEnv({}, SIGNED.trusted)).toBeNull();
    expect(await serverReleaseFromEnv({ USIR_SITE_SERVER_RELEASE: "" }, undefined)).toBeNull();
  });

  it("stops without keys to check it with, or when they have not signed it", async () => {
    for (const keys of [undefined, [], "key"]) {
      await expect(serverReleaseFromEnv(env, keys)).rejects.toThrow(ConfigError);
    }
    const others = CASES.find((c) => c.id === "keys-changed-once/installed-since") as Case;
    await expect(serverReleaseFromEnv(env, others.trusted)).rejects.toThrow(ServerReleaseError);
  });
});
