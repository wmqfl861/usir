// @vitest-environment node
// SPDX-License-Identifier: AGPL-3.0-only
// There is one U社 for every country, and no text of the website speaks of another
// edition. The app's own texts and its name are looked at by the app's tests
// (app/test/platform/app_name_test.dart).

import { readdirSync, readFileSync } from "node:fs";
import { expect, it } from "vitest";

const SITE = new URL("../", import.meta.url);

/** How a second edition would be told from this one. */
const EDITION =
  /(海外|国际|国内|大陆|中国)版|(overseas|international|global|mainland|china) (edition|version)/i;

const texts = ["content/", "src/", "tools/"].flatMap((directory) =>
  readdirSync(new URL(directory, SITE), { recursive: true, encoding: "utf8" })
    .filter((name) => /\.(md|ts|html)$/.test(name))
    .map((name) => directory + name),
);

it("has texts to look through", () => {
  expect(texts).toContain("content/en/home.md");
  expect(texts).toContain("content/zh/home.md");
  expect(texts).toContain("src/strings.ts");
});

it.each(texts)("speaks of one U社 only (%s)", (name) => {
  expect(EDITION.exec(readFileSync(new URL(name, SITE), "utf8"))?.[0]).toBeUndefined();
});
