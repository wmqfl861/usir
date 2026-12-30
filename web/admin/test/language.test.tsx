// SPDX-License-Identifier: AGPL-3.0-only
import { render } from "preact";
import { act } from "preact/test-utils";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { pickLanguage } from "../src/language.ts";
import { FakeServer } from "./fake.ts";

const SESSION = "/_usir/admin/v1/session";
const KEY = "usir_admin_language";

describe("the language", () => {
  it.each([
    [null, ["zh-CN", "en"], "zh"],
    [null, ["zh-Hant-TW"], "zh"],
    [null, ["ZH"], "zh"],
    [null, ["en-US", "zh-CN"], "en"],
    // The first of the two that the browser asks for, whatever else it asks for before.
    [null, ["ja", "zh-CN", "en"], "zh"],
    [null, ["de", "en"], "en"],
    // Neither of the two.
    [null, ["de", "zha"], "en"],
    [null, [], "en"],
    // What the operator chose goes first.
    ["en", ["zh-CN"], "en"],
    ["zh", ["en-US"], "zh"],
    ["fr", ["zh-CN"], "zh"],
  ] as const)("chosen %j, asked for %j: %s", (chosen, preferences, language) => {
    expect(pickLanguage(chosen, preferences)).toBe(language);
  });
});

describe("the page", () => {
  let root: HTMLElement;
  const asked = navigator.languages;
  const ask = (languages: readonly string[]) =>
    Object.defineProperty(navigator, "languages", { value: languages, configurable: true });

  beforeEach(() => {
    root = document.createElement("div");
    document.body.append(root);
    // It decides when it loads.
    vi.resetModules();
  });

  afterEach(() => {
    act(() => render(null, root));
    root.remove();
    ask(asked);
    localStorage.clear();
    vi.restoreAllMocks();
    window.history.replaceState(null, "", "/admin/");
  });

  /** Loads the page anew at ``path``, signed in or not. */
  async function load(path: string, signedIn: boolean) {
    const [{ AdminApi }, { App }, { DirectoryApi }] = await Promise.all([
      import("../src/api.ts"),
      import("../src/app.tsx"),
      import("../src/directory.ts"),
    ]);
    const server = new FakeServer();
    if (signedIn) {
      const until = Date.UTC(2026, 11, 24, 12);
      vi.spyOn(Date, "now").mockReturnValue(until - 3_600_000);
      server.answer("GET", SESSION, 200, { v: 1, actor: "ak", expires_ts: until });
    }
    window.history.replaceState(null, "", path);
    const api = new AdminApi(server.fetch);
    act(() => {
      render(
        <App api={api} directory={new DirectoryApi(api, server.fetch)} window={window} />,
        root,
      );
    });
    await vi.waitFor(() => expect(root.querySelector("h2")).not.toBeNull());
  }

  const button = () => root.querySelector<HTMLButtonElement>("button.language");

  it("is in Chinese for a browser that asks for it, with a button to English", async () => {
    await load("/admin/", false);
    expect(root.textContent).toContain("请用登录链接进入");
    expect([button()?.textContent, button()?.lang]).toEqual(["English", "en"]);
    expect(localStorage).toHaveLength(0);
  });

  it("is in English for a browser that asks for it, with a button to Chinese", async () => {
    ask(["en-GB", "en"]);
    await load("/admin/accounts", true);
    expect(root.querySelector("header")?.textContent).toMatch(/Signed in as ak until 24 Dec 2026/);
    expect([...root.querySelectorAll("nav a")].map((a) => a.textContent)).toEqual([
      "Overview",
      "Reports",
      "Accounts",
      "Communities",
      "Files",
      "Blocked servers",
      "Announcements",
      "Contact",
      "Invite codes",
      "Retention",
      "Storage limits",
      "Settings",
      "Governance log",
    ]);
    expect([button()?.textContent, button()?.lang]).toEqual(["中文", "zh-CN"]);
    expect(localStorage).toHaveLength(0);
  });

  it("remembers the language that the operator chose, and nothing else", async () => {
    await load("/admin/reports", true);
    const reload = vi.spyOn(window.location, "reload").mockImplementation(() => {});
    button()?.click();
    expect(reload).toHaveBeenCalledOnce();
    expect({ ...localStorage }).toEqual({ [KEY]: "en" });
    expect(window.location.pathname).toBe("/admin/reports");

    act(() => render(null, root));
    vi.resetModules();
    await load("/admin/reports", true);
    expect(root.querySelector("h2")?.textContent).toBe("Reports");
    expect(button()?.textContent).toBe("中文");
  });

  it("works in a browser that stores nothing, but does not load again for nothing", async () => {
    // So browsers do it: already asking for the storage is refused.
    const refused = vi.spyOn(window, "localStorage", "get").mockImplementation(() => {
      throw new DOMException("Access is denied for this document.", "SecurityError");
    });
    const reload = vi.spyOn(window.location, "reload").mockImplementation(() => {});
    await load("/admin/", false);
    expect(root.textContent).toContain("请用登录链接进入");
    button()?.click();
    expect(refused).toHaveBeenCalledTimes(2);
    expect(reload).not.toHaveBeenCalled();
    refused.mockRestore();
  });
});
