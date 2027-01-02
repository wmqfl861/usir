// @vitest-environment node
// SPDX-License-Identifier: AGPL-3.0-only
// The text pages and the home page (content/): each is there in Chinese and in English
// with the same sections and pictures, its links stay on the website and in its language, the
// self-hosting guide says only what the installer, the backup script and usir-admin can
// do, asks for the server that the deployment's README asks for, upgrades the way the
// server's own letter says and has the script compared with a release that is signed, and
// it and the page about appeals give the module's own numbers. The guide calls the pages,
// buttons and results of the console by the names that they have in its language, and has
// the sections that the console links to. The privacy policy and the page about child
// safety have what the two stores look for, the page with help says how to reach us and
// what is in the copy of one's own data, and what the pages say about how long something
// takes or stays is what the servers do.

import { readdirSync, readFileSync } from "node:fs";
import { dirname } from "node:path";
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
import { pictureFile, readPicture } from "../tools/pictures.ts";
import { FILLED, MAIL } from "./filled.ts";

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

  it("shows the same pages of the app in both languages", () => {
    expect(en.pictures).toEqual(zh.pictures);
  });

  it("leaves the same open in both languages", () => {
    const gaps = (text: Document, start: RegExp) => [...text.body.text.matchAll(start)].length;
    expect(gaps(en, /\(To be decided/g)).toBe(gaps(zh, /（待定/g));
    expect(en.facts).toEqual(zh.facts);
  });

  it("is English in English, apart from the name U社 and what the server's scripts print", () => {
    const english = `${en.title}\n${en.body.text}`
      .replace(CODE, (code, words: string) => (PRINTED.includes(decode(words)) ? "" : code))
      .replaceAll("U社", "");
    expect(english).not.toMatch(/\p{Script=Han}/u);
    expect(`${zh.title}${zh.body.text}`).toMatch(/\p{Script=Han}/u);
  });
});

describe("the pictures of the app", () => {
  it.each(LANGUAGES)("in %s are those that the texts show, all of one size", (language) => {
    const used = NAMES.flatMap((name) => TEXTS[language][name].pictures);
    const there = readdirSync(dirname(pictureFile(language, "any")));
    expect(used.map((name) => `${name}.webp`).sort()).toEqual(there.sort());
    const sizes = used.map((name) => readPicture(language, name));
    expect(sizes).toEqual(used.map(() => expect.objectContaining({ width: 520, height: 1080 })));
  });
});

const MODULES = "server/synapse-modules/usir_synapse/";

/** The source of a sub-package of the server's module, where its settings are declared. */
const sourceOf = (subPackage: string) =>
  readdirSync(new URL(`${MODULES}${subPackage}/`, ROOT), { recursive: true, encoding: "utf8" })
    .filter((file) => file.endsWith(".py"))
    .map((file) => read(`${MODULES}${subPackage}/${file}`))
    .join("\n");

/** What `pattern` finds in a source. */
function found(source: string, pattern: RegExp): string {
  const [, value] = pattern.exec(source) ?? [];
  if (value === undefined) {
    throw new Error(`nothing is written like ${pattern} any more`);
  }
  return value;
}

/** What a setting of the server's module is unless an operator changes it. */
const byDefault = (subPackage: string, setting: string) =>
  found(sourceOf(subPackage), new RegExp(`\\b${setting}"?,\\n\\s+(\\d[\\d *]*),`));

const PERIODS = {
  appeal: byDefault("governance", "APPEAL_PERIOD_DAYS"),
  closure: byDefault("governance", "CLOSURE_DAYS"),
  dissolved: byDefault("community", "community.dissolved_days"),
};

describe("the page about appeals", () => {
  it("gives the periods that the module has unless an operator changes them", () => {
    const { appeal, closure } = PERIODS;
    const [zh, en] = LANGUAGES.map((language) => TEXTS[language].appeals.body.text);
    expect(zh).toContain(`从暂停的时候算起 ${appeal} 天`);
    expect(en).toContain(`${appeal} days from the suspension`);
    expect(zh).toContain(`社群先冻结 ${closure} 天`);
    expect(en).toContain(`It is frozen for ${closure} days first`);
  });
});

describe("the rules of use", () => {
  it("give the days until a community that is closed is dissolved", () => {
    const { closure } = PERIODS;
    expect(TEXTS.zh.rules.body.text).toContain(`当场冻结，${closure} 天以后解散`);
    expect(TEXTS.en.rules.body.text).toContain(
      `frozen at once and dissolved ${closure} days later`,
    );
  });
});

describe("the privacy policy", () => {
  const pages = LANGUAGES.map((language) => TEXTS[language].privacy);
  const texts = pages.map((page) => page.body.text) as [string, string];

  // https://developer.apple.com/app-store/review/guidelines/#5.1.1
  // https://support.google.com/googleplay/android-developer/answer/10144311
  it("has what the App Store and Google Play look for, in both languages", () => {
    for (const [i, name] of ["隐私政策", "privacy policy"].entries()) {
      const [first = ""] = /<p>.*?<\/p>/s.exec(texts[i] as string) ?? [];
      expect(first).toContain("U社");
      expect(first).toContain(name);
      expect(pages[i]?.headings.map((h) => h.id)).toEqual(
        expect.arrayContaining([
          "controller",
          "data",
          "security",
          "third-parties",
          "retention",
          "delete-account",
          "children",
          "rights",
          "contact",
        ]),
      );
    }
  });

  it("gives the periods of the servers, as they are unless an operator changes them", () => {
    const dm = byDefault("retention", "retention.dm_days");
    const channel = byDefault("community", "community.retention_default_days");
    const shortest = byDefault("community", "community.retention_min_days");
    expect(byDefault("community", "community.retention_max_days")).toBe("365");
    const report = byDefault("governance", "REPORT_RETENTION_DAYS");
    const relay = found(sourceOf("relay"), /^KEEP_DAYS = (\d+)$/m);
    const baseline = read("server/deploy/dev/synapse/baseline.yaml");
    const copies = found(baseline, /^ {2}remote_media_lifetime: (\d+)d$/m);
    const left = found(sourceOf("retention"), /^LEFT_DAYS = (\d+)$/m);
    expect(found(baseline, /^user_ips_max_age: (\d+)d$/m)).toBe("1");
    // How long the original of what was redacted stays.
    expect(found(baseline, /^redaction_retention_period: (\d+)d$/m)).toBe("1");
    const { closure, dissolved } = PERIODS;
    for (const [zh, en] of [
      [`私聊的留 ${dm} 天，频道的默认留 ${channel} 天`, `private chats stay for ${dm} days`],
      [`文件</td><td>${dm} 天</td>`, `them</td><td>${dm} days</td>`],
      [`<td>默认 ${channel} 天，`, `<td>${channel} days by default;`],
      [`可以改成 ${shortest} 天到 1 年`, `can choose from ${shortest} days to 1 year`],
      [`到社群解散，再留 ${dissolved} 天`, `is dissolved, and ${dissolved} more days`],
      [`官方服务器上的私聊只留 ${dm} 天`, `private chats go back ${dm} days`],
      [`的理由，再留 ${dissolved} 天，好让`, `stay for ${dissolved} more days, so that phones`],
      [`关闭的社群先冻结 ${closure} 天`, `closes is frozen for ${closure} days first`],
      [`处理完以后 ${report} 天`, `${report} days after they are dealt with`],
      [`处理完以后再留 ${report} 天`, `for ${report} days after the report was dealt with`],
      [`每个账号每天的上限</td><td>${relay} 天`, `limit of each account</td><td>${relay} days`],
      ["最近一次用的时间最多再留一天", "The time of last use for one more day at most"],
      [`${copies} 天没有人打开就删掉`, `when nobody has opened them for ${copies} days`],
      [`留着这段私聊以后，再留 ${left} 天`, `<td>${left} more days after nobody on that server`],
      [`都删掉它以后，再留 ${left} 天`, `keeps for ${left} more days after everybody`],
      ["服务器的数据库里，还留一天", "in the database of the server for one more day"],
      ["服务器的数据库里，原文还留一天", "keeps the original for one more day"],
    ] as const) {
      expect(texts[0]).toContain(zh);
      expect(texts[1]).toContain(en);
    }
  });

  it("gives the room for the files of reports, and the shortest recovery password", () => {
    expect(byDefault("governance", "REPORT_FILES_BYTES")).toBe("1024**3");
    expect(texts[0]).toContain("最多 1 GB");
    expect(texts[1]).toContain("take up 1 GB at most");
    const password = read("core/usir-security/src/password.rs");
    const characters = found(password, /^pub const MIN_CHARS: usize = (\d+);$/m);
    expect(texts[0]).toContain(`至少要 ${characters} 个字符`);
    expect(texts[1]).toContain(`at least ${characters} characters`);
  });
});

/**
 * What the official server promises by itself, as no setting of a server does: whoever runs
 * it has to keep it (docs/launch.md, "上线以后", which has a test in
 * server/synapse-modules/tests/deploy/test_official.py).
 */
const PROMISES = { age: 16, reports: 24, answers: 7, letters: 90, notice: 30, backups: 30 };

describe("what the official server promises", () => {
  const { age, reports, answers, letters, notice, backups } = PROMISES;

  it.each([
    ["rules", `年满 ${age} 岁`, `at least ${age} years old`],
    ["privacy", `不满 ${age} 岁的`, `People under ${age} must not`],
    ["rules", `一般 ${reports} 小时以内处理`, `usually deal with a report within ${reports} hours`],
    ["child-safety", `收到以后 ${reports} 小时以内处理`, `deal with them within ${reports} hours`],
    ["help", `一般 ${answers} 天以内答复`, `usually answer within ${answers} days`],
    ["help", `处理完以后再留 ${letters} 天`, `${letters} days after the matter is closed.`],
    ["privacy", `处理完以后 ${letters} 天。`, `${letters} days after the matter is closed, unless`],
    ["appeals", `处理完以后再留 ${letters} 天`, `${letters} days after the matter is closed.`],
    ["rules", `会至少提前 ${notice} 天`, `change at least ${notice} days before`],
    ["privacy", `会至少提前 ${notice} 天`, `change at least ${notice} days before`],
    ["privacy", `备份最多留 ${backups} 天`, `kept for ${backups} days at most`],
  ] as const)("is on the page %s, in both languages: %s", (name, zh, en) => {
    expect(TEXTS.zh[name].body.text).toContain(zh);
    expect(TEXTS.en[name].body.text).toContain(en);
  });
});

describe("the page with help", () => {
  // https://developer.apple.com/app-store/review/guidelines/#1.5
  it("says how to reach us before all else, and what to write at its end", () => {
    for (const language of LANGUAGES) {
      const { body, headings } = readText(language, "help", { facts: FILLED });
      const [first = ""] = /<p>.*?<\/p>/s.exec(body.text) ?? [];
      expect(first).toContain(`href="mailto:${MAIL}"`);
      expect(headings.at(-1)?.id).toBe("contact");
      expect(body.text.split('<h2 id="contact">')[1]).toContain(`href="mailto:${MAIL}"`);
    }
  });

  it("says what each part of the copy of one's own data is", () => {
    const contract = read("contracts/http/client-governance.yaml");
    const [, copy = ""] = /\n {4}OwnData:\n(.*?)\n {4}\w+:\n/s.exec(contract) ?? [];
    const parts = [...copy.matchAll(/^ {8}(\w+):/gm)].map((m) => m[1]);
    expect(parts).toContain("messages");
    for (const language of LANGUAGES) {
      const { text } = TEXTS[language].help.body;
      const [, table = ""] = /<h2 id="your-data">.*?<tbody>(.*?)<\/tbody>/s.exec(text) ?? [];
      const names = [...table.matchAll(/<tr>\s*<td>(.*?)<\/td>/gs)].flatMap((row) =>
        [...(row[1] ?? "").matchAll(CODE)].map((m) => m[1]),
      );
      expect(names.sort()).toEqual([...parts].sort());
    }
  });

  it("gives the days of private chats that the official server has", () => {
    const dm = byDefault("retention", "retention.dm_days");
    expect(TEXTS.zh.help.body.text).toContain(`官方服务器上的私聊只留 ${dm} 天`);
    expect(TEXTS.en.help.body.text).toContain(`${dm} days of private chats on the official`);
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
  const cli = read(`${MODULES}auth/admin_cli.py`);
  const commands = new Set([...cli.matchAll(/add_parser\(\s*"([a-z-]+)"/g)].map((m) => m[1]));
  const flags = new Set([...cli.matchAll(/add_argument\(\s*"(--[a-z-]+)"/g)].map((m) => m[1]));
  flags.add("--help");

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
        .filter((line) => !line.includes("systemctl")) // the machine's, not one of ours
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
    const daily = (lines: readonly string[]) =>
      lines.filter((line) => / --backup-daily \d/.test(line));
    const readme = daily(
      codeOf(read("server/deploy/README.md")).flatMap((block) => block.split("\n")),
    );
    expect(readme).toHaveLength(1);
    for (const page of pages) {
      expect(daily(code(page))).toEqual(readme);
    }
  });

  it("takes off the machine what the deployment's README takes off, and the same way", () => {
    const WHAT = /docker compose down[ a-z-]*|\/(?:opt|usr|etc)\/[\w./*-]+/g;
    const named = (text: string, code: RegExp) =>
      [...text.matchAll(code)].flatMap(([piece]) =>
        [...piece.matchAll(WHAT)].map(([what]) => what),
      );
    const readme = /^### 卸载\n([\s\S]*?)^## /m.exec(read("server/deploy/README.md"))?.[1] ?? "";
    const taken = named(readme, /```[\s\S]*?```|`[^`]+`/g).filter((what) => !/\/bin\/b/.test(what));
    expect(taken.length).toBeGreaterThan(4);
    for (const page of pages) {
      const body = page.sections.find(({ id }) => id === "uninstall")?.body.text ?? "";
      expect(named(body, /<code>[\s\S]*?<\/code>/g)).toEqual(taken);
    }
  });

  it("writes the addresses of cloud storage the way the deployment's README does", () => {
    const addresses = (text: string) =>
      [...text.matchAll(/https:\/\/[\w./-]*BUCKET[\w./-]*/g)].map((m) => m[0]);
    const readme = addresses(read("server/deploy/README.md"));
    expect(readme.length).toBeGreaterThan(4);
    for (const page of pages) {
      expect(addresses(page.body.text)).toEqual(readme);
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

  it("says how long the answers of settled requests to join are in the database", () => {
    const baseline = read("server/deploy/dev/synapse/baseline.yaml");
    expect(found(baseline, /^redaction_retention_period: (\d+)d$/m)).toBe("1");
    const [zh, en] = pages.map((page) => page.body.text);
    expect(zh).toContain("加入申请的答案（有了结果的，一天以后就没有了）");
    expect(en).toContain("(gone a day after a request is settled)");
  });

  it("gives the room for the files of reports that the module has by default", () => {
    expect(byDefault("governance", "REPORT_FILES_BYTES")).toBe("1024**3");
    const amount = "1 GB";
    const [zh, en] = pages.map((page) => page.body.text);
    expect(zh).toContain(`每个举报人最多 ${amount}`);
    expect(en).toContain(`No more than ${amount} for each account that reports`);
  });

  it("says how to handle reports with the module's numbers", () => {
    const [zh = "", en = ""] = pages.map(
      (page) => /<h3 id="reports">[\s\S]*?(?=<h[23] )/.exec(page.body.text)?.[0],
    );
    for (const [setting, name, inZh, inEn] of [
      ["report_retention_days", "REPORT_RETENTION_DAYS", "再留 # 天", "for another # days"],
      ["appeal_period_days", "APPEAL_PERIOD_DAYS", "默认 # 天", "is # days by default"],
      ["closure_days", "CLOSURE_DAYS", "先冻结 # 天", "frozen for # days"],
    ] as const) {
      const days = byDefault("governance", name);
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
      const { ADVICE_TEXT, DELETION_TEXT, REASON_LABELS, REPORT_TEXT, SUBJECT_TEXT } = texts;
      const { CONNECTIONS_TEXT, OIDC_TEXT, PUSH_TEXT, TOLD_TEXT } = texts;
      const { retention, storage, settings, ...named } = PAGE_TITLES;
      for (const page of Object.values(named)) {
        expect(guide).toContain(onPage(page));
      }
      for (const { title } of [CONNECTIONS_TEXT, OIDC_TEXT, PUSH_TEXT]) {
        expect(guide).toContain(title);
      }
      const elsewhere = COMMON_TEXT.said("other.example", EVIDENCE_LABELS.verified);
      const withoutColon = (label: string) => label.replace(/(：|: ?)$/, "");
      for (const words of [
        ...Object.values(EVIDENCE_LABELS),
        REASON_LABELS.minors,
        `${elsewhere}${COMMON_TEXT.aside(COMMON_TEXT.notCheckedHere)}`,
        LOGINS_TEXT.end,
        ACCOUNT_TEXT.removeGuard,
        ...[SUBJECT_TEXT.reports, SUBJECT_TEXT.actions, REPORT_TEXT.goTo].map(withoutColon),
        SUBJECT_TEXT.look,
        // The reason stands before it.
        ADVICE_TEXT.summary("").replace(/^“”(：|: )/, ""),
        withoutColon(TOLD_TEXT.ready),
        DELETION_TEXT.open,
        CONNECTIONS_TEXT.retry,
      ]) {
        expect(guide).toContain(`“${words}”`);
      }
      // What everybody sees of a message that an operator deleted.
      const [left = ""] = /“.*?”/.exec(DELETION_TEXT.plain) ?? [];
      expect(left).not.toBe("");
      expect(guide).toContain(left);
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
      const [block = ""] = /(?<=<pre tabindex="0"><code>)[\s\S]*?(?=<\/code>)/.exec(section) ?? [];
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
      const letter = read(`${MODULES}auth/texts/update_email.${language}.txt`).split("\n");
      const steps = letter.filter((line) => /^(?:curl|sudo) /.test(line));
      expect(steps).toEqual(["sudo usir-admin upgrade"]);
      const page = TEXTS[language]["self-host"];
      const upgrade = /<h2 id="upgrade">[\s\S]*?(?=<h[23] )/.exec(page.body.text)?.[0] ?? "";
      const [block = ""] = /(?<=<pre tabindex="0"><code>)[\s\S]*?(?=<\/code>)/.exec(upgrade) ?? [];
      expect(decode(block).trimEnd().split("\n")).toEqual(steps);
      // Where the letter sends for what each version changes.
      const [releases] = letter.filter((line) => line.endsWith("/RELEASES.md"));
      expect(releases).toBeDefined();
      expect(code(page)).toContain(releases);
    }
  });
});
