// @vitest-environment node
// SPDX-License-Identifier: AGPL-3.0-only
// The facts of the texts (content/facts.json, tools/facts.ts): what a file of them has to be
// like, that the repository's own has none of them, and what the pages are with and without.

import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { DEFAULT_CONFIG } from "../tools/config.ts";
import { FACTS, FactsError, parseFacts, type SiteFacts } from "../tools/facts.ts";
import { UNDECIDED } from "../tools/markdown.ts";
import { FACTS_FILE, LANGUAGES, readText, sitePages, TEXT_PAGES } from "../tools/pages.ts";
import { FILLED, FILLED_FILE, MAIL } from "./filled.ts";

const NAMES = Object.keys(FACTS) as (keyof typeof FACTS)[];

/** What the example is with some of it changed; undefined takes a fact away. */
const parsed = (changes: Readonly<Record<string, unknown>> = {}): SiteFacts =>
  parseFacts(JSON.stringify({ ...FILLED_FILE, ...changes }), "facts.json");

function refusal(changes: Readonly<Record<string, unknown>>): string {
  try {
    parsed(changes);
  } catch (e) {
    expect(e).toBeInstanceOf(FactsError);
    return (e as Error).message;
  }
  throw new Error("not refused");
}

describe("a file of facts", () => {
  it("has a text for each language, or one for both", () => {
    const facts = parsed();
    expect(facts.zh.operator).toBe("某某");
    expect(facts.en.operator).toBe("Somebody Example");
    expect([facts.zh.server_host, facts.en.server_host]).toEqual(Array(2).fill("Example Hosting"));
    for (const language of LANGUAGES) {
      expect(Object.keys(facts[language])).toEqual(NAMES);
    }
  });

  it("has all of the facts and nothing else", () => {
    const all = `the facts are ${NAMES.join(", ")}`;
    expect(refusal({ mail: undefined, sms_sender: undefined })).toBe(
      `facts.json: ${all}: mail is missing, sms_sender is missing`,
    );
    expect(refusal({ mail: undefined, email: MAIL })).toBe(
      `facts.json: ${all}: mail is missing, email is not one of them`,
    );
    for (const [text, why] of [
      ["{", /^facts\.json: not JSON: /],
      ["[]", /not an object/],
      ["null", /not an object/],
    ] as const) {
      expect(() => parseFacts(text, "facts.json")).toThrow(why);
    }
  });

  it("has one line of text for each, in both languages", () => {
    for (const operator of ["", " 某某", "某\n某", "某\u2028某", 7, null, { zh: "", en: "x" }]) {
      expect(refusal({ operator })).toBe(
        'facts.json: operator needs one line of text in "zh", with no space around it',
      );
    }
    expect(refusal({ operator: { zh: "某某", en: 1 } })).toContain('in "en"');
    for (const operator of [{ zh: "某某" }, { zh: "某某", en: "S", fr: "Q" }, {}]) {
      expect(refusal({ operator })).toContain('operator is a text, or { "zh": …, "en": … }');
    }
    expect(refusal({ operator: "x".repeat(201) })).toContain("more than 200 characters");
  });

  it("can leave a fact to be decided, in both languages or in neither", () => {
    const open = { zh: "（待定：邮箱）", en: "(To be decided: an email address)" };
    expect(parsed({ mail: open, rules_in_force: open }).en.mail).toBe(open.en);
    for (const mail of [
      { zh: open.zh, en: MAIL },
      { zh: MAIL, en: open.en },
    ]) {
      expect(refusal({ mail })).toBe("facts.json: mail is to be decided in one language only");
    }
  });

  it("has an email address and days where the texts say one, the same in both languages", () => {
    for (const mail of ["contact", "a b@example.org", "a@b", "<a@example.org>", "a@example.org,"]) {
      expect(refusal({ mail })).toBe("facts.json: mail is an email address");
    }
    for (const mail of ["a.b+c@mail.example.org", "u-s_i.r99@xn--fiqs8s.example"]) {
      expect(parsed({ mail }).zh.mail).toBe(mail);
    }
    for (const day of ["2027-2-1", "2027-02-30", "2027年2月1日", "2027-02-01T00:00"]) {
      expect(refusal({ rules_in_force: day })).toBe(
        "facts.json: rules_in_force is a day, written like 2027-02-01",
      );
    }
    expect(refusal({ mail: { zh: MAIL, en: "other@example.org" } })).toBe(
      "facts.json: mail is the same in both languages",
    );
  });
});

describe("the repository's own file of facts", () => {
  it("has none of them: its history is public, and who runs a server is up to that server", () => {
    const path = new URL(`../content/${FACTS_FILE}`, import.meta.url);
    const facts = parseFacts(readFileSync(path, "utf8"), FACTS_FILE);
    for (const language of LANGUAGES) {
      for (const [name, text] of Object.entries(facts[language])) {
        expect(text, name).toMatch(UNDECIDED);
      }
    }
  });
});

describe.each(LANGUAGES.map((language) => [language]))("the pages in %s", (language) => {
  const WITH_FACTS = ["help", "rules", "privacy", "appeals", "child-safety"];

  it("are drafts while a fact in them is to be decided, and not once it is there", () => {
    for (const name of TEXT_PAGES) {
      const open = readText(language, name);
      const filled = readText(language, name, { facts: FILLED });
      expect(open.facts.length > 0, name).toBe(WITH_FACTS.includes(name));
      expect(open.draft, name).toBe(WITH_FACTS.includes(name));
      expect(filled.draft, name).toBe(false);
      expect(filled.body.text, name).not.toMatch(UNDECIDED);
      expect(filled.facts, name).toEqual(open.facts);
    }
  });

  it("have every fact somewhere, and the mailbox on each page that asks for letters", () => {
    const texts = TEXT_PAGES.map((name) => readText(language, name, { facts: FILLED }));
    expect([...new Set(texts.flatMap((text) => text.facts))].sort()).toEqual([...NAMES].sort());
    const facts = FILLED[language];
    for (const text of texts) {
      for (const name of text.facts) {
        expect(text.body.text).toContain(facts[name as keyof typeof facts]);
      }
      const asks = /写信|[Ww]rite to/.test(text.body.text) && text.facts.length > 0;
      expect(text.body.text.includes(`<a href="mailto:${MAIL}">${MAIL}</a>`)).toBe(asks);
    }
  });

  it("have no name of a fact left in them, neither here nor in the frame around them", () => {
    const pages = sitePages({ ...DEFAULT_CONFIG, facts: FILLED });
    for (const page of pages) {
      expect(`${page.title}${page.body.text}`, page.file).not.toMatch(/\{\{|\}\}/);
    }
  });
});
