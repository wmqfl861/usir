// SPDX-License-Identifier: AGPL-3.0-only
// The tunables against a stand-in admin API: the settings page with every tunable by
// sub-package, the retention and storage pages with a few, editing, checking what was
// typed before saving, saving all changes at once, and what a refusal leaves.
import { render } from "preact";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { AdminApi } from "../src/api.ts";
import type { Config, Tunable } from "../src/config.ts";
import { RetentionPage, SettingsPage, StoragePage } from "../src/config-pages.tsx";
import {
  CONFIG_GROUPS,
  formatSize,
  formatTime,
  NOTICES,
  CONFIG_TEXT as T,
  TUNABLE_LABELS,
} from "../src/strings.ts";
import { called, dom } from "./dom.ts";
import { FakeServer } from "./fake.ts";

const CONFIG = "/_usir/admin/v1/config";
const GB = 1024 ** 3;

const VALUES: Record<string, Tunable> = {
  "auth.invite_code_required": {
    value: false,
    default: false,
    type: "boolean",
    description: "注册新账号必须有邀请码",
  },
  "governance.appeal_period_days": {
    value: 30,
    default: 30,
    type: "integer",
    description: "账号被暂停后的申诉期",
    min: 7,
    max: 365,
  },
  "retention.dm_days": {
    value: 3,
    default: 3,
    type: "integer",
    description: "How long this server keeps the messages of DM rooms, in days.",
    min: 1,
    max: 3650,
    lower_after_days: 7,
  },
  "community.dissolved_days": {
    value: 7,
    default: 7,
    type: "integer",
    description: "How long the space of a dissolved community stays on this server, in days.",
    min: 0,
    max: 3650,
  },
  "community.retention_max_days": {
    value: 365,
    default: 365,
    type: "integer",
    description: "Longest retention an owner may set for chat channel messages, in days.",
    min: 1,
    max: 3650,
    lower_after_days: 7,
  },
  "media.account_bytes": {
    value: 5 * GB,
    default: 5 * GB,
    type: "integer",
    description: "Files one account may hold on this server, in bytes.",
    min: 0,
    max: 10_000 * GB,
  },
  "relay.max_file_mib": {
    value: 200,
    default: 200,
    type: "integer",
    description: "经中继传送的单个文件最大多少 MiB",
    min: 0,
    max: 100_000,
  },
  "x.mode": { value: "a", default: "a", type: "string", description: "模式", choices: ["a", "b"] },
  "x.share": { value: 0.5, default: 0.25, type: "number", description: "比例", min: 0, max: 1 },
};

let root: HTMLElement;
let page: ReturnType<typeof dom>;

beforeEach(() => {
  root = document.createElement("div");
  document.body.append(root);
  page = dom(root);
});

afterEach(() => {
  render(null, root);
  root.remove();
});

type ConfigPage = typeof SettingsPage;

function show(
  server: FakeServer,
  Page: ConfigPage = SettingsPage,
  values: Record<string, Tunable> = VALUES,
  onSessionEnded: () => void = () => {},
) {
  server.answer("GET", CONFIG, 200, { v: 1, values } satisfies Config);
  render(<Page api={new AdminApi(server.fetch)} onSessionEnded={onSessionEnded} />, root);
}

function keys(): string[] {
  return [...root.querySelectorAll<HTMLElement>("li.tunable")].map((li) => li.dataset.key ?? "");
}

function row(key: string): HTMLElement {
  const found = root.querySelector<HTMLElement>(`li.tunable[data-key="${key}"]`);
  if (found === null) {
    throw new Error(`no row ${key}`);
  }
  return found;
}

const input = (key: string) => row(key).querySelector<HTMLInputElement>("input");
const unit = (key: string) => row(key).querySelector<HTMLSelectElement>("select");
const saveButton = () => root.querySelector<HTMLButtonElement>(".save-bar button");

async function loaded(): Promise<void> {
  await vi.waitFor(() => expect(keys().length).toBeGreaterThan(0));
}

describe("the settings page", () => {
  it("lists every tunable by sub-package, in key order, with its value, default and range", async () => {
    show(new FakeServer());
    await loaded();

    expect(keys()).toEqual([
      "auth.invite_code_required",
      "community.dissolved_days",
      "community.retention_max_days",
      "governance.appeal_period_days",
      "media.account_bytes",
      "relay.max_file_mib",
      "retention.dm_days",
      "x.mode",
      "x.share",
    ]);
    expect([...root.querySelectorAll("section.tunables h3")].map((h) => h.textContent)).toEqual([
      CONFIG_GROUPS.auth,
      CONFIG_GROUPS.community,
      CONFIG_GROUPS.governance,
      CONFIG_GROUPS.media,
      CONFIG_GROUPS.relay,
      CONFIG_GROUPS.retention,
      "x",
    ]);
    expect(row("governance.appeal_period_days").textContent).toContain(
      [T.current("30 天"), T.byDefault("30 天"), T.range("7 天", "365 天")].join(" · "),
    );
    expect(row("media.account_bytes").textContent).toContain(
      T.range(formatSize(0), formatSize(10_000 * GB)),
    );
    expect(row("relay.max_file_mib").textContent).toContain(T.current("200 MiB"));
    expect(row("auth.invite_code_required").textContent).toContain(T.current(T.off));
    expect(row("governance.appeal_period_days").querySelector("code.key")?.textContent).toBe(
      "governance.appeal_period_days",
    );
  });

  it("words a tunable of the self-hosted pages itself and shows the others' own notes", async () => {
    show(new FakeServer());
    await loaded();

    const label = (key: string) => row(key).querySelector(".description")?.textContent;
    expect(label("retention.dm_days")).toBe(TUNABLE_LABELS["retention.dm_days"]);
    expect(label("community.dissolved_days")).toBe(TUNABLE_LABELS["community.dissolved_days"]);
    expect(label("media.account_bytes")).toBe(TUNABLE_LABELS["media.account_bytes"]);
    expect(label("governance.appeal_period_days")).toBe("账号被暂停后的申诉期");
  });

  it("saves only what changed, in one call, and shows the values the module answers", async () => {
    const server = new FakeServer();
    show(server);
    await loaded();
    expect(saveButton()?.disabled).toBe(true);

    page.type(input("governance.appeal_period_days"), " 45 ");
    page.type(input("retention.dm_days"), "3");
    expect(row("governance.appeal_period_days").classList.contains("changed")).toBe(true);
    expect(row("retention.dm_days").classList.contains("changed")).toBe(false);
    expect(saveButton()?.textContent).toBe(T.saveCount(1));
    expect(saveButton()?.disabled).toBe(false);

    const after = {
      ...VALUES,
      "governance.appeal_period_days": { ...VALUES["governance.appeal_period_days"], value: 45 },
    };
    server.answer("PATCH", CONFIG, 200, { v: 1, values: after });
    page.click(saveButton());

    expect(await called(server, "PATCH", CONFIG)).toEqual({
      v: 1,
      values: { "governance.appeal_period_days": 45 },
    });
    await page.shows(T.saved);
    expect(row("governance.appeal_period_days").classList.contains("changed")).toBe(false);
    expect(row("governance.appeal_period_days").textContent).toContain(T.current("45 天"));
    expect(input("governance.appeal_period_days")?.value).toBe("45");
    expect(saveButton()?.textContent).toBe(T.save);
  });

  it("says what is wrong with a value and saves nothing until it is fixed", async () => {
    const server = new FakeServer();
    show(server);
    await loaded();
    const days = "governance.appeal_period_days";
    const notice = () => row(days).querySelector("[role=alert]")?.textContent;

    for (const [typed, text] of [
      ["1.5", T.notInteger],
      ["", T.notInteger],
      ["三十", T.notInteger],
      ["366", T.tooLarge("365 天")],
      ["6", T.tooSmall("7 天")],
    ] as const) {
      page.type(input(days), typed);
      expect(notice()).toBe(text);
      expect(saveButton()?.disabled).toBe(true);
      expect(root.querySelector(".save-bar")?.textContent).toContain(T.fixFirst);
    }

    page.type(input(days), "7");
    expect(notice()).toBeUndefined();
    expect(saveButton()?.disabled).toBe(false);
    expect(server.callsTo("PATCH", CONFIG)).toEqual([]);
  });

  it("says before saving that a shorter period deletes something, and only days later", async () => {
    show(new FakeServer());
    await loaded();
    const key = "community.retention_max_days";
    const warning = () => row(key).querySelector(".waiting")?.textContent;

    page.type(input(key), "400");
    expect(warning()).toBeUndefined();
    page.type(input(key), "36");
    expect(warning()).toBe(T.lowering(7));
    // The bar that saves covers the bottom of the page: it says so too.
    expect(root.querySelector(".save-bar")?.textContent).toContain(T.loweringCount(1));
    page.type(input(key), "36x");
    expect(warning()).toBeUndefined();
    expect(root.querySelector(".save-bar")?.textContent).not.toContain(T.loweringCount(1));
    page.type(input("community.dissolved_days"), "1"); // deletes nothing anyone still uses
    expect(row("community.dissolved_days").querySelector(".waiting")).toBeNull();
  });

  it("shows a shorter period that does not count yet, and takes it back", async () => {
    const server = new FakeServer();
    show(server);
    await loaded();
    const key = "community.retention_max_days";
    const from = Date.UTC(2026, 11, 30, 12);
    const waiting = { ...VALUES[key], next_value: 36, next_from_ts: from } as Tunable;
    const waits = T.waiting("36 天", formatTime(from), "365 天");

    page.type(input(key), "36");
    page.type(input("retention.dm_days"), "9");
    const saved = { ...VALUES, [key]: waiting };
    server.answer("PATCH", CONFIG, 200, { v: 1, values: saved });
    page.click(saveButton());
    await page.shows(T.savedForLater);
    expect(root.textContent).not.toContain(T.saved);
    expect(row(key).classList.contains("changed")).toBe(false);
    expect(row(key).textContent).toContain(T.current("365 天"));
    expect(row(key).querySelector(".waiting")?.textContent).toBe(waits);
    expect(input(key)?.value).toBe("36");

    // What was set is no change; what counts now is one.
    page.type(input(key), "36");
    expect(saveButton()?.disabled).toBe(true);
    page.click(page.button(T.undo, row(key)));
    page.click(page.button(T.takeBack("365 天"), row(key)));
    expect(input(key)?.value).toBe("365");
    expect(row(key).querySelector(".waiting")).toBeNull();
    expect(page.buttons(row(key))).toEqual([T.undo]);

    server.answer("PATCH", CONFIG, 200, { v: 1, values: VALUES });
    page.click(saveButton());
    await page.shows(T.saved);
    expect(server.callsTo("PATCH", CONFIG).at(-1)?.body).toEqual({ v: 1, values: { [key]: 365 } });
    expect(row(key).querySelector(".waiting")).toBeNull();
  });

  it("switches a boolean and picks a choice", async () => {
    const server = new FakeServer();
    show(server);
    await loaded();

    const toggle = input("auth.invite_code_required");
    expect(toggle?.type).toBe("checkbox");
    page.click(toggle);
    page.choose(unit("x.mode"), "b");
    server.answer("PATCH", CONFIG, 200, { v: 1, values: VALUES });
    page.click(saveButton());

    expect(await called(server, "PATCH", CONFIG)).toEqual({
      v: 1,
      values: { "auth.invite_code_required": true, "x.mode": "b" },
    });
  });

  it("edits a size as an amount and a unit, and sends bytes", async () => {
    const server = new FakeServer();
    show(server);
    await loaded();
    const key = "media.account_bytes";
    expect(input(key)?.value).toBe("5");
    expect(unit(key)?.value).toBe("GB");
    expect(unit(key)?.getAttribute("aria-label")).toBe(T.unitOf(key));

    page.type(input(key), "20000");
    expect(row(key).querySelector("[role=alert]")?.textContent).toBe(
      T.tooLarge(formatSize(10_000 * GB)),
    );
    page.type(input(key), "2.5");
    page.choose(unit(key), "MB");
    expect(input(key)?.value).toBe("2.5");
    expect(unit(key)?.value).toBe("MB");
    page.type(input(key), "abc");
    expect(row(key).querySelector("[role=alert]")?.textContent).toBe(T.notType);
    page.type(input(key), "1.5");
    page.choose(unit(key), "TB");
    server.answer("PATCH", CONFIG, 200, { v: 1, values: VALUES });
    page.click(saveButton());

    expect(await called(server, "PATCH", CONFIG)).toEqual({
      v: 1,
      values: { [key]: 1.5 * 1024 ** 4 },
    });
  });

  it("puts a value back to its default, or drops an edit", async () => {
    const server = new FakeServer();
    show(server);
    await loaded();

    expect(page.buttons(row("governance.appeal_period_days"))).toEqual([]);
    page.click(page.button(T.toDefault, row("x.share")));
    expect(input("x.share")?.value).toBe("0.25");
    expect(row("x.share").classList.contains("changed")).toBe(true);
    expect(page.buttons(row("x.share"))).toEqual([T.undo]);

    page.type(input("retention.dm_days"), "7");
    page.click(page.button(T.undo, row("retention.dm_days")));
    expect(input("retention.dm_days")?.value).toBe("3");
    expect(row("retention.dm_days").classList.contains("changed")).toBe(false);

    server.answer("PATCH", CONFIG, 200, { v: 1, values: VALUES });
    page.click(saveButton());
    expect(await called(server, "PATCH", CONFIG)).toEqual({ v: 1, values: { "x.share": 0.25 } });
  });

  it("drops every edit at once", async () => {
    show(new FakeServer());
    await loaded();
    page.type(input("retention.dm_days"), "7");
    page.type(input("relay.max_file_mib"), "abc");

    page.click(page.button(T.discard));

    expect(root.querySelectorAll("li.changed, [role=alert]")).toHaveLength(0);
    expect(input("relay.max_file_mib")?.value).toBe("200");
    expect(saveButton()?.disabled).toBe(true);
  });

  it("keeps the edits when the module refuses them, as it changed none", async () => {
    const server = new FakeServer();
    show(server);
    await loaded();
    page.type(input("retention.dm_days"), "7");
    server.answer("PATCH", CONFIG, 400, { errcode: "M_INVALID_PARAM", error: "retention.dm_days" });

    page.click(saveButton());

    await page.shows(T.refused);
    expect(row("retention.dm_days").classList.contains("changed")).toBe(true);
    expect(input("retention.dm_days")?.value).toBe("7");
    expect(root.textContent).not.toContain(T.saved);
  });

  it("reads the values again, without the edits", async () => {
    const server = new FakeServer();
    show(server);
    await loaded();
    page.type(input("retention.dm_days"), "7");

    page.click(page.button("刷新"));

    await vi.waitFor(() => expect(server.callsTo("GET", CONFIG)).toHaveLength(2));
    await vi.waitFor(() => expect(input("retention.dm_days")?.value).toBe("3"));
  });

  it("can be read again after a failure", async () => {
    const server = new FakeServer();
    server.failNetwork("GET", CONFIG);
    render(<SettingsPage api={new AdminApi(server.fetch)} onSessionEnded={() => {}} />, root);
    await page.shows(NOTICES.network);

    server.answer("GET", CONFIG, 200, { v: 1, values: VALUES });
    page.click(page.button("刷新"));
    await loaded();
    expect(root.textContent).not.toContain(NOTICES.network);
  });

  it("leaves the page when the session ended", async () => {
    const server = new FakeServer();
    server.answer("GET", CONFIG, 401, { errcode: "USIR_ADMIN_SESSION_INVALID" });
    const ended = vi.fn();
    render(<SettingsPage api={new AdminApi(server.fetch)} onSessionEnded={ended} />, root);

    await vi.waitFor(() => expect(ended).toHaveBeenCalledOnce());
  });
});

describe("the self-hosted server's pages", () => {
  it("show the retention periods in their own order, as far as this server has them", async () => {
    show(new FakeServer(), RetentionPage);
    await loaded();

    expect(keys()).toEqual([
      "retention.dm_days",
      "community.retention_max_days",
      "community.dissolved_days",
    ]);
    expect(root.querySelectorAll("section.tunables h3")).toHaveLength(0);
    expect(root.textContent).toContain(T.retentionIntro);
  });

  it("show the storage limits", async () => {
    show(new FakeServer(), StoragePage);
    await loaded();

    expect(keys()).toEqual(["media.account_bytes", "relay.max_file_mib"]);
    expect(root.textContent).toContain(T.storageIntro);
  });

  it("say so when this server has none of them", async () => {
    show(new FakeServer(), StoragePage, { "x.mode": VALUES["x.mode"] as Tunable });

    await page.shows(T.missing);
    expect(keys()).toEqual([]);
  });
});
