// @vitest-environment node
// SPDX-License-Identifier: AGPL-3.0-only
// The text pages and the home page (content/): each is there in Chinese and in English
// with the same sections, its links stay on the website and in its language, and the
// self-hosting guide says only what the installer, the backup script and usir-admin can
// do.

import { readdirSync, readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import type { Document } from "../tools/markdown.ts";
import { type ContentName, HOME_PAGE, LANGUAGES, readText, TEXT_PAGES } from "../tools/pages.ts";

const ROOT = new URL("../../../", import.meta.url);
const read = (path: string) => readFileSync(new URL(path, ROOT), "utf8");

const NAMES: readonly ContentName[] = [...TEXT_PAGES, HOME_PAGE];

const TEXTS = Object.fromEntries(
  LANGUAGES.map((language) => [
    language,
    Object.fromEntries(NAMES.map((name) => [name, readText(language, name)])),
  ]),
) as Record<"zh" | "en", Record<ContentName, Document>>;

const ids = (text: Document) => text.headings.map((h) => `${"#".repeat(h.level)} ${h.id}`);

const decode = (html: string) =>
  html
    .replaceAll("&lt;", "<")
    .replaceAll("&gt;", ">")
    .replaceAll("&quot;", '"')
    .replaceAll("&#39;", "'")
    .replaceAll("&amp;", "&");

/** The fenced code blocks of a Markdown file. */
function codeOf(markdown: string): string[] {
  return [...markdown.matchAll(/^( *)```[a-z]*\n([\s\S]*?)^\1```$/gm)].map((m) =>
    (m[2] ?? "")
      .split("\n")
      .map((line) => line.slice((m[1] ?? "").length))
      .join("\n"),
  );
}

describe.each(NAMES.map((name) => [name]))("%s", (name) => {
  const zh = TEXTS.zh[name];
  const en = TEXTS.en[name];

  it("is there in both languages, a draft in both or in neither", () => {
    expect(zh.title).not.toBe("");
    expect(en.title).not.toBe("");
    expect(en.draft).toBe(zh.draft);
  });

  it("has the same sections in both languages", () => {
    expect(ids(en)).toEqual(ids(zh));
  });

  it("links to the same places in both languages, each in its own", () => {
    expect(zh.links.every((href) => !href.startsWith("/en"))).toBe(true);
    expect(en.links.every((href) => href.startsWith("#") || href.startsWith("/en/"))).toBe(true);
    expect(en.links.map((href) => href.replace(/^\/en\//, "/"))).toEqual(zh.links);
  });

  it("links only to sections that exist", () => {
    for (const language of LANGUAGES) {
      const text = TEXTS[language][name];
      for (const href of text.links) {
        const [path = "", id] = href.split("#");
        const target = path === "" ? text : TEXTS[language][path.split("/").at(-1) as ContentName];
        if (id !== undefined) {
          expect(
            target?.headings.map((h) => h.id),
            href,
          ).toContain(id);
        }
      }
    }
  });

  it("is English in English, apart from the name U社", () => {
    const english = `${en.title}\n${en.body.text}`.replaceAll("U社", "");
    expect(english).not.toMatch(/\p{Script=Han}/u);
    expect(`${zh.title}${zh.body.text}`).toMatch(/\p{Script=Han}/u);
  });
});

describe("the self-hosting guide", () => {
  /** The options that a script of server/deploy/ takes. */
  const optionsOf = (script: string) => {
    const parser = /parse_args\(\) \{([\s\S]*?)\n\}/.exec(read(`server/deploy/${script}`));
    return new Set([...(parser?.[1] ?? "").matchAll(/(--[a-z-]+)/g)].map((m) => m[1]));
  };
  const options = optionsOf("install.sh");
  const backupOptions = optionsOf("backup.sh");
  const modules = "server/synapse-modules/usir_synapse/";
  const cli = read(`${modules}auth/admin_cli.py`);
  const commands = new Set([...cli.matchAll(/add_parser\(\s*"([a-z-]+)"/g)].map((m) => m[1]));
  const flags = new Set([...cli.matchAll(/add_argument\(\s*"(--[a-z-]+)"/g)].map((m) => m[1]));
  flags.add("--help");
  /** The source of a sub-package of the module, where its settings are declared. */
  const sourceOf = (subPackage: string) =>
    readdirSync(new URL(`${modules}${subPackage}/`, ROOT), { recursive: true, encoding: "utf8" })
      .filter((file) => file.endsWith(".py"))
      .map((file) => read(`${modules}${subPackage}/${file}`))
      .join("\n");

  /** The lines of code on a page, inline and in blocks, as they show. */
  const code = (text: Document) =>
    [...text.body.text.matchAll(/<code>([\s\S]*?)<\/code>/g)]
      .flatMap((m) => decode(m[1] ?? "").split("\n"))
      .filter((line) => line !== "");
  const pages = LANGUAGES.map((language) => TEXTS[language]["self-host"]);

  it("reads the scripts' options and usir-admin's commands", () => {
    expect(options.size).toBeGreaterThan(10);
    expect(options).toContain("--domain");
    expect(backupOptions).toContain("--keep");
    expect(backupOptions).not.toContain("--domain");
    expect(commands).toContain("invite");
    expect(flags).toContain("--max-uses");
  });

  it("names only options that the script has", () => {
    const either = new Set([...options, ...backupOptions]);
    for (const page of pages) {
      const named = code(page)
        .filter((line) => !line.includes("usir-admin"))
        .flatMap((line) =>
          [...line.matchAll(/(?<![\w-])--[a-z][a-z-]*/g)].map((m) => ({ line, option: m[0] })),
        );
      expect(new Set(named.map(({ option }) => option)).size).toBeGreaterThan(10);
      for (const { line, option } of named) {
        const script = line.includes("install.sh")
          ? options
          : line.includes("/bin/backup")
            ? backupOptions
            : either;
        expect(script, line).toContain(option);
      }
    }
  });

  it("names only programs that the installer puts into bin/", () => {
    const installed = new Set(
      [...read("server/deploy/install.sh").matchAll(/"\$HOME_DIR\/bin\/([a-z-]+)"/g)].map(
        (m) => m[1],
      ),
    );
    expect(installed).toContain("selfcheck");
    for (const page of pages) {
      const named = code(page).flatMap((line) =>
        [...line.matchAll(/\/opt\/usir\/bin\/([a-z-]+)/g)].map((m) => m[1]),
      );
      expect(new Set(named).size).toBeGreaterThan(2);
      for (const program of named) {
        expect(installed, program).toContain(program);
      }
    }
  });

  it("backs up every day the way the deployment's README does", () => {
    const daily = (lines: readonly string[]) => lines.filter((line) => /^\d+ \d+ \* /.test(line));
    const readme = daily(
      codeOf(read("server/deploy/README.md")).flatMap((block) => block.split("\n")),
    );
    expect(readme).toHaveLength(1);
    for (const page of pages) {
      expect(daily(code(page))).toEqual(readme);
    }
  });

  it("runs only commands, options and settings that usir-admin has", () => {
    for (const page of pages) {
      const runs = code(page).flatMap((line) =>
        [...line.matchAll(/(?:^|\s)usir-admin((?: \S+)*)/g)].map((m) => m[1] ?? ""),
      );
      expect(runs.length).toBeGreaterThan(4);
      for (const run of runs) {
        // What stands in quotes is one word, such as the text after --note.
        const words = [...run.matchAll(/"[^"]*"|\S+/g)].map((m) => m[0]);
        for (const word of words.filter((w) => w.startsWith("--"))) {
          expect(flags, word).toContain(word);
        }
        const named = words.filter((w) => /^[a-z]+(?:-[a-z]+)*$/.test(w)).slice(0, 2);
        for (const command of named) {
          expect(commands, command).toContain(command);
        }
        for (const setting of words.filter((w) => w.includes("="))) {
          const key = setting.split("=")[0] ?? "";
          expect(sourceOf(key.split(".")[0] ?? ""), setting).toContain(`"${key}"`);
        }
      }
    }
  });

  it("downloads the installer the way the deployment's README does", () => {
    const fetches = (lines: readonly string[]) =>
      lines.filter((line) => line.startsWith("curl ") && line.includes("install.sh"));
    const readme = fetches(
      codeOf(read("server/deploy/README.md")).flatMap((block) => block.split("\n")),
    );
    expect(readme).toHaveLength(1);
    for (const page of pages) {
      expect(fetches(code(page))).toEqual(readme);
      expect(code(page)).toContainEqual(
        expect.stringMatching(/^sudo bash install\.sh --domain [a-z.]+$/),
      );
    }
  });
});
