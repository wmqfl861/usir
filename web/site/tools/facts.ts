// SPDX-License-Identifier: AGPL-3.0-only
// What the texts say about who runs the official server: the name, the places, the mailbox,
// the companies that take part, and from when the rules count. All of it is in one file,
// content/facts.json, and the texts have it as {{name}} (tools/markdown.ts), so that it
// changes in one place, when a company takes over from a person, say.
//
//   {
//     "operator": { "zh": "某某", "en": "Somebody" },      one text for each language,
//     "mail": "somebody@example.org",                       or the same for both
//     …
//   }
//
// The repository is public and its history stays, so its file only has gaps, "（待定：…）" and
// "(To be decided: …)", and every page with a fact is a draft. The operator of the official
// server gives bin/publish-site the real ones (README.md, "写在文字里的事实").

import { readFileSync } from "node:fs";
import { MAILBOX, UNDECIDED } from "./markdown.ts";

export class FactsError extends Error {
  override name = "FactsError";
}

/** What there is to know, each with what it is. */
export const FACTS = {
  operator: "text",
  operator_place: "text",
  server_place: "text",
  server_host: "text",
  backup_storage: "text",
  mail: "mailbox",
  mail_host: "text",
  mail_sender: "text",
  sms_sender: "text",
  rules_in_force: "date",
  privacy_in_force: "date",
} as const;

export type FactName = keyof typeof FACTS;

/** The facts as a language has them. */
export type LanguageFacts = Readonly<Record<FactName, string>>;

export type SiteFacts = Readonly<Record<"zh" | "en", LanguageFacts>>;

/** Longer ones are texts, and those are in the pages. */
const MAX_LENGTH = 200;
const CONTROL = /\p{Cc}|\p{Zl}|\p{Zp}/u;

/** A day of the calendar, as both languages write it here: 2027-02-01. */
function isDate(text: string): boolean {
  const day = /^\d{4}-\d{2}-\d{2}$/.test(text) ? new Date(`${text}T00:00:00Z`) : null;
  return day !== null && !Number.isNaN(day.getTime()) && day.toISOString().startsWith(text);
}

const isObject = (value: unknown): value is Readonly<Record<string, unknown>> =>
  typeof value === "object" && value !== null && !Array.isArray(value);

/** The facts in the text of a file; `where` names it in errors. */
export function parseFacts(source: string, where: string): SiteFacts {
  const refuse = (what: string) => new FactsError(`${where}: ${what}`);
  let file: unknown;
  try {
    file = JSON.parse(source);
  } catch (error) {
    throw refuse(`not JSON: ${(error as Error).message}`);
  }
  if (!isObject(file)) {
    throw refuse("not an object with the facts");
  }
  const names = Object.keys(FACTS) as FactName[];
  const unknown = Object.keys(file).filter((name) => !Object.hasOwn(FACTS, name));
  const missing = names.filter((name) => !Object.hasOwn(file, name));
  if (unknown.length > 0 || missing.length > 0) {
    const told = [
      ...missing.map((name) => `${name} is missing`),
      ...unknown.map((name) => `${name} is not one of them`),
    ];
    throw refuse(`the facts are ${names.join(", ")}: ${told.join(", ")}`);
  }
  const zh: Partial<Record<FactName, string>> = {};
  const en: Partial<Record<FactName, string>> = {};
  for (const name of names) {
    const value = file[name];
    const both = isObject(value) ? value : { zh: value, en: value };
    if (Object.keys(both).sort().join() !== "en,zh") {
      throw refuse(`${name} is a text, or { "zh": …, "en": … }`);
    }
    for (const [language, facts] of [["zh", zh] as const, ["en", en] as const]) {
      const text = both[language];
      if (typeof text !== "string" || text === "" || text !== text.trim() || CONTROL.test(text)) {
        throw refuse(`${name} needs one line of text in "${language}", with no space around it`);
      }
      if (text.length > MAX_LENGTH) {
        throw refuse(`${name} has more than ${MAX_LENGTH} characters in "${language}"`);
      }
      facts[name] = text;
    }
    const [chinese, english] = [zh[name] as string, en[name] as string];
    if (UNDECIDED.test(chinese) !== UNDECIDED.test(english)) {
      throw refuse(`${name} is to be decided in one language only`);
    }
    const kind = FACTS[name];
    if (kind === "text" || UNDECIDED.test(chinese)) {
      continue;
    }
    if (chinese !== english) {
      throw refuse(`${name} is the same in both languages`);
    }
    if (kind === "mailbox" && !MAILBOX.test(chinese)) {
      throw refuse(`${name} is an email address`);
    }
    if (kind === "date" && !isDate(chinese)) {
      throw refuse(`${name} is a day, written like 2027-02-01`);
    }
  }
  return { zh: zh as LanguageFacts, en: en as LanguageFacts };
}

export function readFacts(file: string, where: string): SiteFacts {
  return parseFacts(readFileSync(file, "utf8"), where);
}
