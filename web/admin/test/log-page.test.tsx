// SPDX-License-Identifier: AGPL-3.0-only
// The governance log against a stand-in admin API: who did what and when, in words, by
// kind, by what it was done to and page by page, and that every action the contract names has
// its words.

import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { render } from "preact";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { AdminApi } from "../src/api.ts";
import type { Action } from "../src/governance.ts";
import { LogPage } from "../src/log-page.tsx";
import {
  ACTION_KINDS,
  ACTION_LABELS,
  COMMON_TEXT as C,
  formatTime,
  LOG_TEXT as L,
  NOTICES,
  reasonLabel,
  SUBJECT_TEXT as S,
  TOLD_TEXT,
} from "../src/strings.ts";
import { dom } from "./dom.ts";
import { FakeServer } from "./fake.ts";

const LOG = "/_usir/admin/v1/actions";
const TS = 1_765_000_000_000;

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

let made = 0;
function entry(action: string, target: string, fields: Partial<Action> = {}): Action {
  made += 1;
  return { action_id: `a${made}`, ts: TS, actor: "ak", action, target, ...fields };
}

/** Where the page led: the page, what it is about, and what this one is about afterwards. */
const went = vi.fn();

function show(server: FakeServer, items: Action[], next?: string, onSessionEnded = () => {}) {
  server.answer("GET", LOG, 200, { v: 1, items, ...(next ? { next_cursor: next } : {}) });
  open(server, { onSessionEnded });
}

function open(
  server: FakeServer,
  { about, onSessionEnded = () => {} }: { about?: string; onSessionEnded?: () => void } = {},
) {
  const props = { about, onNavigate: went, onSessionEnded };
  render(<LogPage api={new AdminApi(server.fetch)} {...props} />, root);
}

const texts = () => page.entries().map((item) => [...item.children].map((c) => c.textContent));

const choose = (kind: string) => page.choose(root.querySelector("select"), kind);
const notice = () => root.querySelector(".notice")?.textContent ?? null;

describe("the governance log page", () => {
  it("says who did what, when, to what and with which note", async () => {
    show(new FakeServer(), [
      entry("server.block", "spam.example", { note: "发广告" }),
      entry("account.unsuspend", "@li:hs1.usir.test", { actor: "night-shift" }),
    ]);
    await vi.waitFor(() => expect(page.entries()).toHaveLength(2));
    expect(texts()).toEqual([
      ["屏蔽服务器", L.when(formatTime(TS), "ak"), "spam.example", C.note("发广告")],
      ["恢复账号", L.when(formatTime(TS), "night-shift"), "@li:hs1.usir.test", S.look],
    ]);
  });

  it("leads to what an action was done to, where a page shows it", async () => {
    const report = `r_${"a".repeat(22)}`;
    const done: [action: string, target: string, leads?: string][] = [
      ["account.suspend", "@li:hs1.usir.test", "accounts"],
      ["report.resolve", report, "reports"],
      ["community.block", `!${"s".repeat(43)}`, "communities"],
      ["media.quarantine", "mxc://hs1.usir.test/Abc", "media"],
      // What came from that login, in the directory's own log.
      ["directory.session", "c2Vzc2lvbi1vZi10aGUtYm", "directory/log"],
      // The list has them all: servers by their names, and settings.
      ["server.block", "spam.example"],
      ["config.set", "retention.dm_days"],
      ["session.start", "0f1e2d3c4b5a6978"],
      ["session.end_all", "2"],
    ];
    show(
      new FakeServer(),
      done.map(([action, target]) => entry(action, target)),
    );
    await vi.waitFor(() => expect(page.entries()).toHaveLength(done.length));
    for (const [n, [, target, leads]] of done.entries()) {
      const item = page.entries()[n];
      expect(page.buttons(item)).toEqual(leads === undefined ? [] : [S.look]);
      if (leads !== undefined) {
        page.click(page.button(S.look, item));
        expect(went).toHaveBeenLastCalledWith(leads, target, undefined);
      }
    }
  });

  it("shows what was done to one account or community, and then all again", async () => {
    const server = new FakeServer();
    const li = "@li:hs1.usir.test";
    const suspend = entry("account.suspend", li);
    server.answer("GET", `${LOG}?target=%40li%3Ahs1.usir.test`, 200, {
      v: 1,
      items: [suspend],
      next_cursor: "c1",
    });
    server.answer("GET", `${LOG}?target=%40li%3Ahs1.usir.test&cursor=c1`, 200, {
      v: 1,
      items: [entry("account.unsuspend", li)],
    });
    server.answer("GET", `${LOG}?kind=server&target=%40li%3Ahs1.usir.test`, 200, {
      v: 1,
      items: [],
    });
    server.answer("GET", LOG, 200, { v: 1, items: [entry("server.block", "spam.example")] });
    open(server, { about: li });
    await vi.waitFor(() => expect(page.entries()).toHaveLength(1));
    expect(root.textContent).toContain(L.onlyTarget(li));
    // Back from there, the list is of the same account.
    page.click(page.button(S.look));
    expect(went).toHaveBeenLastCalledWith("accounts", li, li);
    page.click(page.button(C.more));
    await vi.waitFor(() => expect(page.entries()).toHaveLength(2));

    choose("server");
    await vi.waitFor(() => expect(root.textContent).toContain(C.empty));
    choose("");
    page.click(page.button(C.showAll));
    await vi.waitFor(() => expect(texts()[0]?.[0]).toBe("屏蔽服务器"));
    expect(root.textContent).not.toContain(L.onlyTarget(li));
  });

  it("explains targets that say little by themselves, and new values", async () => {
    show(new FakeServer(), [
      entry("config.set", "retention.dm_days", { note: "14" }),
      entry("config.set", "auth.something_new", { note: "true" }),
      entry("invite.revoke", "7K3M"),
      entry("directory.session", "c2Vzc2lvbg"),
      entry("session.start", "0f1e2d3c4b5a6978"),
      entry("session.end", "0f1e2d3c4b5a6978"),
      entry("session.end_all", "2"),
      entry("session.end_all", "0"),
    ]);
    await vi.waitFor(() => expect(page.entries()).toHaveLength(8));
    expect(texts().map((parts) => parts.slice(2))).toEqual([
      ["私聊消息在这台服务器上保存多少天（retention.dm_days）", L.newValue("14")],
      ["auth.something_new", L.newValue("true")],
      [L.invite("7K3M")],
      [L.directorySession("c2Vzc2lvbg"), S.look],
      ["登录编号 0f1e2d3c4b5a6978"],
      ["登录编号 0f1e2d3c4b5a6978"],
      ["另外 2 个登录"],
      ["没有别人登录着"],
    ]);
  });

  it("shows what was told about an account, a community or a message", async () => {
    const li = "@li:hs1.usir.test";
    const space = `!${"s".repeat(43)}`;
    const report = `r_${"a".repeat(22)}`;
    const told = (action: string, subject: string, note: object) =>
      entry(action, subject, { note: JSON.stringify(note) });
    const message = "<b>发广告</b>\n申诉请写信来";
    show(new FakeServer(), [
      told("account.tell", li, { reason: "spam", message }),
      told("account.tell", li, { reason: "a_new_one" }),
      told("account.tell", li, {}),
      told("community.tell", space, { reason: "scam", message }),
      told("community.tell", space, {}),
      told("report.tell_sender", report, { reason: "hate", message }),
      told("report.tell_sender", report, {}),
    ]);
    await vi.waitFor(() => expect(page.entries()).toHaveLength(7));
    const { account, community, message: about } = TOLD_TEXT;
    expect(texts().map((parts) => parts.slice(2))).toEqual([
      [li, account.why(reasonLabel("spam")), account.words(message), S.look],
      [li, account.why(reasonLabel("other")), S.look],
      [li, account.nothing, S.look],
      [space, community.why(reasonLabel("scam")), community.words(message), S.look],
      [space, community.nothing, S.look],
      [report, about.why(reasonLabel("hate")), about.words(message), S.look],
      [report, about.nothing, S.look],
    ]);
    expect(root.querySelector("b")).toBeNull();
  });

  it("shows an action it does not know by its name, and notes as text only", async () => {
    show(new FakeServer(), [entry("thing.done", "<b>x</b>", { note: "<img src=x>" })]);
    await vi.waitFor(() => expect(page.entries()).toHaveLength(1));
    expect(texts()[0]?.[0]).toBe("thing.done");
    expect(root.querySelector("b, img")).toBeNull();
    expect(root.textContent).toContain("<img src=x>");
  });

  it("reads one kind of action, and the next pages of that kind", async () => {
    const server = new FakeServer();
    show(server, [entry("server.block", "spam.example")]);
    await vi.waitFor(() => expect(page.entries()).toHaveLength(1));
    const first = entry("account.suspend", "@a:hs1.usir.test");
    server.answer("GET", `${LOG}?kind=account`, 200, { v: 1, items: [first], next_cursor: "c 1" });
    const second = entry("account.note", "@a:hs1.usir.test");
    server.answer("GET", `${LOG}?kind=account&cursor=c+1`, 200, { v: 1, items: [second] });
    choose("account");
    await vi.waitFor(() => expect(texts()[0]?.[0]).toBe("暂停账号"));
    page.click(page.button(C.more));
    await vi.waitFor(() => expect(page.entries()).toHaveLength(2));
    expect(texts()[1]?.[0]).toBe("改暂停的账号的备注");
    expect(page.buttons()).not.toContain(C.more);
  });

  it("leaves out a page that arrives after the filter has changed", async () => {
    const server = new FakeServer();
    let arrive: () => void = () => {};
    const late = new Promise<void>((done) => {
      arrive = done;
    });
    const api = new AdminApi(async (url, init) => {
      if (url === `${LOG}?cursor=c1`) {
        await late;
      }
      return server.fetch(url, init);
    });
    const block = entry("server.block", "spam.example");
    server.answer("GET", LOG, 200, { v: 1, items: [block], next_cursor: "c1" });
    server.answer("GET", `${LOG}?cursor=c1`, 200, {
      v: 1,
      items: [entry("server.unblock", "spam.example")],
      next_cursor: "c2",
    });
    server.answer("GET", `${LOG}?kind=media`, 200, {
      v: 1,
      items: [entry("media.delete", "mxc://hs1.usir.test/x")],
    });
    render(<LogPage api={api} onNavigate={went} onSessionEnded={() => {}} />, root);
    await vi.waitFor(() => expect(page.entries()).toHaveLength(1));
    page.click(page.button(C.more));
    choose("media");
    await vi.waitFor(() => expect(texts()[0]?.[0]).toBe("删除文件"));
    arrive();
    await vi.waitFor(() => expect(server.callsTo("GET", `${LOG}?cursor=c1`)).toHaveLength(1));
    await new Promise((done) => setTimeout(done, 0));
    expect(texts().map((parts) => parts[0])).toEqual(["删除文件"]);
    expect(page.buttons()).not.toContain(C.more);
  });

  it("keeps what it has when the next page cannot be read, and can try again", async () => {
    const server = new FakeServer();
    show(server, [entry("server.block", "spam.example")], "c1");
    await vi.waitFor(() => expect(page.entries()).toHaveLength(1));
    server.failNetwork("GET", `${LOG}?cursor=c1`);
    page.click(page.button(C.more));
    await vi.waitFor(() => expect(notice()).toBe(NOTICES.network));
    expect(page.entries()).toHaveLength(1);
    server.answer("GET", `${LOG}?cursor=c1`, 200, {
      v: 1,
      items: [entry("server.unblock", "spam.example")],
    });
    page.click(page.button(C.more));
    await vi.waitFor(() => expect(page.entries()).toHaveLength(2));
    expect(notice()).toBeNull();
  });

  it("says that the log is empty, and leaves when the session has ended", async () => {
    show(new FakeServer(), []);
    await vi.waitFor(() => expect(root.textContent).toContain(C.empty));
    render(null, root);
    const server = new FakeServer();
    const ended = vi.fn();
    show(server, [], undefined, ended);
    server.answer("GET", LOG, 401, { errcode: "USIR_ADMIN_SESSION_INVALID" });
    await vi.waitFor(() => expect(root.textContent).toContain(C.empty));
    page.click(page.button(C.reload));
    await vi.waitFor(() => expect(ended).toHaveBeenCalledOnce());
  });

  it("has words for every action the contract names, and a filter for its kind", () => {
    const contract = readFileSync(
      resolve(import.meta.dirname, "../../../contracts/http/admin-governance.yaml"),
      "utf8",
    );
    const named = [...contract.matchAll(/^ {12}- ([a-z]+\.[a-z_]+)$/gm)].map((m) => m[1] ?? "");
    expect(named.length).toBeGreaterThanOrEqual(25);
    expect(Object.keys(ACTION_LABELS).sort()).toEqual([...named].sort());
    const kinds = new Set(named.map((name) => name.split(".")[0]));
    expect(new Set(Object.keys(ACTION_KINDS))).toEqual(kinds);
  });
});
