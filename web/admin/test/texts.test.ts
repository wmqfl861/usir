// SPDX-License-Identifier: AGPL-3.0-only
// Both languages say the same: the type check has every name in both of them (strings.ts),
// and these tests compare what the texts are made of.

import { readdirSync, readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { REPORT_REASONS } from "../src/reports.ts";
import * as en from "../src/texts/en.ts";
import * as zh from "../src/texts/zh.ts";

/** Chinese characters and the punctuation that goes with them. */
const CHINESE = /[\u3000-\u303f\u4e00-\u9fff\uff00-\uffef]/;
/** The name of the product, which is the same in every language. */
const withoutName = (text: string): string => text.replaceAll("U社", "");

/** Every text by its path; one that takes something, with ``⟨1⟩``, ``⟨2⟩``, … put in. */
function texts(value: unknown, path = ""): Map<string, string> {
  if (typeof value === "string") {
    return new Map([[path, value]]);
  }
  if (typeof value === "function") {
    const args = Array.from({ length: value.length }, (_, i) => `⟨${i + 1}⟩`);
    return new Map([[path, String(value(...args))]]);
  }
  return new Map(
    Object.entries(value ?? {}).flatMap(([key, inner]) => [
      ...texts(inner, path === "" ? key : `${path}.${key}`),
    ]),
  );
}

const inChinese = texts({ ...zh, LOCALE: undefined });
const inEnglish = texts({ ...en, LOCALE: undefined });

describe("the texts", () => {
  it("are the same ones in both languages", () => {
    // The labels of the settings are only there where the module's own note is in the other
    // language; the module's tests look after them.
    const names = (all: Map<string, string>) =>
      [...all.keys()].filter((name) => !name.startsWith("TUNABLE_LABELS.")).sort();
    expect(names(inEnglish)).toEqual(names(inChinese));
    expect(names(inEnglish).length).toBeGreaterThan(400);
  });

  it("in English have no Chinese in them", () => {
    const left = [...inEnglish].filter(([, text]) => CHINESE.test(withoutName(text)));
    expect(left).toEqual([["LANG_LABELS.zh", "中文"]]);
  });

  it("name what they are given in both languages", () => {
    const given = (text: string) => [...new Set(text.match(/⟨\d⟩/g))].sort();
    for (const [name, text] of inChinese) {
      if (inEnglish.has(name)) {
        expect(given(inEnglish.get(name) ?? ""), name).toEqual(given(text));
      }
    }
  });

  it("have the same numbers in both languages", () => {
    const numbers = (text: string) => [...new Set(text.replace(/⟨\d⟩/g, "").match(/\d+/g))].sort();
    for (const [name, text] of inChinese) {
      if (inEnglish.has(name)) {
        expect(numbers(inEnglish.get(name) ?? ""), name).toEqual(numbers(text));
      }
    }
  });

  it("have the same settings, commands and addresses in both languages", () => {
    /** The printable ASCII in a Chinese text, less the marks around it. */
    const words = (text: string) =>
      (
        withoutName(text)
          .replace(/⟨\d⟩/g, " ")
          .match(/[\x21-\x7e]+/g) ?? []
      ).map((word) => word.replace(/^[(“"']+|[.,:;)”"']+$/g, ""));
    for (const [name, text] of inChinese) {
      const english = inEnglish.get(name);
      if (english !== undefined) {
        const commands = text.match(/(sudo )?usir-admin[\x20-\x7e]*/g) ?? [];
        // What says something in every language has a dot, a dash, a slash or the like.
        const names = words(text).filter((word) => /^[a-z*@!</-].*[._/:=-]/.test(word));
        for (const word of [...commands.map((command) => command.trim()), ...names]) {
          expect(english, name).toContain(word);
        }
      }
    }
  });

  it("name the outcomes of a report as the choices do", () => {
    for (const { OUTCOME_LABELS, REPORT_TEXT } of [zh, en]) {
      expect(REPORT_TEXT.resolveHint).toContain(OUTCOME_LABELS.invalid);
      expect(REPORT_TEXT.resolveHint).toContain(OUTCOME_LABELS.no_action);
    }
  });

  it("call the reasons of a report what the app calls them", () => {
    for (const [language, { REASON_LABELS }] of Object.entries({ zh, en })) {
      const file = `../../app/lib/features/reports/l10n/reports_${language}.arb`;
      const app: Record<string, unknown> = JSON.parse(readFileSync(file, "utf8"));
      for (const reason of REPORT_REASONS) {
        const name = `reports${reason.charAt(0).toUpperCase()}${reason.slice(1)}`;
        expect(REASON_LABELS[reason], name).toBe(app[name]);
      }
    }
  });

  it("stand in no other file", () => {
    const others = readdirSync("src", { recursive: true, encoding: "utf8" }).filter(
      (file) => /\.tsx?$/.test(file) && !file.startsWith("texts"),
    );
    expect(others.length).toBeGreaterThan(20);
    const found = others.filter((file) =>
      CHINESE.test(withoutName(readFileSync(`src/${file}`, "utf8"))),
    );
    expect(found).toEqual([]);
  });
});
