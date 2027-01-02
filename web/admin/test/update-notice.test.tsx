// SPDX-License-Identifier: AGPL-3.0-only
// The version of the server: what the notice says while a security update is missing, and
// what the overview says of every answer that getUpdates can give.
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { render } from "preact";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import {
  COMMON_TEXT as C,
  formatTime,
  OVERVIEW_TEXT as O,
  UPDATE_TEXT as U,
} from "../src/strings.ts";
import * as en from "../src/texts/en.ts";
import * as zh from "../src/texts/zh.ts";
import { ServerVersion, STALE_MS, UpdateNotice } from "../src/update-notice.tsx";
import type { Updates } from "../src/updates.ts";

/** What the server writes to its operator about a missing security update (WP1). */
const letter = (language: string) =>
  readFileSync(
    resolve(
      import.meta.dirname,
      `../../../server/synapse-modules/usir_synapse/auth/texts/update_email.${language}.txt`,
    ),
    "utf8",
  );

let root: HTMLElement;

beforeEach(() => {
  root = document.createElement("div");
  document.body.append(root);
});

afterEach(() => {
  render(null, root);
  root.remove();
});

const NEWEST: Updates = { release: 1, date: "2026-12-23", checking: true, checked_ts: Date.now() };
const NEWER: Updates = { ...NEWEST, newer: { release: 2, date: "2027-01-10", security: false } };
const MISSING: Updates = { ...NEWEST, newer: { release: 2, date: "2027-01-10", security: true } };

describe("the notice", () => {
  it("says which versions, why it matters and how to upgrade", () => {
    render(<UpdateNotice updates={{ value: MISSING }} />, root);

    expect(root.querySelector("[role=alert]")?.textContent).toBe(
      `${U.missing} ${U.missingWhy(1, 2, "2027-01-10")}`,
    );
    expect(root.querySelector("details pre")?.textContent).toBe(U.command);
    const link = root.querySelector("a");
    expect(link?.href).toBe(U.releasesUrl);
    expect(link?.target).toBe("_blank");
    expect(link?.rel).toBe("noreferrer");
  });

  it.each([
    ["zh", zh],
    ["en", en],
  ] as const)(
    "gives the command and the address of the server's letter to its operator, in %s",
    (language, { UPDATE_TEXT }) => {
      expect(letter(language)).toContain(`\n${UPDATE_TEXT.command}\n`);
      expect(letter(language)).toContain(`\n${UPDATE_TEXT.releasesUrl}\n`);
    },
  );

  it.each([
    ["while the answer is on its way", null],
    ["without an answer", { failed: true }],
    ["on the newest version", { value: NEWEST }],
    ["when the newer version closed no hole", { value: NEWER }],
  ] as const)("is not there %s", (_, updates) => {
    render(<UpdateNotice updates={updates} />, root);
    expect(root.innerHTML).toBe("");
  });
});

describe("the overview's section", () => {
  const { checked_ts: _, ...NEVER } = NEWEST;
  const text = () => root.querySelector(".version")?.textContent ?? "";

  it.each([
    ["nothing newer", NEWEST, U.newest(formatTime(NEWEST.checked_ts ?? 0))],
    ["a newer version", NEWER, U.newer(2, "2027-01-10")],
    ["a security update", MISSING, U.insecure],
    ["no answer yet", NEVER, U.unknown],
    ["a server that does not look", { ...NEVER, checking: false }, U.unwatched],
  ] as const)("knows of %s", (_, updates, says) => {
    render(<ServerVersion updates={{ value: updates }} now={Date.now()} />, root);
    expect(text()).toContain(U.installed(1, "2026-12-23"));
    expect(text()).toContain(says);
    expect(root.querySelector("a")?.href).toBe(U.releasesUrl);
    // The notice above has the steps of a security update.
    expect(root.querySelector("details") !== null).toBe(updates === NEWER);
  });

  it("says so when the server has got no answer for days", () => {
    const at = (age: number) => {
      const checked_ts = 1_800_000_000_000;
      const updates = { value: { ...NEWEST, checked_ts } };
      render(<ServerVersion updates={updates} now={checked_ts + age} />, root);
      return formatTime(checked_ts);
    };
    const recent = at(STALE_MS - 60_000);
    expect(text()).toContain(U.newest(recent));
    const old = at(STALE_MS + 60_000);
    expect(text()).toContain(U.stale(old));
  });

  it("says when it is being read and when it cannot be", () => {
    render(<ServerVersion updates={null} now={0} />, root);
    expect(text()).toContain(C.loading);
    render(<ServerVersion updates={{ failed: true }} now={0} />, root);
    expect(text()).toContain(O.unavailable);
    expect(text()).not.toContain(C.loading);
  });
});
