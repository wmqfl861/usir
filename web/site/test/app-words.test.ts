// SPDX-License-Identifier: AGPL-3.0-only
// The pages about deleting an account and about child safety send people to places in the
// app, by the names that stand there. The app has its texts elsewhere and may change them,
// so they are compared.

import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import * as consoleEn from "../../admin/src/texts/en.ts";
import * as consoleZh from "../../admin/src/texts/zh.ts";
import { DELETION, LANDING } from "../src/strings.ts";
import { readText } from "../tools/pages.ts";

describe.each(["zh", "en"] as const)("the names of places in the app (%s)", (language) => {
  const inApp = (feature: string, key: string): string => {
    const file = `../../../app/lib/features/${feature}/l10n/${feature}_${language}.arb`;
    return JSON.parse(readFileSync(new URL(file, import.meta.url), "utf8"))[key];
  };
  const named = (name: string) => (language === "zh" ? `“${name}”` : name);
  const me = named(inApp("me", "meTab"));
  const words = DELETION[language];

  it("are those of the way to delete an account", () => {
    for (const text of [words.inApp, words.noScript, words.keyText[0]]) {
      expect(text).toContain(me);
      expect(text).toContain(named(inApp("security", "securityDelete")));
    }
    expect(words.keyText[0]).toContain(inApp("account", "accountMethodKey").toLowerCase());
  });

  it("are those of the way to another login passphrase", () => {
    const passphrase = inApp("security", "securityGuard").toLowerCase();
    expect(words.guardNote.toLowerCase()).toContain(passphrase);
    expect(words.guardForgotten).toContain(me);
    expect(words.guardForgotten).toContain(named(inApp("security", "securityAccount")));
  });

  it("are those of what a contact link leads to", () => {
    const start = inApp("messages", "messagesPersonChat").toLowerCase();
    expect(LANDING[language].userText).toContain(start);
  });

  it("are those of the ways to report what harms a child", () => {
    const { text } = readText(language, "child-safety").body;
    for (const key of ["reportsReport", "reportsCommunityRow", "reportsMinors"]) {
      expect(text).toContain(`“${inApp("reports", key)}”`);
    }
    // Whoever reads the report sees the reason that the reporter chose.
    const { REASON_LABELS } = language === "zh" ? consoleZh : consoleEn;
    expect(REASON_LABELS.minors).toBe(inApp("reports", "reportsMinors"));
  });
});
