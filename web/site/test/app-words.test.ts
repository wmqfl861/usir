// SPDX-License-Identifier: AGPL-3.0-only
// The page about deleting an account and the texts for users (the privacy policy, the
// rules, the pages about suspensions and about child safety) send people to places in the
// app, by the names that stand there. The app has its texts elsewhere and may change them,
// so they are compared.

import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import * as consoleEn from "../../admin/src/texts/en.ts";
import * as consoleZh from "../../admin/src/texts/zh.ts";
import { DELETION, LANDING } from "../src/strings.ts";
import { readText, type TextPage } from "../tools/pages.ts";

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

  it("are those of the way to paste a link, where the page cannot open the app", () => {
    const { copied, invalidText } = LANDING[language];
    for (const text of [copied, invalidText]) {
      expect(text).toContain(`“${inApp("scan", "scanTitle")}”`);
      expect(text).toContain(`“${inApp("scan", "scanPaste")}”`);
    }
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

  it("are those of a message that the server refused to take back", () => {
    const { text } = readText(language, "privacy").body;
    expect(text).toContain(`“${inApp("conversation", "conversationNotRecalled")}”`);
  });

  it("are those of what is left of a message that an operator deletes", () => {
    const { DELETION_TEXT } = language === "zh" ? consoleZh : consoleEn;
    const left = inApp("conversation", "conversationDeletedByOperator");
    expect(DELETION_TEXT.plain).toContain(`“${left}”`);
  });

  it("are those of the reasons for a report, which are what the rules do not allow", () => {
    const { text } = readText(language, "rules").body;
    const [, list = ""] = /<h2 id="prohibited">.*?<ul>(.*?)<\/ul>/s.exec(text) ?? [];
    const named = [...list.matchAll(/<li><strong>(.*?)[：:]<\/strong>/g)].map((m) => m[1]);
    // In the order of the app's own list, which has "something else" last.
    const reasons = ["Spam", "Scam", "Harassment", "Hate", "Violence", "Sexual", "Minors"];
    const rest = ["Illegal", "Impersonation", "Other"];
    expect(named).toEqual([...reasons, ...rest].map((one) => inApp("reports", `reports${one}`)));
  });

  it.each<[TextPage, readonly (readonly [string, string])[]]>([
    [
      "help",
      [
        ["account", "accountCodeResend"],
        ["backup", "backupExport"],
        ["me", "meTab"],
        ["me", "meNotifications"],
        ["me", "mePrivacy"],
        ["me", "meOwnData"],
        ["me", "meAbout"],
        ["me", "meServer"],
        ["me", "meStorage"],
        ["messages", "messagesMute"],
        ["moving", "movingPhone"],
        ["moving", "movingFile"],
        ["moving", "movingServer"],
        ["moving", "movingNone"],
        ["reports", "reportsOperators"],
        ["scan", "scanTitle"],
        ["scan", "scanPaste"],
        ["security", "securityAccount"],
        ["security", "securityAppLock"],
        ["security", "securityDelete"],
        ["updates", "updatesTitle"],
      ],
    ],
    [
      "rules",
      [
        ["reports", "reportsReport"],
        ["reports", "reportsCommunityRow"],
        ["me", "meServer"],
      ],
    ],
    [
      "privacy",
      [
        ["communities", "communitiesByOperator"],
        ["conversation", "conversationNudge"],
        ["me", "meServer"],
        ["me", "meTab"],
        ["messages", "messagesHideIp"],
        ["messages", "messagesNeverServer"],
        ["reports", "reportsOperators"],
        ["security", "securityDelete"],
        ["security", "securityDevices"],
      ],
    ],
    [
      "appeals",
      [
        ["community_admin", "adminManage"],
        ["community_admin", "adminListing"],
        ["me", "meTab"],
        ["messages", "messagesHideIp"],
        ["messages", "messagesNeverServer"],
        ["reports", "reportsOperators"],
      ],
    ],
    [
      "self-host",
      [
        ["me", "meTab"],
        ["me", "mePrivacy"],
        ["me", "meOwnData"],
        ["me", "meNotifications"],
        ["me", "meNoticeOwn"],
        ["me", "meServer"],
        ["messages", "messagesHideIp"],
      ],
    ],
  ])("are those that the page %s sends people to", (page, places) => {
    const { text } = readText(language, page).body;
    for (const [feature, key] of places) {
      expect(text).toContain(`“${inApp(feature, key)}”`);
    }
  });

  it.each([
    ["rules", "accountRules"],
    ["privacy", "accountPrivacy"],
  ] as const)("are those of the page %s, which people agree to there", (page, key) => {
    const { title } = readText(language, page);
    expect(inApp("account", key)).toBe(title);
    const terms = inApp("account", "accountTerms");
    expect(terms).toContain(language === "zh" ? title : title.toLowerCase());
  });
});
