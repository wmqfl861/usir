// @vitest-environment node
// SPDX-License-Identifier: AGPL-3.0-only
// The image in which the official server builds the pages (../Dockerfile) has what the
// build reads: only some of the files next to it go in, and only the packages that are no
// devDependencies. Without one of them the pages would build here and not there.

import { readdirSync, readFileSync } from "node:fs";
import { dirname, join, relative } from "node:path";
import { describe, expect, it } from "vitest";

const SITE = join(import.meta.dirname, "..");
const WEB = join(SITE, "..");

const read = (file: string) => readFileSync(join(WEB, file), "utf8");
const dockerfile = read("site/Dockerfile");

/** What a source of the site imports: a file by its path in web/, a package by its name. */
function importsOf(file: string): string[] {
  return [...read(file).matchAll(/\b(?:from|import)\s*\(?\s*"([^"]+)"/g)].map(([, name = ""]) =>
    name.startsWith(".") ? relative(WEB, join(WEB, dirname(file), name)) : name,
  );
}

const own = ["site/src", "site/tools"].flatMap((directory) =>
  readdirSync(join(WEB, directory), { encoding: "utf8", recursive: true })
    .filter((name) => /\.tsx?$/.test(name))
    .map((name) => join(directory, name)),
);
const files = new Set(own);
const packages = new Set<string>();
for (const file of files) {
  for (const name of importsOf(file)) {
    if (name.includes("/") && name.endsWith(".ts")) {
      files.add(name);
    } else if (!name.startsWith("node:") && !name.endsWith(".css")) {
      packages.add(name.replace(/^(@[^/]+\/[^/]+|[^@/][^/]*).*$/, "$1"));
    }
  }
}

describe("the image that builds the pages", () => {
  it("has the files from outside this directory", () => {
    const imported = [...files].filter((file) => !file.startsWith("site/"));
    // What the build reads itself, such as the icon.
    const named = own.flatMap((file) =>
      [...read(file).matchAll(/"(?:\.\.\/)+(shared\/[^"]+)"/g)].map(([, name = ""]) => name),
    );
    const outside = [...new Set([...imported, ...named])].sort();
    const [, copied = ""] = /^COPY (.+) \/src\/shared\/$/m.exec(dockerfile) ?? [];
    expect(imported.length).toBeGreaterThan(0);
    expect(outside).toContain("shared/icon.svg");
    expect(copied.split(" ").sort()).toEqual(outside);
    const [, ignored = ""] = /^\*\n([\s\S]*)$/m.exec(read("site/Dockerfile.dockerignore")) ?? [];
    expect(ignored.split("\n").filter((line) => line.startsWith("!shared/"))).toEqual(
      copied.split(" ").map((name) => `!${name}`),
    );
  });

  it("has the packages", () => {
    const { dependencies } = JSON.parse(read("site/package.json"));
    expect(packages.size).toBeGreaterThan(0);
    expect(Object.keys(dependencies).sort()).toEqual([...packages].sort());
    expect(dockerfile).toContain("npm ci --omit=dev ");
  });

  it("has the Node of the other pages", () => {
    const base = (text: string) => /^FROM (node:\S+)/m.exec(text)?.[1];
    expect(base(dockerfile)).toBeTruthy();
    expect(base(dockerfile)).toBe(base(read("admin/Dockerfile")));
    expect(read("site/.nvmrc")).toBe(read("admin/.nvmrc"));
  });
});
