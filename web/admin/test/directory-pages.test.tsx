// SPDX-License-Identifier: AGPL-3.0-only
// The directory's pages against a stand-in directory: what they show, what they send.
import { render } from "preact";
import { act } from "preact/test-utils";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { AdminApi } from "../src/api.ts";
import { DirectoryApi, type DirectoryReport, type ListingEntry } from "../src/directory.ts";
import { DirectoryPage, validCategories } from "../src/directory-pages.tsx";
import type { EvidenceItem } from "../src/evidence.tsx";
import type { DirectoryPath } from "../src/routes.ts";
import {
  DIRECTORY_TEXT as D,
  EVIDENCE_LABELS,
  FILE_TEXT as F,
  failureLabel,
  reasonLabel,
  STATUS_LABELS,
} from "../src/strings.ts";
import { FakeServer } from "./fake.ts";

const ASSERTION = "/_usir/admin/v1/directory_assertion";
const DIRECTORY = "https://directory.usir.test";
const A = `${DIRECTORY}/admin/v1`;
const SPACE = `!${"a".repeat(43)}`;
const OTHER = `!${"b".repeat(43)}`;
const LISTING = `${A}/listings/hs1.usir.test/${SPACE}`;

let root: HTMLElement;
/** Servers whose test sets the answer to POST directory_assertion itself. */
const signsNothing = new WeakSet<FakeServer>();

beforeEach(() => {
  root = document.createElement("div");
  document.body.append(root);
});

afterEach(() => {
  render(null, root);
  root.remove();
});

function show(page: DirectoryPath, server: FakeServer, onSessionEnded: () => void = () => {}) {
  if (server.callsTo("POST", ASSERTION).length === 0 && !signsNothing.has(server)) {
    server.answer("POST", ASSERTION, 200, {
      v: 1,
      assertion: "tok",
      expires_ts: Date.now() + 5 * 60_000,
      directory_url: DIRECTORY,
    });
  }
  const api = new AdminApi(server.fetch);
  render(
    <DirectoryPage
      page={page}
      directory={new DirectoryApi(api, server.fetch)}
      api={api}
      onSessionEnded={onSessionEnded}
    />,
    root,
  );
}

function entry(overrides: Partial<ListingEntry> = {}): ListingEntry {
  const spaceId = overrides.space_id ?? SPACE;
  return {
    server_name: "hs1.usir.test",
    space_id: spaceId,
    status: "listed",
    submitted_ts: 1_765_000_000_000,
    status_ts: 1_765_000_100_000,
    card: {
      server_name: "hs1.usir.test",
      space_id: spaceId,
      name: "夜跑团",
      description: "每周三晚上一起跑步",
      category: "sports",
      tags: ["跑步"],
      lang: "zh-Hans",
      join_mode: "open",
      member_count: 12,
      updated_ts: 1_765_000_000_000,
    },
    ...overrides,
  };
}

async function shows(text: string): Promise<void> {
  await vi.waitFor(() => expect(root.textContent).toContain(text));
}

function button(text: string, within: ParentNode = root): HTMLButtonElement {
  const found = [...within.querySelectorAll("button")].find((b) => b.textContent === text);
  if (found === undefined) {
    throw new Error(`no button ${text}`);
  }
  return found;
}

function buttons(within: ParentNode = root): string[] {
  return [...within.querySelectorAll("button")].map((b) => b.textContent ?? "");
}

/** Clicks and lets the page render, as it has before a person's next click. */
function click(element: HTMLElement | null | undefined): void {
  act(() => {
    element?.click();
  });
}

/** Types into a field and lets the page render, as it has long before a person clicks. */
function type(field: Element | null | undefined, value: string): void {
  const input = field as HTMLInputElement | HTMLTextAreaElement;
  act(() => {
    input.value = value;
    input.dispatchEvent(new Event("input", { bubbles: true }));
  });
}

function choose(value: string): void {
  const select = root.querySelector("select") as HTMLSelectElement;
  act(() => {
    select.value = value;
    select.dispatchEvent(new Event("change", { bubbles: true }));
  });
}

/** Submits the open note form with this note. */
async function note(text: string): Promise<void> {
  await vi.waitFor(() => expect(root.querySelector("form.note-form textarea")).not.toBeNull());
  type(root.querySelector("form.note-form textarea"), text);
  click(root.querySelector<HTMLButtonElement>("form.note-form button[type=submit]"));
}

async function called(server: FakeServer, method: string, url: string, times = 1) {
  await vi.waitFor(() => expect(server.callsTo(method, url)).toHaveLength(times));
  return server.callsTo(method, url).at(-1)?.body;
}

describe("the communities the directory knows", () => {
  it("are listed with their state, a page at a time", async () => {
    const server = new FakeServer();
    server.answer("GET", `${A}/listings`, 200, { v: 1, items: [entry()], next_cursor: "c2" });
    server.answer("GET", `${A}/listings?cursor=c2`, 200, {
      v: 1,
      items: [entry({ space_id: OTHER, status: "unreachable", last_error: "timeout" })],
    });
    show("directory", server);

    await shows("夜跑团");
    expect(root.textContent).toContain("hs1.usir.test");
    expect(root.textContent).toContain(STATUS_LABELS.listed);
    expect(root.textContent).toContain(D.members(12));
    click(button(D.more));
    await shows(D.lastError("timeout"));
    expect(root.querySelectorAll("article")).toHaveLength(2);
    expect(buttons()).not.toContain(D.more);
  });

  it("are filtered by state", async () => {
    const server = new FakeServer();
    server.answer("GET", `${A}/listings`, 200, { v: 1, items: [] });
    server.answer("GET", `${A}/listings?status=removed`, 200, { v: 1, items: [] });
    show("directory", server);
    await shows(D.empty);

    choose("removed");
    await called(server, "GET", `${A}/listings?status=removed`);
  });

  it("are taken down with a note and restored", async () => {
    const server = new FakeServer();
    server.answer("GET", `${A}/listings`, 200, { v: 1, items: [entry()] });
    server.queue(
      "PATCH",
      LISTING,
      { status: 200, body: entry({ status: "removed", note: "广告" }) },
      { status: 200, body: entry({ status: "pending", note: "广告" }) },
    );
    show("directory", server);
    await shows("夜跑团");
    expect(buttons()).toEqual([D.reload, D.remove, D.editNote]);

    click(button(D.remove));
    await note("  广告  ");
    expect(await called(server, "PATCH", LISTING)).toEqual({ v: 1, listed: false, note: "广告" });
    await shows(STATUS_LABELS.removed);
    expect(root.textContent).toContain(D.note("广告"));

    click(button(D.restore));
    await note("");
    expect(await called(server, "PATCH", LISTING, 2)).toEqual({ v: 1, listed: true });
    await shows(STATUS_LABELS.pending);
  });

  it("change only the note, without changing the state", async () => {
    const server = new FakeServer();
    const removedPath = `${A}/listings/hs1.usir.test/${OTHER}`;
    server.answer("GET", `${A}/listings`, 200, {
      v: 1,
      items: [entry(), entry({ space_id: OTHER, status: "removed", note: "旧的" })],
    });
    server.answer("PATCH", LISTING, 200, entry({ note: "新的" }));
    server.answer("PATCH", removedPath, 200, entry({ space_id: OTHER, status: "removed" }));
    show("directory", server);
    await shows("旧的");
    const [listed, removed] = [...root.querySelectorAll("article")];

    click(button(D.editNote, listed));
    await note("新的");
    expect(await called(server, "PATCH", LISTING)).toEqual({ v: 1, listed: true, note: "新的" });

    click(button(D.editNote, removed));
    await vi.waitFor(() =>
      expect(removed?.querySelector<HTMLTextAreaElement>("textarea")?.value).toBe("旧的"),
    );
    await note("");
    // A removed community stays removed; an empty note clears the old one.
    expect(await called(server, "PATCH", removedPath)).toEqual({ v: 1, listed: false, note: "" });
  });

  it("of a refused server cannot be changed here", async () => {
    const server = new FakeServer();
    server.answer("GET", `${A}/listings`, 200, {
      v: 1,
      items: [entry({ status: "rejected_server" })],
    });
    show("directory", server);
    await shows(D.rejectedHint);
    expect(buttons(root.querySelector("article") as Element)).toEqual([]);
  });

  it("wait for review in their own queue, and are approved there", async () => {
    const server = new FakeServer();
    server.answer("GET", `${A}/review_queue`, 200, {
      v: 1,
      items: [entry({ status: "review", review_reason: "博彩" })],
    });
    server.answer("PATCH", LISTING, 200, entry({ approved: true }));
    show("directory/review", server);
    await shows(D.reviewReason("博彩"));
    // A note on an entry under review would approve it, so there is no note alone.
    expect(buttons()).toEqual([D.approve, D.remove]);

    click(button(D.approve));
    await note("");
    expect(await called(server, "PATCH", LISTING)).toEqual({ v: 1, listed: true });
    await shows(D.approved);
  });

  it("show the directory's text as text", async () => {
    const server = new FakeServer();
    const name = '<img src=x onerror="alert(1)">';
    const base = entry();
    server.answer("GET", `${A}/listings`, 200, {
      v: 1,
      items: [{ ...base, card: { ...base.card, name, description: "<b>粗</b>" } }],
    });
    show("directory", server);
    await shows(name);
    expect(root.querySelector("img")).toBeNull();
    expect(root.querySelector("b")).toBeNull();
  });

  it("show what a name, a tag or a description hides", async () => {
    const server = new FakeServer();
    const base = entry();
    const card = {
      ...base.card,
      name: "赌\u200B博",
      tags: ["\u202E游桌", "周末"],
      description: "快\u3164来",
    };
    server.answer("GET", `${A}/listings`, 200, { v: 1, items: [{ ...base, card }] });
    show("directory", server);
    await shows("赌[U+200B]博");
    expect(root.querySelector("article .meta")?.textContent).toContain(" · [U+202E]游桌、周末 · ");
    expect(root.querySelector("article .description")?.textContent).toBe("快[U+3164]来");
  });
});

function report(overrides: Partial<DirectoryReport> = {}): DirectoryReport {
  return {
    id: "dr_AAAAAAAAAAAAAAAAAAAAAA",
    from_server: "hs1.usir.test",
    received_ts: 1_765_000_200_000,
    state: "open",
    listing: entry(),
    report: {
      report_id: "r_xxxxxxxxxxxxxxxxxxxxxx",
      from_server: "hs1.usir.test",
      created_ts: 1_765_000_150_000,
      target: { kind: "community", community: { server_name: "hs1.usir.test", space_id: SPACE } },
      reason: "scam",
      comment: "骗钱",
      evidence: [
        {
          type: "room",
          status: "verified",
          verified_by: "directory.usir.test", // hs1 may write anyone here
          event_id: "$e1",
          sender: "@bob:hs1.usir.test",
          content: { msgtype: "m.text", body: "先转账再入群" },
        },
        { type: "megolm", status: "failed", failure: "bad_mac", event_id: "$e2" },
      ],
    },
    ...overrides,
  };
}

describe("the directory's reports", () => {
  const REPORT = `${A}/reports/dr_AAAAAAAAAAAAAAAAAAAAAA`;

  it("show what was reported and the checked evidence, and are resolved and reopened", async () => {
    const server = new FakeServer();
    server.answer("GET", `${A}/reports?state=open`, 200, { v: 1, items: [report()] });
    const { listing: _listing, ...withoutListing } = report();
    server.queue(
      "PUT",
      REPORT,
      { status: 200, body: { ...withoutListing, state: "resolved", note: "已下架" } },
      { status: 200, body: { ...withoutListing, state: "open", note: "已下架" } },
    );
    show("directory/reports", server);

    await shows(reasonLabel("scam"));
    expect(root.textContent).toContain(D.comment("骗钱"));
    expect(root.textContent).toContain("先转账再入群");
    // The directory cannot check any of it, so all of it is the word of the server.
    const { verified, failed } = EVIDENCE_LABELS;
    for (const result of [verified, `${failed}：${failureLabel("bad_mac")}`]) {
      expect(root.textContent).toContain(
        `${D.said("hs1.usir.test", result)}（${D.directoryCannotCheck}）`,
      );
    }
    expect(root.querySelector(".evidence strong")).toBeNull();
    expect(root.textContent).not.toContain("directory.usir.test");
    expect(root.textContent).toContain("夜跑团");
    expect(root.textContent).not.toContain("r_xxxxxxxxxxxxxxxxxxxxxx");

    click(button(D.resolve));
    await note("已下架");
    expect(await called(server, "PUT", REPORT)).toEqual({
      v: 1,
      state: "resolved",
      note: "已下架",
    });
    await shows(D.note("已下架"));
    // The answer had no entry: the one from the list stays.
    expect(root.textContent).toContain("夜跑团");

    click(button(D.reopen));
    await note("");
    expect(await called(server, "PUT", REPORT, 2)).toEqual({ v: 1, state: "open" });
    await vi.waitFor(() => expect(buttons()).toContain(D.resolve));
  });

  it("let the operator look at a file in the message: this server gets it, not the directory", async () => {
    const server = new FakeServer();
    const reported = report();
    const content = { msgtype: "m.image", body: "cat.jpg", url: "mxc://hs2.usir.test/Picture" };
    const evidence = [{ ...reported.report.evidence[0], content }] as EvidenceItem[];
    const item = { ...reported, report: { ...reported.report, evidence } };
    server.answer("GET", `${A}/reports?state=open`, 200, { v: 1, items: [item] });
    const view = "/_usir/admin/v1/media/hs2.usir.test/Picture/view";
    server.answer("POST", view, 401, { errcode: "M_MISSING_TOKEN" });
    const ended = vi.fn();
    show("directory/reports", server, ended);
    await shows(F.inMessage(1));
    click(button(F.show));
    expect(await called(server, "POST", view)).toEqual({ v: 1 });
    await vi.waitFor(() => expect(ended).toHaveBeenCalledTimes(1));
  });

  it("can be read once resolved", async () => {
    const server = new FakeServer();
    server.answer("GET", `${A}/reports?state=open`, 200, { v: 1, items: [] });
    server.answer("GET", `${A}/reports?state=resolved`, 200, {
      v: 1,
      items: [report({ state: "resolved" })],
    });
    show("directory/reports", server);
    await shows(D.empty);
    choose("resolved");
    await shows(D.reopen);
  });

  it("let the operator take the community down from the report", async () => {
    const server = new FakeServer();
    server.answer("GET", `${A}/reports?state=open`, 200, { v: 1, items: [report()] });
    server.answer("PATCH", LISTING, 200, entry({ status: "removed", note: "诈骗" }));
    show("directory/reports", server);
    await shows(reasonLabel("scam"));

    click(button(D.removeCommunity));
    await note("诈骗");
    expect(await called(server, "PATCH", LISTING)).toEqual({ v: 1, listed: false, note: "诈骗" });
    await shows(STATUS_LABELS.removed);
    expect(buttons()).not.toContain(D.removeCommunity);
  });
});

describe("refused servers and keywords", () => {
  it("are added and removed, the whole list each time", async () => {
    const server = new FakeServer();
    const LIST = `${A}/rejected_servers`;
    server.answer("GET", LIST, 200, { v: 1, items: ["bad.example"] });
    server.queue(
      "PUT",
      LIST,
      { status: 200, body: { v: 1, items: ["*.spam.example", "bad.example"] } },
      { status: 200, body: { v: 1, items: ["*.spam.example"] } },
    );
    show("directory/servers", server);
    await shows("bad.example");
    expect(root.textContent).toContain(D.serverHint);
    const field = () => root.querySelector("form.add input");

    for (const none of ["not a server!", "spam.example:8448"]) {
      type(field(), none);
      click(button(D.add));
      await shows(D.badServer);
    }
    type(field(), "Bad.Example");
    click(button(D.add));
    await shows(D.duplicate);
    expect(server.callsTo("PUT", LIST)).toHaveLength(0);

    type(field(), " *.Spam.Example ");
    click(button(D.add));
    expect(await called(server, "PUT", LIST)).toEqual({
      v: 1,
      items: ["bad.example", "*.spam.example"],
    });
    await shows(D.saved);
    expect(root.querySelector("[role=alert]")).toBeNull();

    const row = [...root.querySelectorAll("ul.items li")].find((li) =>
      li.textContent?.startsWith("bad.example"),
    );
    click(button(D.delete, row as Element));
    expect(await called(server, "PUT", LIST, 2)).toEqual({ v: 1, items: ["*.spam.example"] });
  });

  it("include keywords, kept the same way", async () => {
    const server = new FakeServer();
    const LIST = `${A}/keywords`;
    server.answer("GET", LIST, 200, { v: 1, items: [] });
    server.queue(
      "PUT",
      LIST,
      { status: 200, body: { v: 1, items: ["博彩"] } },
      { status: 200, body: { v: 1, items: ["博彩", "Casino"] } },
    );
    show("directory/keywords", server);
    await shows(D.empty);

    expect(root.textContent).not.toContain(D.serverHint);
    type(root.querySelector("form.add input"), "   ");
    click(button(D.add));
    await shows(D.badKeyword);
    type(root.querySelector("form.add input"), "  博彩 ");
    click(button(D.add));
    expect(await called(server, "PUT", LIST)).toEqual({ v: 1, items: ["博彩"] });
    await shows("博彩");

    type(root.querySelector("form.add input"), "Casino");
    click(button(D.add));
    expect(await called(server, "PUT", LIST, 2)).toEqual({ v: 1, items: ["博彩", "Casino"] });
    await shows("Casino");
  });
});

describe("categories", () => {
  const LIST = `${A}/categories`;
  const games = { key: "games", names: { "zh-Hans": "游戏", en: "Games", ja: "ゲーム" } };
  const music = { key: "music", names: { "zh-Hans": "音乐", en: "Music" } };

  it("are edited, added and removed, and saved as a whole", async () => {
    const server = new FakeServer();
    server.answer("GET", LIST, 200, { v: 1, version: 4, categories: [games, music] });
    const saved = [
      { key: "games", names: { "zh-Hans": "电子游戏", en: "Games", ja: "ゲーム" } },
      { key: "pets", names: { "zh-Hans": "宠物", en: "Pets" } },
    ];
    server.answer("PUT", LIST, 200, { v: 1, version: 5, categories: saved });
    show("directory/categories", server);
    await shows(D.categoriesVersion(4));

    type(root.querySelectorAll(`input[aria-label="${D.categoryZh}"]`)[0], " 电子游戏 ");
    click(button(D.delete, root.querySelectorAll("tbody tr")[1] as Element));
    click(button(D.add));
    await vi.waitFor(() => expect(root.querySelectorAll("tbody tr")).toHaveLength(2));
    const added = root.querySelectorAll("tbody tr")[1] as Element;
    type(added.querySelector(`input[aria-label="${D.categoryKey}"]`), "pets");
    type(added.querySelector(`input[aria-label="${D.categoryZh}"]`), "宠物");
    type(added.querySelector(`input[aria-label="${D.categoryEn}"]`), "Pets");
    click(button(D.save));

    expect(await called(server, "PUT", LIST)).toEqual({ v: 1, version: 4, categories: saved });
    await shows(D.categoriesVersion(5));
    expect(root.textContent).toContain(D.saved);
  });

  it("are checked the way the directory checks them before anything is sent", async () => {
    const server = new FakeServer();
    server.answer("GET", LIST, 200, { v: 1, version: 4, categories: [games] });
    show("directory/categories", server);
    await shows(D.categoriesVersion(4));

    click(button(D.add));
    await vi.waitFor(() => expect(root.querySelectorAll("tbody tr")).toHaveLength(2));
    const added = root.querySelectorAll("tbody tr")[1] as Element;
    type(added.querySelector(`input[aria-label="${D.categoryKey}"]`), "Bad Key");
    type(added.querySelector(`input[aria-label="${D.categoryZh}"]`), "坏");
    type(added.querySelector(`input[aria-label="${D.categoryEn}"]`), "Bad");
    click(button(D.save));
    await shows(D.badCategory);
    expect(server.callsTo("PUT", LIST)).toHaveLength(0);
  });

  it("follow the directory's rules", () => {
    const ok = { key: "games", names: { "zh-Hans": "游戏", en: "Games" } };
    expect(validCategories([ok])).toBe(true);
    expect(validCategories([])).toBe(false);
    expect(validCategories([ok, ok])).toBe(false);
    expect(validCategories([{ ...ok, key: "9games" }])).toBe(false);
    expect(validCategories([{ ...ok, names: { "zh-Hans": "游戏", en: "" } }])).toBe(false);
    expect(validCategories([{ ...ok, names: { "zh-Hans": "游戏" } }])).toBe(false);
    expect(validCategories([{ ...ok, names: { ...ok.names, en: "x".repeat(65) } }])).toBe(false);
    const many = Array.from({ length: 201 }, (_, i) => ({ ...ok, key: `k${i}` }));
    expect(validCategories(many)).toBe(false);
    expect(validCategories(many.slice(0, 200))).toBe(true);
  });
});

describe("failures", () => {
  it("say when the directory does not trust this server", async () => {
    const server = new FakeServer();
    server.answer("GET", `${A}/listings`, 401, { errcode: "USIR_DIRECTORY_ASSERTION_INVALID" });
    show("directory", server);
    await shows(D.refused);
    // A new assertion was asked for once before giving up.
    expect(server.callsTo("POST", ASSERTION)).toHaveLength(2);
  });

  it("say when the directory cannot be reached", async () => {
    const server = new FakeServer();
    server.failNetwork("GET", `${A}/keywords`);
    show("directory/keywords", server);
    await shows(D.unreachable);
  });

  it("say when another operator got there first", async () => {
    const server = new FakeServer();
    server.answer("GET", `${A}/listings`, 200, { v: 1, items: [entry()] });
    server.answer("PATCH", LISTING, 404, { errcode: "USIR_DIRECTORY_NOT_LISTED" });
    show("directory", server);
    await shows("夜跑团");
    click(button(D.remove));
    await note("x");
    await shows(D.notKnown);
  });

  it("leave the page when the backend session has ended", async () => {
    const server = new FakeServer();
    const ended = vi.fn();
    signsNothing.add(server);
    server.answer("POST", ASSERTION, 401, { errcode: "USIR_ADMIN_SESSION_INVALID" });
    show("directory", server, ended);
    await vi.waitFor(() => expect(ended).toHaveBeenCalled());
    expect(root.querySelector("[role=alert]")).toBeNull();
  });
});
