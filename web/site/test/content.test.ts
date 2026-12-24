// @vitest-environment node
// SPDX-License-Identifier: AGPL-3.0-only
// The text pages and the home page (content/): each is there in Chinese and in English
// with the same sections, its links stay on the website and in its language, the
// self-hosting guide says only what the installer, the backup script and usir-admin can
// do, asks for the server that the deployment's README asks for, upgrades the way the
// server's own letter says and has the script compared with a release that is signed, and
// it and the page about appeals give the module's own numbers. The guide calls the pages,
// buttons and results of the console by the names that they have in its language, and has
// the sections that the console links to. The page about child safety has what Google Play
// looks for.

import { readdirSync, readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { guideUrl } from "../../admin/src/guide.ts";
import * as consoleEn from "../../admin/src/texts/en.ts";
import * as consoleZh from "../../admin/src/texts/zh.ts";
import { WEBSITE_DOMAIN } from "../../shared/constants.ts";
import { DEFAULT_CONFIG } from "../tools/config.ts";
import type { Document } from "../tools/markdown.ts";
import {
  type ContentName,
  HOME_PAGE,
  LANGUAGES,
  readText,
  sitePages,
  TEXT_PAGES,
} from "../tools/pages.ts";

const ROOT = new URL("../../../", import.meta.url);
const read = (path: string) => readFileSync(new URL(path, ROOT), "utf8");

const NAMES: readonly ContentName[] = [...TEXT_PAGES, HOME_PAGE];

const TEXTS = Object.fromEntries(
  LANGUAGES.map((language) => [
    language,
    Object.fromEntries(NAMES.map((name) => [name, readText(language, name)])),
  ]),
) as Record<"zh" | "en", Record<ContentName, Document>>;

/** The guide in a build that knows a signed release of the server. */
const RELEASE = { release: 7, date: "2027-01-10", installSha256: "0123456789abcdef".repeat(4) };
const SIGNED = Object.fromEntries(
  LANGUAGES.map((language) => [
    language,
    readText(language, "self-host", { serverRelease: RELEASE }),
  ]),
) as Record<"zh" | "en", Document>;

const ids = (text: Document) => text.headings.map((h) => `${"#".repeat(h.level)} ${h.id}`);

const decode = (html: string) =>
  html
    .replaceAll("&lt;", "<")
    .replaceAll("&gt;", ">")
    .replaceAll("&quot;", '"')
    .replaceAll("&#39;", "'")
    .replaceAll("&amp;", "&");

/** What the scripts print that the guide tells people to run, all of it in Chinese. */
const PRINTED = ["install.sh", "selfcheck.py"].map((name) => read(`server/deploy/${name}`)).join();
const CODE = /<code>([^<]*)<\/code>/g;

/** The fenced code blocks of a Markdown file. */
function codeOf(markdown: string): string[] {
  return [...markdown.matchAll(/^( *)```[a-z]*\n([\s\S]*?)^\1```$/gm)].map((m) =>
    (m[2] ?? "")
      .split("\n")
      .map((line) => line.slice((m[1] ?? "").length))
      .join("\n"),
  );
}

describe.each([
  ...NAMES.map((name) => [name, { zh: TEXTS.zh[name], en: TEXTS.en[name] }] as const),
  ["self-host with a signed release", SIGNED] as const,
])("%s", (_, both) => {
  const { zh, en } = both;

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
      const text = both[language];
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

  it("is English in English, apart from the name U社 and what the server's scripts print", () => {
    const english = `${en.title}\n${en.body.text}`
      .replace(CODE, (code, words: string) => (PRINTED.includes(decode(words)) ? "" : code))
      .replaceAll("U社", "");
    expect(english).not.toMatch(/\p{Script=Han}/u);
    expect(`${zh.title}${zh.body.text}`).toMatch(/\p{Script=Han}/u);
  });
});

describe("the page about appeals", () => {
  it("gives the appeal period that the module has unless an operator changes it", () => {
    const accounts = read("server/synapse-modules/usir_synapse/governance/accounts.py");
    const days = /APPEAL_PERIOD_DAYS,\n\s+(\d+),/.exec(accounts)?.[1];
    expect(days).toBeDefined();
    expect(TEXTS.zh.appeals.body.text).toContain(`从暂停的时候算起 ${days} 天`);
    expect(TEXTS.en.appeals.body.text).toContain(`${days} days from the suspension`);
  });
});

describe("the page about child safety", () => {
  // https://support.google.com/googleplay/android-developer/answer/14747720
  it("has what Google Play looks for, in both languages", () => {
    for (const language of LANGUAGES) {
      const page = TEXTS[language]["child-safety"];
      const { text } = page.body;
      const [first = ""] = /<p>.*?<\/p>/s.exec(text) ?? [];
      expect(first).toContain("U社");
      expect(first).toContain("CSAE");
      expect(text).toContain("CSAM");
      expect(page.headings.map((h) => h.id)).toEqual(
        expect.arrayContaining(["prohibited", "report", "enforcement", "contact"]),
      );
    }
  });
});

describe("the self-hosting guide", () => {
  /** The options that a script of server/deploy/ takes. */
  const optionsOf = (script: string) => {
    const parser = /parse_args\(\) \{([\s\S]*?)\n\}/.exec(read(`server/deploy/${script}`));
    return new Set([...(parser?.[1] ?? "").matchAll(/(--[a-z-]+)/g)].map((m) => m[1]));
  };
  const installer = read("server/deploy/install.sh");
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
  /** The same with all that is only there once the project has signed a release. */
  const signedPages = LANGUAGES.map((language) => SIGNED[language]);

  it("reads the scripts' options and usir-admin's commands", () => {
    expect(options.size).toBeGreaterThan(10);
    expect(options).toContain("--domain");
    expect(backupOptions).toContain("--keep");
    expect(backupOptions).not.toContain("--domain");
    expect(commands).toContain("invite");
    expect(flags).toContain("--max-uses");
    // This one takes the options of install.sh: it runs the copy that the server keeps.
    expect(commands).toContain("upgrade");
    expect(installer).toContain(`exec '$HOME_DIR/bin/upgrade' --home '$HOME_DIR' "\\$@"`);
  });

  it("names only options that the script has", () => {
    const either = new Set([...options, ...backupOptions]);
    for (const page of [...pages, ...signedPages]) {
      const named = code(page)
        .filter((line) => !line.includes("usir-admin") || line.includes("usir-admin upgrade"))
        .flatMap((line) =>
          [...line.matchAll(/(?<![\w-])--[a-z][a-z-]*/g)].map((m) => ({ line, option: m[0] })),
        );
      expect(new Set(named.map(({ option }) => option)).size).toBeGreaterThan(10);
      for (const { line, option } of named) {
        const script = /install\.sh|usir-admin upgrade/.test(line)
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
      [...installer.matchAll(/"\$HOME_DIR\/bin\/([a-z-]+)"/g)].map((m) => m[1]),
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
      const runs = code(page)
        .flatMap((line) =>
          [...line.matchAll(/(?:^|\s)usir-admin((?: \S+)*)/g)].map((m) => m[1] ?? ""),
        )
        .filter((run) => !run.startsWith(" upgrade")); // its options: see above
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

  it("asks for the server and the disk that the deployment's README asks for", () => {
    /** What stands under a heading, up to the next one. */
    const section = (page: Document) =>
      /<h3 id="minimum">[\s\S]*?(?=<h[23][ >])/.exec(page.body.text)?.[0] ?? "";
    const readme = /^### 最低配置\n([\s\S]*?)^#/m.exec(read("server/deploy/README.md"))?.[1] ?? "";
    const [, cores, memory, disk] =
      /^\*\*(\d+) 核、(\d+) GB 内存、(\d+) GB 磁盘。\*\*/.exec(readme.trim()) ?? [];
    expect(disk).toBeDefined();
    const [zh, en] = pages.map(section) as [string, string];
    expect(zh).toContain(`<strong>${cores} 核、${memory} GB 内存、${disk} GB 磁盘。</strong>`);
    expect(en).toContain(
      `<strong>${cores} CPU core, ${memory} GB of memory and ${disk} GB of disk.</strong>`,
    );
    const amounts = [...readme.matchAll(/约[占 ]*([\d.]+ GB)/g)].map((m) => m[1]);
    expect(amounts.length).toBeGreaterThan(2);
    expect([...zh.matchAll(/约[占 ]*([\d.]+ GB)/g)].map((m) => m[1])).toEqual(amounts);
    expect([...en.matchAll(/about ([\d.]+ GB)/gi)].map((m) => m[1])).toEqual(amounts);
  });

  it("gives the room for the files of reports that the module has by default", () => {
    const room = /REPORT_FILES_BYTES,\n\s+(?:(\d+) \* )?1024\*\*3,/.exec(sourceOf("governance"));
    expect(room).not.toBeNull();
    const amount = `${room?.[1] ?? 1} GB`;
    const [zh, en] = pages.map((page) => page.body.text);
    expect(zh).toContain(`每个举报人最多 ${amount}`);
    expect(en).toContain(`No more than ${amount} for each account that reports`);
  });

  it("says how to handle reports with the module's numbers", () => {
    const [zh = "", en = ""] = pages.map(
      (page) => /<h3 id="reports">[\s\S]*?(?=<h[23] )/.exec(page.body.text)?.[0],
    );
    const governance = sourceOf("governance");
    for (const [setting, name, inZh, inEn] of [
      ["report_retention_days", "REPORT_RETENTION_DAYS", "再留 # 天", "for another # days"],
      ["appeal_period_days", "APPEAL_PERIOD_DAYS", "默认 # 天", "is # days by default"],
      ["closure_days", "CLOSURE_DAYS", "先冻结 # 天", "frozen for # days"],
    ] as const) {
      const [, days = ""] = new RegExp(`${name},\\n\\s+(\\d+),`).exec(governance) ?? [];
      expect(days, setting).not.toBe("");
      expect(zh).toContain(inZh.replace("#", days));
      expect(en).toContain(inEn.replace("#", days));
      for (const text of [zh, en]) {
        expect(text).toContain(`<code>governance.${setting}</code>`);
      }
    }
  });

  it("says how to hear of new reports, and how to look where no email can go out", () => {
    for (const [index, texts, alone] of [
      [0, consoleZh, "没有设邮件服务器的收不到信，请自己看"],
      [1, consoleEn, "Without a mail server there are no emails, so look for yourself"],
    ] as const) {
      const page = pages[index]?.body.text ?? "";
      const [section = ""] = /<h3 id="report-emails">[\s\S]*?(?=<h[23] )/.exec(page) ?? [];
      expect(section).toContain("sudo usir-admin upgrade --operator-email");
      expect(section).toContain("usir-admin config set governance.report_emails=false");
      const [, after = ""] = section.split(`<strong>${alone}`);
      expect(after).toContain(texts.PAGE_TITLES[""]);
    }
  });

  it.each([
    ["Chinese", "zh", consoleZh, (page: string) => `“${page}”页`],
    ["English", "en", consoleEn, (page: string) => `page ${page}`],
  ] as const)(
    "names the console's pages, buttons and results in its words, in %s",
    (_, language, texts, onPage) => {
      const guide = decode((pages[LANGUAGES.indexOf(language)] as Document).body.text);
      const { ACCOUNT_TEXT, COMMON_TEXT, EVIDENCE_LABELS, LOGINS_TEXT, PAGE_TITLES } = texts;
      const { REASON_LABELS, REPORT_TEXT, SUBJECT_TEXT } = texts;
      const { retention, storage, settings, ...named } = PAGE_TITLES;
      for (const page of Object.values(named)) {
        expect(guide).toContain(onPage(page));
      }
      const elsewhere = COMMON_TEXT.said("other.example", EVIDENCE_LABELS.verified);
      const withoutColon = (label: string) => label.replace(/(：|: )$/, "");
      for (const words of [
        ...Object.values(EVIDENCE_LABELS),
        REASON_LABELS.minors,
        `${elsewhere}${COMMON_TEXT.aside(COMMON_TEXT.notCheckedHere)}`,
        LOGINS_TEXT.end,
        ACCOUNT_TEXT.removeGuard,
        ...[SUBJECT_TEXT.reports, SUBJECT_TEXT.actions, REPORT_TEXT.goTo].map(withoutColon),
        SUBJECT_TEXT.look,
      ]) {
        expect(guide).toContain(`“${words}”`);
      }
    },
  );

  it.each([
    ["Chinese", "zh", consoleZh],
    ["English", "en", consoleEn],
  ] as const)("has the sections that the console links to, in %s", (_, language, texts) => {
    const sections = Object.entries(texts.GUIDE_SECTIONS) as ["blocking" | "reports", string][];
    for (const [section, heading] of sections) {
      const { origin, pathname, hash } = new URL(guideUrl(language, section));
      expect(origin).toBe(`https://${WEBSITE_DOMAIN}`);
      const page = sitePages(DEFAULT_CONFIG).find((one) => one.path === pathname);
      expect(page?.body.text).toContain(`<h3 id="${hash.slice(1)}">${heading}</h3>`);
    }
  });

  it("gives an English reader the words for all that stops the installation", () => {
    const { text } = (pages[LANGUAGES.indexOf("en")] as Document).body;
    const [, table = ""] = /<h3 id="trouble">.*?<tbody>(.*?)<\/tbody>/s.exec(text) ?? [];
    const seen = [...table.matchAll(/<tr>\s*<td>(.*?)<\/td>/gs)].map((m) => decode(m[1] ?? ""));
    expect(seen.length).toBeGreaterThan(5);
    for (const what of seen) {
      // Let's Encrypt itself answers in English.
      if (!what.startsWith("The answer of Let's Encrypt")) {
        expect(what).toMatch(/<code>[^<]*\p{Script=Han}[^<]*<\/code>/u);
      }
    }
    // The words for a warning, an error and a check that failed are the scripts' own.
    for (const words of ["注意：", "错误：", "没通过", "全部通过。"]) {
      expect(PRINTED).toMatch(new RegExp(`(printf|print\\()[^\\n]*${words}`));
      expect(text).toContain(`<code>${words}</code>`);
    }
    const page = sitePages(DEFAULT_CONFIG).find(({ path }) => path === "/en/self-host");
    expect(page?.body.text).toContain('<code lang="zh-CN">错误：</code>');
  });

  it("downloads the installer the way the deployment's README does", () => {
    const fetches = (lines: readonly string[]) =>
      lines.filter((line) => line.startsWith("curl ") && line.includes("install.sh"));
    const readme = fetches(
      codeOf(read("server/deploy/README.md")).flatMap((block) => block.split("\n")),
    );
    expect(readme).toHaveLength(1);
    for (const page of pages) {
      // Only to install: an upgrade takes the one that is on the server.
      expect(fetches(code(page))).toEqual(readme);
      expect(code(page)).toContainEqual(
        expect.stringMatching(/^sudo bash install\.sh --domain [a-z.]+$/),
      );
    }
  });

  it("has install.sh of the signed release compared before it runs, when there is one", () => {
    const script = "https://github.com/wmqfl861/usir/releases/download/server-v7/install.sh";
    for (const [i, language] of LANGUAGES.entries()) {
      const page = pages[i] as Document;
      const signed = SIGNED[language];
      const added = ids(signed).filter((id) => !ids(page).includes(id));
      expect(added).toEqual(["### verify", "### without-github"]);
      const section = /<h3 id="verify">[\s\S]*?(?=<h[23] )/.exec(signed.body.text)?.[0] ?? "";
      const [block = ""] = /(?<=<pre><code>)[\s\S]*?(?=<\/code>)/.exec(section) ?? [];
      expect(decode(block).trimEnd().split("\n")).toEqual([
        `curl -fsSLO ${script}`,
        `echo "${RELEASE.installSha256}  install.sh" | sha256sum --check &&`,
        "  sudo bash install.sh --domain chat.example.org",
      ]);
      expect(signed.body.text).toMatch(/7 (?:版（|\()2027-01-10/);
      expect(page.body.text).not.toContain("sha256sum");
    }
    // Where the project puts the script of a release.
    const contract = read("contracts/formats/server-release.md");
    const [, archive = ""] =
      /`(https:\/\/[^`]+\/)usir-server-<release>\.tar\.gz`/.exec(contract) ?? [];
    expect(script).toBe(`${archive.replace("<release>", "7")}install.sh`);
  });

  it("says which files a server needs that cannot reach GitHub, as the installer reads them", () => {
    const urls = [
      ...read("contracts/formats/server-release.md").matchAll(
        /`(https:\/\/[^`]+\/(?:signed-release\.json|usir-server-<release>\.tar\.gz))`/g,
      ),
    ].map((m) => m[1] ?? "");
    expect(urls).toHaveLength(2);
    for (const [i, number] of ["<编号>", "<number>"].entries()) {
      const lines = code(signedPages[i] as Document);
      for (const url of urls) {
        expect(lines).toContain(url.replaceAll("<release>", number));
      }
      expect(lines).toContainEqual(expect.stringMatching(/^sudo usir-admin upgrade --from \/\S+$/));
    }
    for (const name of ["signed-release.json", "usir-server-$release.tar.gz"]) {
      expect(installer).toContain(`[ -f "$from/${name}" ]`);
    }
  });

  it("upgrades the way the server's letter about a security update says", () => {
    for (const language of LANGUAGES) {
      const letter = read(`${modules}auth/texts/update_email.${language}.txt`).split("\n");
      const steps = letter.filter((line) => /^(?:curl|sudo) /.test(line));
      expect(steps).toEqual(["sudo usir-admin upgrade"]);
      const page = TEXTS[language]["self-host"];
      const upgrade = /<h2 id="upgrade">[\s\S]*?(?=<h[23] )/.exec(page.body.text)?.[0] ?? "";
      const [block = ""] = /(?<=<pre><code>)[\s\S]*?(?=<\/code>)/.exec(upgrade) ?? [];
      expect(decode(block).trimEnd().split("\n")).toEqual(steps);
      // Where the letter sends for what each version changes.
      const [releases] = letter.filter((line) => line.endsWith("/RELEASES.md"));
      expect(releases).toBeDefined();
      expect(code(page)).toContain(releases);
    }
  });
});
