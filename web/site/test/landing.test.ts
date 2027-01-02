// SPDX-License-Identifier: AGPL-3.0-only
// The pages /u and /c in happy-dom, with the markup the build writes (tools/pages.ts).

import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { WEBSITE_DOMAIN } from "../../shared/constants.ts";
import { type Browser, OPENS_WITHIN_MS, renderLanding, startLanding } from "../src/landing.ts";
import { LANDING } from "../src/strings.ts";
import type { Device } from "../src/where.ts";
import { DEFAULT_CONFIG } from "../tools/config.ts";
import { readText, sitePages } from "../tools/pages.ts";
import { CHROME, QQ, SAFARI, WECHAT, WEIBO, WINDOWS } from "./agents.ts";
import { type Watch, watch } from "./guard.ts";
import { readCode, squaresOf } from "./qr-reader.ts";
import { CHINESE, readable } from "./wording.ts";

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

const on = (device: Device, ...languages: string[]): Browser => ({ ...device, languages });

const byId = (id: string) => document.getElementById(id) as HTMLElement;
const link = (id: string) => document.getElementById(id) as HTMLAnchorElement;

/** What a phone reads from the page's QR code, or null when none shows. */
function scan(): string | null {
  const [drawing, path] = [
    document.querySelector("#code svg"),
    document.querySelector("#code path"),
  ];
  const [squares, box] = [path?.getAttribute("d") ?? "", drawing?.getAttribute("viewBox") ?? ""];
  if (byId("code").hidden) {
    expect(squares).toBe("");
    return null;
  }
  return readCode(squaresOf(squares, box));
}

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
    const parsed = renderLanding(document, { search: "", hash }, on(CHROME, "zh-CN", "en"));
    expect(parsed).toEqual({
      result: "valid",
      kind: "user",
      fields: { user_id: USER, master_key: KEY, current_key: CURRENT },
    });
    expect(document.documentElement.lang).toBe("zh-CN");
    expect(byId("title").textContent).toBe("U社 联系人链接");
    expect(byId("text").textContent).toBe(LANDING.zh.userText);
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
      on(CHROME, "zh"),
    );
    expect(parsed.result).toBe("valid");
  });
});

describe("a community link", () => {
  it("shows the server, in English for an English browser", () => {
    show("c");
    const hash = `#hs1.usir.test/${SPACE}`;
    renderLanding(document, { search: "", hash }, on(CHROME, "en-GB", "zh-CN"));
    expect(document.documentElement.lang).toBe("en");
    expect(byId("title").textContent).toBe("U社 community link");
    expect(byId("text").textContent).toBe(LANDING.en.communityText);
    expect(byId("subject").textContent).toBe("hs1.usir.test");
    expect(link("open").getAttribute("href")).toBe(`usir://c${hash}`);
    expect(link("download").getAttribute("href")).toBe("/en/download");
    expect(link("home").getAttribute("href")).toBe("/en/");
  });

  it("is read on /c only: the page says which kind it expects", () => {
    show("c");
    expect(
      renderLanding(document, { search: "", hash: `#${USER}/${KEY}/${CURRENT}` }, on(CHROME, "zh"))
        .result,
    ).toBe("malformed");
    show("u");
    expect(
      renderLanding(document, { search: "", hash: `#hs1.usir.test/${SPACE}` }, on(CHROME, "zh"))
        .result,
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
    expect(renderLanding(document, { search: "", hash }, on(CHROME, "zh-CN")).result).toBe(
      "malformed",
    );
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
      renderLanding(document, { search: "", hash: `#${USER}/${KEY}/${CURRENT}` }, on(CHROME, "zh"))
        .result,
    ).toBe("valid");
    renderLanding(document, { search: "", hash: "#nothing" }, on(CHROME, "zh"));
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
    renderLanding(document, { search: address.search, hash: address.hash }, on(CHROME, "zh-CN"));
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

describe.each(["zh", "en"] as const)("where the page is (%s)", (language) => {
  const words = LANDING[language];
  const hash = `#hs1.usir.test/${SPACE}`;
  const at = (device: Device, fragment = hash) => {
    show("c");
    renderLanding(document, { search: "", hash: fragment }, on(device, language));
  };
  const buttons = () =>
    ["open", "download", "copy"].filter((id) => !byId(id).hidden && byId(id).textContent !== "");

  it("a browser on a phone: the app, the download and the link", () => {
    at(SAFARI);
    expect(byId("first").hidden).toBe(true);
    expect(buttons()).toEqual(["open", "download", "copy"]);
    expect(byId("note").textContent).toBe(words.noApp);
  });

  it("WeChat, which opens no other app: the way to the browser, and no button that does nothing", () => {
    at(WECHAT);
    expect(byId("first").hidden).toBe(false);
    expect(byId("first").textContent).toBe(words.first.wechat);
    expect(buttons()).toEqual(["download", "copy"]);
    // There the link does not open in the app straight away.
    expect(byId("note").textContent).toBe("");
  });

  it.each([
    ["qq", QQ],
    ["app", WEIBO],
  ] as const)(
    "another app (%s): the way to the browser, and the button, which may work",
    (name, device) => {
      at(device);
      expect(byId("first").hidden).toBe(false);
      expect(byId("first").textContent).toBe(words.first[name]);
      expect(buttons()).toEqual(["open", "download", "copy"]);
      expect(byId("note").textContent).toBe("");
    },
  );

  it("a computer: the link as a code for the phone, and no button for the app", () => {
    at(WINDOWS);
    expect(byId("first").hidden).toBe(false);
    expect(byId("first").textContent).toBe(words.scan);
    expect(scan()).toBe(`https://${WEBSITE_DOMAIN}/c${hash}`);
    expect(document.querySelector("#code svg")?.getAttribute("aria-label")).toBe(words.code);
    expect(buttons()).toEqual(["download", "copy"]);
    expect(byId("note").textContent).toBe(words.noApp);
  });

  it("a link too long for a code, on a computer: to send it to the phone", () => {
    // Every character of the server's name as %XX, which is the same link.
    const server = `${`${"a".repeat(60)}.`.repeat(3)}test`;
    const long = `#${server.replace(/./g, (c) => `%${c.charCodeAt(0).toString(16)}`)}/${SPACE}`;
    at(WINDOWS, long);
    expect(document.body.dataset.result).toBe("valid");
    expect(scan()).toBeNull();
    expect(byId("first").textContent).toBe(words.first.computer);
  });

  it("the link of an account has no code: scanned in person it would pass for the account's own", () => {
    show("u");
    const account = `#${USER}/${KEY}/${CURRENT}`;
    renderLanding(document, { search: "", hash: account }, on(WINDOWS, language));
    expect(document.body.dataset.result).toBe("valid");
    expect(scan()).toBeNull();
    expect(byId("first").textContent).toBe(words.first.computer);
  });

  it.each([
    ["Safari", SAFARI],
    ["WeChat", WECHAT],
    ["QQ", QQ],
    ["Weibo", WEIBO],
  ])("a phone needs no code (%s)", (_name, device) => {
    at(device);
    expect(scan()).toBeNull();
  });

  it.each([
    ["Chrome", CHROME],
    ["WeChat", WECHAT],
    ["a computer", WINDOWS],
  ])("a link that does not read, in %s: how to get all of it", (_name, device) => {
    at(device, hash.slice(0, -1));
    expect(byId("text").textContent).toBe(words.invalidText);
    expect(byId("first").hidden).toBe(true);
    expect(buttons()).toEqual(["download"]);
    expect(scan()).toBeNull();
    expect(byId("note").textContent).toBe("");
    expect(byId("link").textContent).toBe("");
  });
});

it.each([
  ["a user link", "u", `#${USER}/${KEY}/${CURRENT}`],
  ["a community link", "c", `#hs1.usir.test/${SPACE}`],
  ["one that does not read", "c", "#nothing"],
] as const)("%s has nothing in Chinese for an English browser", (_name, kind, hash) => {
  for (const device of [SAFARI, WECHAT, QQ, WEIBO, WINDOWS]) {
    show(kind);
    expect(readable(document)).toMatch(CHINESE);
    renderLanding(document, { search: "", hash }, on(device, "en"));
    expect(readable(document)).not.toMatch(CHINESE);
    expect(readable(document)).toContain(LANDING.en.download);
  }
});

it.each(["zh", "en"] as const)(
  "the words name the buttons and the title that are there (%s)",
  (language) => {
    const { copy, download, invalidTitle, stuck } = LANDING[language];
    expect(stuck).toContain(`“${copy}”`);
    expect(stuck).toContain(`“${download}”`);
    expect(readText(language, "help").body.text).toContain(`“${invalidTitle}”`);
  },
);

it("another link in the same page gets another code, and one that does not read gets none", () => {
  const [one, two] = [`#hs1.usir.test/${SPACE}`, `#hs2.usir.test/${SPACE}`];
  show("c");
  for (const hash of [one, two, "#nothing", one]) {
    renderLanding(document, { search: "", hash }, on(WINDOWS, "zh-CN"));
    expect(scan()).toBe(hash === "#nothing" ? null : `https://${WEBSITE_DOMAIN}/c${hash}`);
  }
});

/** Opens a page in this browser and starts its script, as the page itself does. */
async function start(kind: "u" | "c", address: string, device: Device): Promise<void> {
  show(kind);
  history.replaceState(null, "", address);
  // happy-dom tells of the new fragment in a moment, which no browser does here.
  await new Promise((done) => setTimeout(done));
  vi.spyOn(navigator, "userAgent", "get").mockReturnValue(device.userAgent);
  vi.spyOn(navigator, "maxTouchPoints", "get").mockReturnValue(device.maxTouchPoints);
  vi.spyOn(navigator, "languages", "get").mockReturnValue(["zh-CN"]);
  // No link leads anywhere here.
  document.body.addEventListener("click", (event) => event.preventDefault(), { once: true });
  startLanding(window);
}

describe("the button that opens the app", () => {
  const words = LANDING.zh;
  const hide = (hidden: boolean) => {
    vi.spyOn(document, "hidden", "get").mockReturnValue(hidden);
    document.dispatchEvent(new Event("visibilitychange"));
  };
  beforeEach(async () => {
    await start("u", `/u#${USER}/${KEY}/${CURRENT}`, SAFARI);
    vi.useFakeTimers();
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  it("says what to do next when the page is still there after a while", () => {
    link("open").click();
    vi.advanceTimersByTime(OPENS_WITHIN_MS - 1);
    expect(byId("note").textContent).toBe(words.noApp);
    vi.advanceTimersByTime(1);
    expect(byId("note").textContent).toBe(words.stuck);
  });

  it("says nothing when the app takes the page's place", () => {
    link("open").click();
    vi.advanceTimersByTime(500);
    hide(true);
    vi.advanceTimersByTime(60_000);
    hide(false);
    vi.advanceTimersByTime(60_000);
    expect(byId("note").textContent).toBe(words.noApp);
  });

  it("counts from the last tap", () => {
    link("open").click();
    vi.advanceTimersByTime(OPENS_WITHIN_MS - 1);
    link("open").click();
    vi.advanceTimersByTime(OPENS_WITHIN_MS - 1);
    expect(byId("note").textContent).toBe(words.noApp);
    vi.advanceTimersByTime(1);
    expect(byId("note").textContent).toBe(words.stuck);
  });

  it("does not talk over what copying the link says", async () => {
    vi.spyOn(navigator.clipboard, "writeText").mockResolvedValue();
    link("open").click();
    byId("copy").click();
    await vi.advanceTimersByTimeAsync(OPENS_WITHIN_MS);
    expect(byId("note").textContent).toBe(words.copied);
  });

  it("starts afresh with another link", async () => {
    vi.spyOn(navigator.clipboard, "writeText").mockRejectedValue(new Error("denied"));
    document.execCommand = () => false;
    byId("copy").click();
    await vi.advanceTimersByTimeAsync(0);
    // As easy to see as what to do first.
    expect(byId("note").className).toBe("first");
    expect(byId("link").hidden).toBe(false);
    link("open").click();
    window.dispatchEvent(new HashChangeEvent("hashchange"));
    await vi.advanceTimersByTimeAsync(OPENS_WITHIN_MS);
    expect(byId("note").textContent).toBe(words.noApp);
    expect(byId("note").className).toBe("note");
    expect(byId("link").hidden).toBe(true);
  });
});

describe("the button that copies the link", () => {
  const words = LANDING.zh;
  const address = `/c?from=chat#hs1.usir.test/${SPACE}`;
  /** Without what a chat put into the query: the link as the app gives it out. */
  const whole = `https://${WEBSITE_DOMAIN}/c#hs1.usir.test/${SPACE}`;
  const press = async () => {
    byId("copy").click();
    await vi.waitFor(() => expect(byId("note").textContent).toMatch(/复制/));
  };
  /** What the old way of copying finds selected; it answers whether it worked. */
  const oldWay = (works: boolean | Error) => {
    const taken: string[] = [];
    document.execCommand = (command: string) => {
      const field = document.activeElement as HTMLTextAreaElement;
      taken.push(
        `${command} ${field.value.slice(field.selectionStart ?? 0, field.selectionEnd ?? 0)}`,
      );
      if (works instanceof Error) {
        throw works;
      }
      return works;
    };
    return taken;
  };

  it.each([
    ["a phone", CHROME, words.copied],
    ["a computer", WINDOWS, words.copiedOnComputer],
  ])("copies all of it on %s, and says where it goes", async (_name, device, next) => {
    await start("c", address, device);
    const write = vi.spyOn(navigator.clipboard, "writeText").mockResolvedValue();
    await press();
    expect(write.mock.calls).toEqual([[whole]]);
    expect(byId("note").textContent).toBe(next);
    expect(byId("link").hidden).toBe(true);
    expect(document.activeElement).toBe(byId("copy"));
  });

  it("copies the old way where the browser has no clipboard or refuses it", async () => {
    await start("c", address, WECHAT);
    vi.spyOn(navigator.clipboard, "writeText").mockRejectedValue(new Error("denied"));
    const taken = oldWay(true);
    await press();
    expect(taken).toEqual([`copy ${whole}`]);
    expect(byId("note").textContent).toBe(words.copied);
    expect(document.querySelector("textarea")).toBeNull();
    expect(document.activeElement).toBe(byId("copy"));
  });

  it.each([
    ["refuses", false],
    ["breaks", new Error("not here")],
  ])("shows the link when that %s too", async (_name, works) => {
    await start("c", address, WECHAT);
    vi.spyOn(navigator.clipboard, "writeText").mockRejectedValue(new Error("denied"));
    oldWay(works);
    await press();
    expect(byId("note").textContent).toBe(words.copyByHand);
    expect(byId("link").hidden).toBe(false);
    expect(byId("link").textContent).toBe(whole);
    expect(document.querySelector("textarea")).toBeNull();
  });
});
