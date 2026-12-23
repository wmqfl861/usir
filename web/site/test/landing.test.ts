// SPDX-License-Identifier: AGPL-3.0-only
// The pages /u and /c in happy-dom, with the markup the build writes (tools/pages.ts).

import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { renderLanding, startLanding } from "../src/landing.ts";
import { DEFAULT_CONFIG } from "../tools/config.ts";
import { sitePages } from "../tools/pages.ts";
import { type Watch, watch } from "./guard.ts";

const USER = "@k7i74pbfe7w2cfamlxltam6cp77nysjkf:hs1.usir.test";
const KEY = "yoiJflzW2eVz8uMK4Bkpaqqq5utoWxHd-68UGU8sKkY";
/** A key identity's user link ends with its current key (links.md). */
const CURRENT = "3OQ1MKwmbXiEN7d9C8Zezapw6KcH-W4g1UZQ_QcdmSc";
const SPACE = "!t7QH-LvpYdY6kr-pfP1VIL21NUAbREtZSq-WM3eiiFY";

function show(kind: "u" | "c"): void {
  const page = sitePages(DEFAULT_CONFIG).find((p) => p.file === `${kind}.html`);
  if (page === undefined) {
    throw new Error(`no ${kind}.html`);
  }
  document.documentElement.lang = page.lang;
  document.title = page.title;
  document.body.innerHTML = page.body.text;
  for (const name of Object.keys(document.body.dataset)) {
    delete document.body.dataset[name];
  }
  Object.assign(document.body.dataset, page.data);
}

const byId = (id: string) => document.getElementById(id) as HTMLElement;
const link = (id: string) => document.getElementById(id) as HTMLAnchorElement;

let seen: Watch;
beforeEach(() => {
  seen = watch();
});
afterEach(() => {
  expect(seen.sent).toEqual([]);
  expect(seen.logged).toEqual([]);
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

describe("a user link", () => {
  it("shows whose it is and opens it in the app", () => {
    show("u");
    const hash = `#${USER}/${KEY}/${CURRENT}`;
    const parsed = renderLanding(document, { search: "", hash }, ["zh-CN", "en"]);
    expect(parsed).toEqual({
      result: "valid",
      kind: "user",
      fields: { user_id: USER, master_key: KEY, current_key: CURRENT },
    });
    expect(document.documentElement.lang).toBe("zh-CN");
    expect(byId("title").textContent).toBe("U社 联系人链接");
    expect(document.title).toBe("U社 联系人链接");
    expect(byId("subject").textContent).toBe(USER);
    expect(byId("subject").hidden).toBe(false);
    expect(link("open").getAttribute("href")).toBe(`usir://u${hash}`);
    expect(link("open").hidden).toBe(false);
    expect(link("download").getAttribute("href")).toBe("/download");
    expect(link("home").getAttribute("href")).toBe("/");
    expect(document.body.dataset.result).toBe("valid");
  });

  it("ignores the query, like the app", () => {
    show("u");
    const parsed = renderLanding(
      document,
      { search: "?from=chat", hash: `#${USER}/${KEY}/${CURRENT}` },
      ["zh"],
    );
    expect(parsed.result).toBe("valid");
  });
});

describe("a community link", () => {
  it("shows the server, in English for an English browser", () => {
    show("c");
    const hash = `#hs1.usir.test/${SPACE}`;
    renderLanding(document, { search: "", hash }, ["en-GB", "zh-CN"]);
    expect(document.documentElement.lang).toBe("en");
    expect(byId("title").textContent).toBe("U社 community link");
    expect(byId("subject").textContent).toBe("hs1.usir.test");
    expect(link("open").getAttribute("href")).toBe(`usir://c${hash}`);
    expect(link("download").getAttribute("href")).toBe("/en/download");
    expect(link("home").getAttribute("href")).toBe("/en/");
  });

  it("is read on /c only: the page says which kind it expects", () => {
    show("c");
    expect(
      renderLanding(document, { search: "", hash: `#${USER}/${KEY}/${CURRENT}` }, ["zh"]).result,
    ).toBe("malformed");
    show("u");
    expect(
      renderLanding(document, { search: "", hash: `#hs1.usir.test/${SPACE}` }, ["zh"]).result,
    ).toBe("malformed");
  });
});

describe("a link that does not read", () => {
  it.each([
    ["no fragment", ""],
    ["one segment", `#${USER}`],
    ["a key identity without its current key", `#${USER}/${KEY}`],
    ["a bad key", `#${USER}/${KEY.slice(1)}/${CURRENT}`],
    ["a raw space", `#${USER} /${KEY}/${CURRENT}`],
    ["an upper-case server name", `#${USER.replace("hs1", "HS1")}/${KEY}/${CURRENT}`],
  ])("%s: offers only the download", (_name, hash) => {
    show("u");
    expect(renderLanding(document, { search: "", hash }, ["zh-CN"]).result).toBe("malformed");
    expect(byId("title").textContent).toBe("链接不完整");
    expect(byId("subject").hidden).toBe(true);
    expect(byId("subject").textContent).toBe("");
    expect(link("open").hidden).toBe(true);
    expect(link("open").hasAttribute("href")).toBe(false);
    expect(link("download").hidden).toBe(false);
    expect(document.body.dataset.result).toBe("malformed");
  });

  it("hides what an earlier valid link showed", () => {
    show("u");
    expect(
      renderLanding(document, { search: "", hash: `#${USER}/${KEY}/${CURRENT}` }, ["zh"]).result,
    ).toBe("valid");
    renderLanding(document, { search: "", hash: "#nothing" }, ["zh"]);
    expect(link("open").hidden).toBe(true);
    expect(byId("subject").hidden).toBe(true);
  });
});

describe("every web vector of links.json", () => {
  const here = dirname(fileURLToPath(import.meta.url));
  const vectors = (
    JSON.parse(
      readFileSync(join(here, "../../../contracts/testvectors/links/links.json"), "utf8"),
    ) as {
      parse: {
        id: string;
        link: string;
        web?: boolean;
        result: string;
        fields?: Record<string, string>;
      }[];
    }
  ).parse.filter((v) => v.web === true);

  it.each(vectors.map((v) => [v.id, v] as const))("%s", (_id, v) => {
    // What the browser hands the script for this address.
    const address = new URL(v.link);
    show(address.pathname === "/c" ? "c" : "u");
    renderLanding(document, { search: address.search, hash: address.hash }, ["zh-CN"]);
    expect(document.body.dataset.result).toBe(v.result);
    const shown = v.fields?.user_id ?? v.fields?.server_name ?? "";
    expect(byId("subject").textContent).toBe(shown);
  });
});

describe("startLanding", () => {
  it("reads the link again when only the part after # changes", async () => {
    show("u");
    history.replaceState(null, "", `/u#${USER}/${KEY}/${CURRENT}`);
    startLanding(window);
    expect(document.body.dataset.result).toBe("valid");
    const changed = new Promise((done) =>
      window.addEventListener("hashchange", done, { once: true }),
    );
    location.hash = "#nothing";
    await changed;
    expect(document.body.dataset.result).toBe("malformed");
    expect(link("open").hidden).toBe(true);
  });
});
