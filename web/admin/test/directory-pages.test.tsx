// SPDX-License-Identifier: AGPL-3.0-only
// The directory's pages against a stand-in directory: what they show, what they send.
import { render } from "preact";
import { act } from "preact/test-utils";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { AdminApi } from "../src/api.ts";
import { DirectoryApi, type DirectoryReport, type ListingEntry } from "../src/directory.ts";
import { DirectoryPage, validCategories } from "../src/directory-pages.tsx";
import type { EvidenceItem } from "../src/evidence.tsx";
import type { Told } from "../src/governance.ts";
import type { DirectoryPath } from "../src/routes.ts";
import {
  ADVICE_TEXT,
  COMMON_TEXT,
  DIRECTORY_TEXT as D,
  EVIDENCE_LABELS,
  FILE_TEXT as F,
  failureLabel,
  formatTime,
  NOTICES,
  reasonLabel,
  STATUS_LABELS,
  TOLD_TEXT,
} from "../src/strings.ts";
import { FakeServer } from "./fake.ts";

const ASSERTION = "/_usir/admin/v1/directory_assertion";
const DIRECTORY = "https://directory.usir.test";
const A = `${DIRECTORY}/admin/v1`;
const SPACE = `!${"a".repeat(43)}`;
const OTHER = `!${"b".repeat(43)}`;
const LISTING = `${A}/listings/hs1.usir.test/${SPACE}`;
/** What the owner of a community that is taken down reads about it. */
const TOLD = { reason: "scam", message: "转卖别人的账号。\n申诉请写信到 ops@example.org" };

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

/** Where the page led: the page, what it is about, and what this one is about afterwards. */
const went = vi.fn<(to: string, about?: string, here?: string) => void>();

function show(
  page: DirectoryPath,
  server: FakeServer,
  onSessionEnded: () => void = () => {},
  about?: string,
) {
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
      about={about}
      onNavigate={went}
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

function choose(value: string, select = root.querySelector("select")): void {
  if (select === null) {
    throw new Error("nothing to choose from");
  }
  act(() => {
    select.value = value;
    select.dispatchEvent(new Event("change", { bubbles: true }));
  });
}

/** Submits the open note form with this note. */
async function note(text: string): Promise<void> {
  const field = "form.note-form textarea[name=note]";
  await vi.waitFor(() => expect(root.querySelector(field)).not.toBeNull());
  type(root.querySelector(field), text);
  click(root.querySelector<HTMLButtonElement>("form.note-form button[type=submit]"));
}

/** What the open form has for the owner: the rule and the words. */
const toldFields = () =>
  [
    root.querySelector("form.note-form select[name=reason]"),
    root.querySelector("form.note-form textarea[name=message]"),
  ] as [HTMLSelectElement | null, HTMLTextAreaElement | null];

/** Writes into the open form what the owner of the community reads about why it is off. */
async function tell({ reason, message }: Told): Promise<void> {
  await vi.waitFor(() => expect(toldFields()).not.toContain(null));
  const [rule, words] = toldFields();
  choose(reason ?? "", rule);
  type(words, message ?? "");
}

/** The lines on the page with what operators wrote, in order. */
const notes = () => [...root.querySelectorAll("article .note")].map((note) => note.textContent);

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
    // All of it, and nothing of what it does not have: a reason, an approval, a note.
    const since = D.since(formatTime(1_765_000_100_000));
    const submitted = D.submitted(formatTime(1_765_000_000_000));
    expect(root.querySelector("article")?.textContent).toBe(
      [
        "夜跑团",
        `hs1.usir.test ${SPACE}`,
        "每周三晚上一起跑步",
        `sports · 跑步 · zh-Hans · ${D.members(12)}`,
        `${STATUS_LABELS.listed} ${since} · ${submitted}`,
        D.remove + D.editNote + D.refuse("hs1.usir.test") + D.history,
      ].join(""),
    );
    click(button(D.more));
    await shows(D.lastError("timeout"));
    expect(root.querySelectorAll("article")).toHaveLength(2);
    expect(buttons()).not.toContain(D.more);
  });

  it("have no name and no note where there is none", async () => {
    const server = new FakeServer();
    const { card: _card, ...unknown } = entry({ status: "pending", note: "" });
    server.answer("GET", `${A}/listings`, 200, { v: 1, items: [unknown] });
    show("directory", server);
    await shows(SPACE);
    expect(root.querySelector("article h3")?.textContent).toBe(SPACE);
    expect(root.querySelectorAll("article p")).toHaveLength(3);
    expect(notes()).toEqual([]);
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
    const lead = [D.refuse("hs1.usir.test"), D.history];
    expect(buttons()).toEqual([D.find, D.reload, D.remove, D.editNote, ...lead]);

    click(button(D.remove));
    await note("  广告  ");
    expect(await called(server, "PATCH", LISTING)).toEqual({ v: 1, listed: false, note: "广告" });
    await shows(STATUS_LABELS.removed);
    expect(notes()).toEqual([D.note("广告")]);
    expect(root.textContent).toContain(TOLD_TEXT.listing.nothing);
    expect(root.textContent).not.toContain(D.notHeard);

    click(button(D.restore));
    await note("");
    expect(await called(server, "PATCH", LISTING, 2)).toEqual({ v: 1, listed: true });
    await shows(STATUS_LABELS.pending);
  });

  it("show what was decided about each, whichever answer comes first", async () => {
    const server = new FakeServer();
    const second = entry({ space_id: OTHER });
    server.answer("GET", `${A}/listings`, 200, { v: 1, items: [entry(), second] });
    const paths = [LISTING, `${A}/listings/hs1.usir.test/${OTHER}`] as const;
    const removed = { status: "removed" } as const;
    server.answer("PATCH", paths[0], 200, entry(removed));
    server.answer("PATCH", paths[1], 200, { ...second, ...removed });
    const answers = paths.map((path) => server.hold("PATCH", path));
    show("directory", server);
    await shows("夜跑团");
    const states = () =>
      [...root.querySelectorAll<HTMLElement>("article.entry")].map((a) => a.dataset.status);
    expect(states()).toEqual(["listed", "listed"]);
    for (const article of root.querySelectorAll("article.entry")) {
      click(button(D.remove, article));
      click(article.querySelector<HTMLButtonElement>("form.note-form button[type=submit]"));
    }
    await called(server, "PATCH", paths[0]);
    await called(server, "PATCH", paths[1]);

    answers[1]?.();
    await vi.waitFor(() => expect(states()).toEqual(["listed", "removed"]));
    answers[0]?.();
    await vi.waitFor(() => expect(states()).toEqual(["removed", "removed"]));
  });

  it("tell the owner why they were taken down, once their server asks", async () => {
    const server = new FakeServer();
    server.answer("GET", `${A}/listings`, 200, { v: 1, items: [entry()] });
    const off = entry({ status: "removed", note: "三个人举报", told: TOLD });
    server.queue(
      "PATCH",
      LISTING,
      { status: 503, body: { errcode: "M_UNKNOWN" } },
      { status: 200, body: off },
      { status: 200, body: entry({ status: "removed", told: { reason: "spam" } }) },
    );
    show("directory", server);
    await shows("夜跑团");

    click(button(D.remove));
    await tell({ ...TOLD, message: ` ${TOLD.message}\n` });
    expect(root.textContent).toContain(TOLD_TEXT.listing.hint);
    await note("三个人举报");
    const sent = { v: 1, listed: false, note: "三个人举报", told: TOLD };
    expect(await called(server, "PATCH", LISTING)).toEqual(sent);
    // What was typed is still there when it could not be stored.
    await vi.waitFor(() => expect(root.querySelector(".notice")).not.toBeNull());
    expect(toldFields().map((field) => field?.value.trim())).toEqual([TOLD.reason, TOLD.message]);
    click(root.querySelector<HTMLButtonElement>("form.note-form button[type=submit]"));
    expect(await called(server, "PATCH", LISTING, 2)).toEqual(sent);
    await shows(D.notHeard);
    const T = TOLD_TEXT.listing;
    expect(notes()).toEqual([
      T.why(reasonLabel(TOLD.reason)),
      T.words(TOLD.message),
      D.note("三个人举报"),
    ]);
    expect(root.querySelector(".notice")).toBeNull();

    // Of one that is off, both can be changed; what is left empty is taken back.
    expect(buttons()).not.toContain(D.editNote);
    click(button(D.editRemoval));
    await vi.waitFor(() =>
      expect(toldFields().map((field) => field?.value)).toEqual([TOLD.reason, TOLD.message]),
    );
    await tell({ reason: "spam" });
    await note("");
    const changed = { v: 1, listed: false, note: "", told: { reason: "spam" } };
    expect(await called(server, "PATCH", LISTING, 3)).toEqual(changed);
    await vi.waitFor(() => expect(notes()).toEqual([T.why(reasonLabel("spam"))]));
  });

  it("say since when the community's server knows why", async () => {
    const server = new FakeServer();
    const heard_ts = 1_765_000_200_000;
    const items = [entry({ status: "removed", told: { reason: "scam" }, heard_ts })];
    server.answer("GET", `${A}/listings`, 200, { v: 1, items });
    show("directory", server);
    await shows(D.heard(formatTime(heard_ts)));
    expect(root.textContent).not.toContain(D.notHeard);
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

    click(button(D.editRemoval, removed));
    const written = () => removed?.querySelector<HTMLTextAreaElement>("textarea[name=note]");
    await vi.waitFor(() => expect(written()?.value).toBe("旧的"));
    await note("");
    // A removed community stays removed; an empty note clears the old one.
    const cleared = { v: 1, listed: false, note: "", told: {} };
    expect(await called(server, "PATCH", removedPath)).toEqual(cleared);
  });

  it("of a refused server cannot be changed here", async () => {
    const server = new FakeServer();
    server.answer("GET", `${A}/listings`, 200, {
      v: 1,
      items: [entry({ status: "rejected_server" })],
    });
    show("directory", server);
    await shows(D.rejectedHint);
    expect(buttons(root.querySelector("article") as Element)).toEqual([D.history]);
  });

  it("are found by name, by server and by space ID, whatever their state", async () => {
    const server = new FakeServer();
    server.answer("GET", `${A}/listings`, 200, { v: 1, items: [entry()], next_cursor: "c2" });
    const found = `${A}/listings?${new URLSearchParams({ find: "夜跑 & 团" }).toString()}`;
    const other = entry({ space_id: OTHER, status: "removed" });
    server.answer("GET", found, 200, { v: 1, items: [other], next_cursor: "c3" });
    server.answer("GET", `${found}&cursor=c3`, 200, { v: 1, items: [entry()] });
    const none = found.replace("?", "?status=pending&");
    server.answer("GET", none, 200, { v: 1, items: [] });
    show("directory", server);
    await shows("夜跑团");

    type(root.querySelector("form.add input"), "  夜跑 & 团 ");
    click(button(D.find));
    await shows(OTHER);
    expect(root.textContent).toContain(D.onlyFound("夜跑 & 团"));
    expect(root.querySelectorAll("article")).toHaveLength(1);
    click(button(D.more));
    await vi.waitFor(() => expect(root.querySelectorAll("article")).toHaveLength(2));

    choose("pending");
    await shows(D.noMatch);
    choose("");
    await shows(OTHER);
    // Looked for again, as there may be others by now.
    click(button(D.find));
    await called(server, "GET", found, 3);
    await shows(OTHER);
    click(button(D.showAll));
    await vi.waitFor(() => expect(root.textContent).not.toContain(OTHER));
    expect(root.querySelector<HTMLInputElement>("form.add input")?.value).toBe("");
    expect(await called(server, "GET", `${A}/listings`, 2)).toBeUndefined();
  });

  it("begin with the one that another page led to", async () => {
    const server = new FakeServer();
    const only = `${A}/listings?${new URLSearchParams({ find: SPACE }).toString()}`;
    server.answer("GET", only, 200, { v: 1, items: [entry()] });
    show("directory", server, undefined, SPACE);
    await shows("夜跑团");
    expect(root.querySelector<HTMLInputElement>("form.add input")?.value).toBe(SPACE);
    expect(server.callsTo("GET", `${A}/listings`)).toHaveLength(0);
  });

  it("lead to what was done to them before, and to refusing their server", async () => {
    const server = new FakeServer();
    const items = [entry({ server_name: "hs2.usir.test:8448" })];
    server.answer("GET", `${A}/listings`, 200, { v: 1, items });
    server.answer("GET", `${A}/review_queue`, 200, { v: 1, items });
    // Back from there, the page shows this community; the queue shows all of it.
    for (const [page, here] of [["directory", SPACE] as const, ["directory/review"] as const]) {
      show(page, server);
      await shows("夜跑团");
      click(button(D.history));
      expect(went).toHaveBeenLastCalledWith("directory/log", `hs2.usir.test:8448 ${SPACE}`, here);
      // Refused on every port.
      click(button(D.refuse("hs2.usir.test")));
      expect(went).toHaveBeenLastCalledWith("directory/servers", "hs2.usir.test", here);
      render(null, root);
    }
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
    expect(buttons()).toEqual([
      D.reload,
      D.approve,
      D.remove,
      D.refuse("hs1.usir.test"),
      D.history,
    ]);

    click(button(D.approve));
    await note("");
    expect(await called(server, "PATCH", LISTING)).toEqual({ v: 1, listed: true });
    await shows(D.approved);

    // Looked at again, the queue has what came since and not what is done.
    server.answer("GET", `${A}/review_queue`, 200, {
      v: 1,
      items: [entry({ space_id: OTHER, status: "review", review_reason: "赌石" })],
    });
    click(button(D.reload));
    await shows(D.reviewReason("赌石"));
    expect(root.querySelectorAll("article.entry")).toHaveLength(1);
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

  it("have a picture to look at, which comes from this server and is left to theirs", async () => {
    const server = new FakeServer();
    const base = entry({ status: "review", review_reason: "博彩" });
    const card = { ...base.card, avatar: "mxc://hs1.usir.test/Dice" };
    server.answer("GET", `${A}/review_queue`, 200, { v: 1, items: [{ ...base, card }] });
    const view = "/_usir/admin/v1/media/hs1.usir.test/Dice/view";
    server.answer("POST", view, 404, { errcode: "USIR_GOVERNANCE_MEDIA_NOT_HELD" });
    show("directory/review", server);
    await shows(F.showPicture);
    expect(server.callsTo("POST", view)).toEqual([]);

    const before = buttons();
    click(button(F.showPicture));
    await shows(F.notHeld("hs1.usir.test"));
    expect(server.callsTo("POST", view)).toHaveLength(1);
    // Nothing else to do with the file here: the page decides about the community.
    expect(buttons()).toEqual([
      ...before.slice(0, 1),
      F.fetch("hs1.usir.test"),
      COMMON_TEXT.cancel,
      ...before.slice(2),
    ]);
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

    await shows(`${D.comment}骗钱`);
    expect(root.textContent).toContain(`${D.comment}骗钱`);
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
    expect(root.querySelector(".advice")?.textContent).toContain(ADVICE_TEXT.listing);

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
    expect(root.textContent).toContain(STATUS_LABELS.listed);

    // This one has it, as another operator left it.
    const removed = report({ note: "已下架", listing: entry({ status: "removed" }) });
    server.answer("PUT", REPORT, 200, removed);
    click(button(D.editNote));
    await note("已下架");
    await shows(STATUS_LABELS.removed);
    expect(buttons()).not.toContain(D.removeCommunity);
  });

  it("show what was decided about each, whichever answer comes first", async () => {
    const server = new FakeServer();
    const both = [report(), report({ id: "dr_BBBBBBBBBBBBBBBBBBBBBB" })];
    server.answer("GET", `${A}/reports?state=open`, 200, { v: 1, items: both });
    const answers = both.map((item) => {
      const path = `${A}/reports/${item.id}`;
      server.answer("PUT", path, 200, { ...item, state: "resolved" });
      return server.hold("PUT", path);
    });
    show("directory/reports", server);
    await shows("夜跑团");
    const states = () =>
      [...root.querySelectorAll<HTMLElement>("article.entry")].map((a) => a.dataset.state);
    for (const article of root.querySelectorAll("article.entry")) {
      click(button(D.resolve, article));
      click(article.querySelector<HTMLButtonElement>("form.note-form button[type=submit]"));
    }
    for (const item of both) {
      await called(server, "PUT", `${A}/reports/${item.id}`);
    }
    expect(states()).toEqual(["open", "open"]);

    answers[1]?.();
    await vi.waitFor(() => expect(states()).toEqual(["open", "resolved"]));
    answers[0]?.();
    await vi.waitFor(() => expect(states()).toEqual(["resolved", "resolved"]));
  });

  it("have no words of the reporter and no note where there are none", async () => {
    const server = new FakeServer();
    const full = report();
    const { comment: _comment, ...wordless } = full.report;
    const items = [
      { ...full, report: wordless },
      { ...full, id: "dr_BBBBBBBBBBBBBBBBBBBBBB", report: { ...wordless, comment: "" }, note: "" },
    ];
    server.answer("GET", `${A}/reports?state=open`, 200, { v: 1, items });
    show("directory/reports", server);
    await shows("夜跑团");
    expect(root.querySelectorAll("article")).toHaveLength(2);
    expect(root.textContent).not.toContain(D.comment);
    expect(notes()).toEqual([]);
  });

  it("say what to do about the reason they were made for", async () => {
    const server = new FakeServer();
    const full = report();
    const items = (["minors", "scam"] as const).map((reason) => {
      return { ...full, id: `dr_${reason}`, report: { ...full.report, reason } };
    });
    server.answer("GET", `${A}/reports?state=open`, 200, { v: 1, items });
    show("directory/reports", server);
    await shows("夜跑团");
    const advice = [...root.querySelectorAll<HTMLDetailsElement>(".advice")];
    expect(advice.map((of) => of.querySelector("dd")?.textContent)).toEqual([
      ADVICE_TEXT.reasons.minors.look,
      ADVICE_TEXT.reasons.scam.look,
    ]);
    expect(advice.map((of) => of.open)).toEqual([true, false]);
  });

  it("show what the reporter wrote apart from the page's own words", async () => {
    const server = new FakeServer();
    const reported = report();
    const item = {
      ...reported,
      report: { ...reported.report, comment: "骗钱\n\u202E）了过理处（" },
    };
    server.answer("GET", `${A}/reports?state=open`, 200, { v: 1, items: [item] });
    show("directory/reports", server);
    await shows(D.comment);
    const words = [...root.querySelectorAll("blockquote bdi")].map((line) => line.textContent);
    expect(words).toContain("骗钱\n[U+202E]）了过理处（");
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
    // What to do about it is only said as long as there is something to do.
    expect(root.querySelector(".advice")).toBeNull();
    choose("open");
    await shows(D.empty);
    expect(server.callsTo("GET", `${A}/reports?state=open`)).toHaveLength(2);
  });

  it("are filtered by what they were made for, or begin with those", async () => {
    const server = new FakeServer();
    const minors = `${A}/reports?state=open&reason=minors`;
    server.answer("GET", `${A}/reports?state=open`, 200, { v: 1, items: [] });
    server.answer("GET", minors, 200, { v: 1, items: [report()], next_cursor: "c1" });
    server.answer("GET", `${minors}&cursor=c1`, 200, { v: 1, items: [] });
    show("directory/reports", server);
    await shows(D.empty);
    const reason = () => root.querySelector<HTMLSelectElement>('select[name="reason"]');
    act(() => {
      const select = reason() as HTMLSelectElement;
      select.value = "minors";
      select.dispatchEvent(new Event("change", { bubbles: true }));
    });
    await shows(`${D.comment}骗钱`);
    click(button(D.more));
    await called(server, "GET", `${minors}&cursor=c1`);

    render(null, root);
    show("directory/reports", server, undefined, "minors");
    await shows(`${D.comment}骗钱`);
    expect(reason()?.value).toBe("minors");
    expect(server.callsTo("GET", `${A}/reports?state=open`)).toHaveLength(1);
  });

  it("let the operator take the community down from the report", async () => {
    const server = new FakeServer();
    server.answer("GET", `${A}/reports?state=open`, 200, { v: 1, items: [report()] });
    server.answer("PATCH", LISTING, 200, entry({ status: "removed", note: "诈骗", told: TOLD }));
    show("directory/reports", server);
    await shows(`${D.comment}骗钱`);

    click(button(D.removeCommunity));
    await tell(TOLD);
    await note("诈骗");
    const sent = { v: 1, listed: false, note: "诈骗", told: TOLD };
    expect(await called(server, "PATCH", LISTING)).toEqual(sent);
    await shows(STATUS_LABELS.removed);
    expect(root.textContent).toContain(TOLD_TEXT.listing.words(TOLD.message));
    expect(buttons()).not.toContain(D.removeCommunity);
  });

  it("lead to what was done to the community and to the report, and to refusing the server", async () => {
    const server = new FakeServer();
    const { listing: _listing, ...gone } = report({ id: "dr_BBBBBBBBBBBBBBBBBBBBBB" });
    const again = report({ id: "dr_CCCCCCCCCCCCCCCCCCCCCC", note: "再看看" });
    server.answer("GET", `${A}/reports?state=open`, 200, { v: 1, items: [report(), gone, again] });
    server.answer("GET", `${A}/reports?state=resolved`, 200, {
      v: 1,
      items: [report({ state: "resolved" })],
    });
    show("directory/reports", server);
    await shows(`${D.comment}骗钱`);
    const id = report().id;
    const [first, second, third] = root.querySelectorAll("article") as Iterable<Element>;
    click(button(D.communityHistory, first));
    expect(went).toHaveBeenLastCalledWith("directory/log", `hs1.usir.test ${SPACE}`, id);
    click(button(D.refuse("hs1.usir.test"), first));
    expect(went).toHaveBeenLastCalledWith("directory/servers", "hs1.usir.test", id);
    // Nothing was done to it yet; and of the other one the directory has no community.
    expect(buttons(first)).not.toContain(D.reportHistory);
    expect(buttons(second)).toEqual([D.resolve, D.editNote]);
    // One that is open again has a history.
    expect(buttons(third)).toContain(D.reportHistory);
    choose("resolved");
    await shows(D.reportHistory);
    click(button(D.reportHistory));
    expect(went).toHaveBeenLastCalledWith("directory/log", id, id);
  });

  it("show the one that another page led to, and then all of them", async () => {
    const server = new FakeServer();
    server.answer("GET", REPORT, 200, report({ state: "resolved", note: "已下架" }));
    server.answer("GET", `${A}/reports?state=open`, 200, { v: 1, items: [] });
    show("directory/reports", server, undefined, report().id);
    await shows(D.note("已下架"));
    expect(root.textContent).toContain(D.onlyReport(report().id));
    expect(root.querySelector("select")).toBeNull();
    expect(server.callsTo("GET", `${A}/reports?state=open`)).toHaveLength(0);
    click(button(D.showAll));
    await shows(D.empty);
    expect(root.querySelector("select")).not.toBeNull();
    expect(root.textContent).not.toContain(D.onlyReport(report().id));
  });

  it("say that one is gone, which is no failure", async () => {
    const server = new FakeServer();
    server.answer("GET", REPORT, 404, { errcode: "M_NOT_FOUND" });
    show("directory/reports", server, undefined, report().id);
    await shows(D.reportGone);
    expect(root.querySelector("[role=alert]")).toBeNull();
    render(null, root);
    server.answer("GET", REPORT, 500, { errcode: "M_UNKNOWN" });
    show("directory/reports", server, undefined, report().id);
    await shows(D.failed);
    expect(root.textContent).not.toContain(D.reportGone);
  });
});

describe("a note", () => {
  const off = { v: 1, listed: false };
  const on = { v: 1, listed: true };
  const listings = ["directory", "/listings", "PATCH", LISTING] as const;
  const review = ["directory/review", "/review_queue", "PATCH", LISTING] as const;
  const removal = entry({ status: "removed", note: "旧的" });
  const reports = [
    "directory/reports",
    "/reports?state=open",
    "PUT",
    `${A}/reports/${report().id}`,
  ] as const;
  const reported = [reports[0], reports[1], "PATCH", LISTING] as const;

  // What is changed begins with what is there, and nothing typed takes it away. With another
  // step it begins empty, and then nothing typed leaves the one that is there.
  it.each([
    [D.editNote, listings, entry({ note: "旧的" }), "旧的", { ...on, note: "" }],
    [D.editNote, listings, entry(), "", { ...on, note: "" }],
    [D.editRemoval, listings, removal, "旧的", { ...off, note: "", told: {} }],
    [D.remove, listings, entry({ note: "旧的" }), "", off],
    [D.restore, listings, removal, "", on],
    [D.approve, review, entry({ status: "review", note: "旧的" }), "", on],
    [D.editNote, reports, report({ note: "旧的" }), "旧的", { v: 1, state: "open", note: "" }],
    [D.resolve, reports, report({ note: "旧的" }), "", { v: 1, state: "resolved" }],
    [D.removeCommunity, reported, report({ note: "旧的" }), "", off],
  ])("of “%s” at %s", async (label, [page, list, method, path], item, before, emptied) => {
    const server = new FakeServer();
    server.answer("GET", A + list, 200, { v: 1, items: [item] });
    show(page, server);
    await shows("夜跑团");
    const written = () => root.querySelector<HTMLTextAreaElement>("form textarea[name=note]");
    click(button(label));
    expect(written()?.value).toBe(before);
    click(button(COMMON_TEXT.cancel));
    expect(written()).toBeNull();
    expect(server.callsTo(method, path)).toEqual([]);

    click(button(label));
    await note("  ");
    expect(await called(server, method, path)).toEqual(emptied);
    await shows(D.notKnown);
    await note(" 新的 ");
    expect(await called(server, method, path, 2)).toEqual({ ...emptied, note: "新的" });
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
    expect(root.textContent).not.toContain(D.keywordHint);
    const field = () => root.querySelector<HTMLTextAreaElement>("form.add textarea");
    expect(field()?.placeholder).toBe(D.serverPlaceholder);
    expect(field()?.getAttribute("aria-label")).toBe(D.serverPlaceholder);

    for (const none of ["not a server!", "spam.example:8448"]) {
      type(field(), none);
      click(button(D.add));
      // Which line is clear, as there is only this one.
      await vi.waitFor(() =>
        expect(root.querySelector("[role=alert]")?.textContent).toBe(D.badServer),
      );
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

  it("are changed one after the other: none can be made before the last one is answered", async () => {
    const server = new FakeServer();
    const LIST = `${A}/keywords`;
    server.answer("GET", LIST, 200, { v: 1, items: ["博彩", "赌石", "返利"] });
    server.answer("PUT", LIST, 200, { v: 1, items: ["赌石", "返利"] });
    show("directory/keywords", server);
    await shows("返利");
    type(root.querySelector("form.add textarea"), "套现");
    const works = () => [...root.querySelectorAll("button")].map((b) => !b.disabled);
    expect(works()).toEqual([true, true, true, true, true]);

    const answer = server.hold("PUT", LIST);
    const row = (word: string) =>
      [...root.querySelectorAll(".items li")].find((li) => li.textContent?.startsWith(word));
    click(button(D.delete, row("博彩")));
    expect(works()).toEqual([false, false, false, false, false]);
    click(button(D.delete, row("赌石")));
    click(button(D.add));
    answer();
    await vi.waitFor(() => expect(row("博彩")).toBeUndefined());
    expect(works()).toEqual([true, true, true, true]);
    expect(server.callsTo("PUT", LIST)).toHaveLength(1);
    expect(root.querySelector("textarea")?.value).toBe("套现");

    // The next one is of the list as it is now, also after one that failed.
    server.answer("PUT", LIST, 500);
    click(button(D.add));
    await shows(D.failed);
    expect(works()).toEqual([true, true, true, true]);
    server.answer("PUT", LIST, 200, { v: 1, items: ["返利"] });
    click(button(D.delete, row("赌石")));
    await vi.waitFor(() => expect(row("赌石")).toBeUndefined());
    expect(await called(server, "PUT", LIST, 3)).toEqual({ v: 1, items: ["返利"] });
  });

  it("keep what is typed while the last words are on their way", async () => {
    const server = new FakeServer();
    const LIST = `${A}/keywords`;
    server.answer("GET", LIST, 200, { v: 1, items: [] });
    server.answer("PUT", LIST, 200, { v: 1, items: ["博彩"] });
    show("directory/keywords", server);
    await shows(D.empty);
    const field = () => root.querySelector("textarea");
    type(field(), "博彩");
    const answer = server.hold("PUT", LIST);
    click(button(D.add));
    await called(server, "PUT", LIST);
    type(field(), "赌");
    answer();
    await shows(D.saved);
    expect(field()?.value).toBe("赌");
  });

  it("can be read again, as others may have changed them", async () => {
    const server = new FakeServer();
    const LIST = `${A}/keywords`;
    server.answer("GET", LIST, 200, { v: 1, items: ["博彩"] });
    show("directory/keywords", server);
    await shows("博彩");
    server.answer("GET", LIST, 200, { v: 1, items: ["赌石"] });
    for (const reads of [2, 3]) {
      click(button(D.reload));
      expect(root.querySelector(".items")).toBeNull();
      await shows("赌石");
      expect(server.callsTo("GET", LIST)).toHaveLength(reads);
    }
    expect(root.textContent).not.toContain("博彩");
  });

  it("have the server that another page led to in the form, and wait for the operator", async () => {
    const server = new FakeServer();
    const LIST = `${A}/rejected_servers`;
    server.answer("GET", LIST, 200, { v: 1, items: [] });
    server.answer("PUT", LIST, 200, { v: 1, items: ["hs2.usir.test"] });
    show("directory/servers", server, undefined, "hs2.usir.test");
    await shows(D.empty);
    expect(root.querySelector<HTMLTextAreaElement>("form.add textarea")?.value).toBe(
      "hs2.usir.test",
    );
    expect(server.callsTo("PUT", LIST)).toHaveLength(0);
    click(button(D.add));
    expect(await called(server, "PUT", LIST)).toEqual({ v: 1, items: ["hs2.usir.test"] });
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
    expect(root.textContent).toContain(D.keywordHint);
    const field = root.querySelector<HTMLTextAreaElement>("form.add textarea");
    expect(field?.placeholder).toBe(D.keywordPlaceholder);
    expect(field?.getAttribute("aria-label")).toBe(D.keywordPlaceholder);
    type(field, "   ");
    click(button(D.add));
    await shows(D.badKeyword);
    type(root.querySelector("form.add textarea"), "  博彩 ");
    click(button(D.add));
    expect(await called(server, "PUT", LIST)).toEqual({ v: 1, items: ["博彩"] });
    await shows("博彩");

    type(root.querySelector("form.add textarea"), "Casino");
    click(button(D.add));
    expect(await called(server, "PUT", LIST, 2)).toEqual({ v: 1, items: ["博彩", "Casino"] });
    await shows("Casino");
  });

  it("take several entries at once, one on each line, or none of them", async () => {
    const server = new FakeServer();
    const LIST = `${A}/rejected_servers`;
    server.answer("GET", LIST, 200, { v: 1, items: ["bad.example"] });
    server.answer("PUT", LIST, 200, { v: 1, items: ["bad.example"] });
    show("directory/servers", server);
    await shows("bad.example");
    const field = () => root.querySelector<HTMLTextAreaElement>("form.add textarea");

    // Nobody sees the character in it that makes the second line wrong.
    type(field(), "worse.example\nspam\u200B.example\n*.spam.example");
    click(button(D.add));
    await shows(D.badServer);
    expect(root.querySelector("[role=alert]")?.textContent).toBe(
      `${D.badLine} spam[U+200B].example${D.badServer}`,
    );
    expect(server.callsTo("PUT", LIST)).toHaveLength(0);

    type(field(), "\nworse.example\n  Bad.Example\n\n*.spam.example \nworse.example\n");
    click(button(D.add));
    expect(await called(server, "PUT", LIST)).toEqual({
      v: 1,
      items: ["bad.example", "worse.example", "*.spam.example"],
    });
    await shows(D.saved);
    expect(field()?.value).toBe("");
    expect(root.querySelector("[role=alert]")).toBeNull();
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
    // A header without a word says nothing to whoever has the page read out.
    const headers = [...root.querySelectorAll("th")].map((header) => header.textContent);
    expect(headers).toEqual([D.categoryKey, D.categoryZh, D.categoryEn]);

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

  it("are saved once, and keep what is typed meanwhile, to be saved too", async () => {
    const server = new FakeServer();
    server.answer("GET", LIST, 200, { v: 1, version: 4, categories: [games] });
    server.answer("PUT", LIST, 200, { v: 1, version: 5, categories: [games] });
    const answer = server.hold("PUT", LIST);
    show("directory/categories", server);
    await shows(D.categoriesVersion(4));
    click(button(D.save));
    expect(button(D.save).disabled).toBe(true);
    click(button(D.save));
    const name = () => root.querySelector<HTMLInputElement>(`input[aria-label="${D.categoryZh}"]`);
    type(name(), "电子游戏");
    answer();
    await shows(D.categoriesVersion(5));
    expect(server.callsTo("PUT", LIST)).toHaveLength(1);
    expect(name()?.value).toBe("电子游戏");
    expect(root.textContent).not.toContain(D.saved);

    const renamed = { ...games, names: { ...games.names, "zh-Hans": "电子游戏" } };
    server.answer("PUT", LIST, 200, { v: 1, version: 6, categories: [renamed] });
    click(button(D.save));
    await shows(D.saved);
    expect(await called(server, "PUT", LIST, 2)).toEqual({
      v: 1,
      version: 5,
      categories: [renamed],
    });
    type(name(), "桌游");
    expect(root.textContent).not.toContain(D.saved);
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

    type(added.querySelector(`input[aria-label="${D.categoryKey}"]`), "good_key");
    const good = { key: "good_key", names: { "zh-Hans": "坏", en: "Bad" } };
    server.answer("PUT", LIST, 200, { v: 1, version: 5, categories: [games, good] });
    click(button(D.save));
    await shows(D.categoriesVersion(5));
    expect(await called(server, "PUT", LIST)).toMatchObject({ categories: [games, good] });
    expect(root.textContent).not.toContain(D.badCategory);
    const typed = [...root.querySelectorAll<HTMLInputElement>("tbody input")].map((i) => i.value);
    expect(typed).toEqual(["games", "游戏", "Games", "good_key", "坏", "Bad"]);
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

// Communities change their cards, and other operators go on, while the page is open.
describe("what is another by now than on the page", () => {
  const CHANGED = { status: 409, body: { errcode: "USIR_DIRECTORY_CHANGED" } };
  const REPORT = `${A}/reports/${report().id}`;
  const notice = () => root.querySelector("article [role=alert]")?.textContent;
  const form = () => root.querySelector<HTMLFormElement>("form.note-form");

  /** One entry of ``page``, which is ``now`` by the time the operator does something. */
  async function open(
    page: DirectoryPath,
    list: string,
    read: object,
    path: string,
    now: object,
  ): Promise<FakeServer> {
    const server = new FakeServer();
    server.answer("GET", A + list, 200, { v: 1, items: [read] });
    server.queue(path === REPORT ? "PUT" : "PATCH", path, CHANGED);
    server.answer("GET", path, 200, now);
    show(page, server);
    await shows("夜跑团");
    return server;
  }

  it("is not approved: the operator reads it first, and decides again", async () => {
    const held = entry({ status: "review", review_reason: "博彩", revision: "first" });
    const card = { ...held.card, description: "跑完去押球" } as ListingEntry["card"];
    const now = { ...held, card, revision: "second" } as ListingEntry;
    const server = await open("directory/review", "/review_queue", held, LISTING, now);
    click(button(D.approve));
    await note("没有问题");
    await shows("跑完去押球");
    await vi.waitFor(() => expect(notice()).toBe(D.changed));
    const approval = { v: 1, listed: true, note: "没有问题" };
    expect(await called(server, "PATCH", LISTING)).toEqual({ ...approval, revision: "first" });
    // Whoever pressed the button twice has not approved it either.
    expect(form()).toBeNull();

    server.answer("PATCH", LISTING, 200, entry({ approved: true }));
    click(button(D.approve));
    await note("");
    expect(await called(server, "PATCH", LISTING, 2)).toEqual({
      v: 1,
      listed: true,
      revision: "second",
    });
    await shows(D.approved);
    expect(notice()).toBeUndefined();
  });

  const removal = entry({ status: "removed", note: "旧的", told: TOLD, revision: "first" });
  const listed = entry({ revision: "first" });
  const opened = report({ revision: "first" });
  const listings = ["directory", "/listings"] as const;
  const reports = ["directory/reports", "/reports?state=open"] as const;
  const theirs = { note: "别人写的", revision: "second" };

  // What was typed stays, to be sent in the knowledge of what somebody else has written.
  it.each([
    [D.editNote, listings, listed, LISTING, { v: 1, listed: true }],
    [D.editRemoval, listings, removal, LISTING, { v: 1, listed: false, told: TOLD }],
    [D.restore, listings, removal, LISTING, { v: 1, listed: true }],
    [D.editNote, reports, opened, REPORT, { v: 1, state: "open" }],
    [D.resolve, reports, opened, REPORT, { v: 1, state: "resolved" }],
  ])(
    "keeps the other note until “%s” is pressed again at %s",
    async (label, at, read, path, body) => {
      const now = { ...read, ...theirs };
      const server = await open(at[0], at[1], read, path, now);
      click(button(label));
      await note("我写的");
      await vi.waitFor(() => expect(notice()).toBe(D.changed));
      expect(notes()).toContain(D.note("别人写的"));
      const method = path === REPORT ? "PUT" : "PATCH";
      const sent = { ...body, note: "我写的" };
      expect(await called(server, method, path)).toEqual({ ...sent, revision: "first" });
      expect(form()?.querySelector<HTMLTextAreaElement>("textarea[name=note]")?.value).toBe(
        "我写的",
      );

      server.answer(method, path, 200, { ...now, note: "我写的" });
      click(form()?.querySelector<HTMLButtonElement>("button[type=submit]"));
      expect(await called(server, method, path, 2)).toEqual({ ...sent, revision: "second" });
      await vi.waitFor(() => expect(form()).toBeNull());
      expect(notes()).toContain(D.note("我写的"));
      expect(notice()).toBeUndefined();
    },
  );

  it.each([
    [D.editNote, listings, listed, LISTING, { status: "removed" }, D.restore],
    [D.editNote, listings, listed, LISTING, { status: "review" }, D.approve],
    [D.editRemoval, listings, removal, LISTING, { status: "listed" }, D.remove],
    [D.restore, listings, removal, LISTING, { status: "pending" }, D.remove],
    [D.resolve, reports, opened, REPORT, { state: "resolved" }, D.reopen],
  ])("leaves nothing of “%s” at %s where it is over", async (label, at, read, path, now, next) => {
    const server = await open(at[0], at[1], read, path, { ...read, ...now, revision: "second" });
    click(button(label));
    await note("我写的");
    await vi.waitFor(() => expect(notice()).toBe(D.changed));
    expect(form()).toBeNull();
    expect(buttons()).toContain(next);
    expect(
      server.calls.filter(({ method }) => method === "PATCH" || method === "PUT"),
    ).toHaveLength(1);
  });

  it("goes off all the same, from the list and from a report", async () => {
    for (const [at, read, label] of [
      [listings, listed, D.remove],
      [reports, report({ listing: listed }), D.removeCommunity],
    ] as const) {
      const server = new FakeServer();
      server.answer("GET", A + at[1], 200, { v: 1, items: [read] });
      show(at[0], server);
      await shows("夜跑团");
      click(button(label));
      await note("");
      // Without the revision: a community could put it off by changing all the time.
      expect(await called(server, "PATCH", LISTING)).toEqual({ v: 1, listed: false });
      render(null, root);
    }
  });

  it("cannot be read either: then the operator hears that", async () => {
    const server = await open(...listings, listed, LISTING, {});
    server.answer("GET", LISTING, 404, { errcode: "USIR_DIRECTORY_NOT_LISTED" });
    click(button(D.editNote));
    await note("我写的");
    await vi.waitFor(() => expect(notice()).toBe(D.notKnown));
    expect(form()?.querySelector("textarea")?.value).toBe("我写的");
  });

  it("is a list: the change is made to the one there is now", async () => {
    const server = new FakeServer();
    const LIST = `${A}/keywords`;
    const list = (revision: string, ...items: string[]) => ({
      status: 200,
      body: { v: 1, items, revision },
    });
    server.queue(
      "GET",
      LIST,
      list("one", "博彩", "返利"),
      list("two", "博彩", "套现"),
      list("three", "套现"),
      list("five", "代考"),
    );
    server.queue("PUT", LIST, CHANGED, CHANGED, list("four", "套现", "赌石"));
    show("directory/keywords", server);
    await shows("返利");
    const field = () => root.querySelector<HTMLTextAreaElement>("form.add textarea");
    type(field(), "赌石");
    click(button(D.add));
    await shows(D.saved);
    const sent = () => server.callsTo("PUT", LIST).map(({ body }) => body);
    expect(sent()).toEqual([
      { v: 1, items: ["博彩", "返利", "赌石"], revision: "one" },
      { v: 1, items: ["博彩", "套现", "赌石"], revision: "two" },
      { v: 1, items: ["套现", "赌石"], revision: "three" },
    ]);
    expect(field()?.value).toBe("");
    const items = () => [...root.querySelectorAll(".items li span")].map((i) => i.textContent);
    expect(items()).toEqual(["套现", "赌石"]);

    // The same when one is deleted, which somebody else may have done already.
    server.queue("PUT", LIST, CHANGED, list("six", "代考"));
    click(button(D.delete));
    await vi.waitFor(() => expect(items()).toEqual(["代考"]));
    expect(sent().slice(3)).toEqual([
      { v: 1, items: ["赌石"], revision: "four" },
      { v: 1, items: ["代考"], revision: "five" },
    ]);
    expect(root.textContent).toContain(D.saved);
  });

  it("is a list that never stays as it is: the operator hears it, and sees the last one", async () => {
    const server = new FakeServer();
    const LIST = `${A}/rejected_servers`;
    server.answer("GET", LIST, 200, { v: 1, items: ["bad.example"], revision: "one" });
    show("directory/servers", server);
    await shows("bad.example");
    server.answer("GET", LIST, 200, { v: 1, items: ["worse.example"], revision: "two" });
    server.answer("PUT", LIST, 409, CHANGED.body);
    type(root.querySelector("form.add textarea"), "spam.example");
    click(button(D.add));
    await shows(D.changed);
    expect(server.callsTo("PUT", LIST)).toHaveLength(5);
    expect(root.querySelector(".items")?.textContent).toContain("worse.example");
    expect(root.querySelector("textarea")?.value).toBe("spam.example");
    expect(root.textContent).not.toContain(D.saved);
    expect(button(D.add).disabled).toBe(false);
  });

  it("is the list of categories: what was changed in them stays until it is read again", async () => {
    const server = new FakeServer();
    const LIST = `${A}/categories`;
    const named = (name: string) => [{ key: "games", names: { "zh-Hans": name, en: "Games" } }];
    server.answer("GET", LIST, 200, { v: 1, version: 4, categories: named("游戏") });
    show("directory/categories", server);
    await shows(D.categoriesVersion(4));
    const name = () => root.querySelector<HTMLInputElement>(`input[aria-label="${D.categoryZh}"]`);
    type(name(), "电子游戏");
    server.queue("PUT", LIST, { status: 500 }, CHANGED);
    click(button(D.save));
    await shows(D.failed);
    expect(buttons()).not.toContain(D.reload);
    click(button(D.save));
    await shows(D.changed);
    expect(root.textContent).toContain(D.categoriesReload);
    expect(name()?.value).toBe("电子游戏");

    server.answer("GET", LIST, 200, { v: 1, version: 5, categories: named("桌游") });
    click(button(D.reload));
    await shows(D.categoriesVersion(5));
    expect(name()?.value).toBe("桌游");
    expect(root.textContent).not.toContain(D.changed);
    expect(buttons()).not.toContain(D.reload);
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

  it.each([
    ["cannot be reached", 0, NOTICES.network],
    ["has been asked too often", 429, NOTICES.rateLimited],
    ["fails", 500, NOTICES.unknown],
  ])("say when it is this server that %s", async (_, status, notice) => {
    const server = new FakeServer();
    signsNothing.add(server);
    if (status === 0) {
      server.failNetwork("POST", ASSERTION);
    } else {
      server.answer("POST", ASSERTION, status, { errcode: "M_UNKNOWN" });
    }
    show("directory", server);
    await shows(notice);
    expect(root.querySelectorAll("[role=alert]")).toHaveLength(1);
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

  it("of a decision leave it open with what was written, to try again", async () => {
    const REPORT = `${A}/reports/${report().id}`;
    for (const [page, list, item, act, method, path, done] of [
      ["directory", "/listings", entry(), D.editNote, "PATCH", LISTING, entry({ note: "看过了" })],
      [
        "directory/reports",
        "/reports?state=open",
        report(),
        D.resolve,
        "PUT",
        REPORT,
        report({ state: "resolved", note: "看过了" }),
      ],
    ] as const) {
      const server = new FakeServer();
      server.answer("GET", A + list, 200, { v: 1, items: [item] });
      server.queue(method, path, { status: 500 }, { status: 200, body: done });
      show(page, server);
      await shows("夜跑团");
      click(button(act));
      await note("看过了");
      await shows(D.failed);
      // In the entry itself: the list may be longer than the window.
      expect(root.querySelector("article [role=alert]")?.textContent).toBe(D.failed);
      const form = root.querySelector("form.note-form") as HTMLFormElement;
      expect(form.querySelector("textarea")?.value).toBe("看过了");
      const submit = form.querySelector<HTMLButtonElement>("button[type=submit]");
      expect(submit?.disabled).toBe(false);

      click(submit);
      await shows(D.note("看过了"));
      expect(server.callsTo(method, path)).toHaveLength(2);
      expect(root.textContent).not.toContain(D.failed);
      render(null, root);
    }
  });

  it("of a list leave it as it was, and what was typed", async () => {
    const server = new FakeServer();
    const LIST = `${A}/keywords`;
    server.answer("GET", LIST, 200, { v: 1, items: ["博彩"] });
    const stored = { status: 200, body: { v: 1, items: ["赌石"] } };
    server.queue("PUT", LIST, { status: 500 }, stored, { status: 500 });
    show("directory/keywords", server);
    await shows("博彩");
    type(root.querySelector("form.add textarea"), "赌石");
    click(button(D.add));
    await shows(D.failed);
    const items = () => [...root.querySelectorAll(".items li span")].map((i) => i.textContent);
    expect(items()).toEqual(["博彩"]);
    expect(root.querySelector<HTMLTextAreaElement>("form.add textarea")?.value).toBe("赌石");
    expect(root.textContent).not.toContain(D.saved);

    click(button(D.add));
    await shows(D.saved);
    expect(items()).toEqual(["赌石"]);
    expect(root.textContent).not.toContain(D.failed);

    click(button(D.delete));
    await shows(D.failed);
    expect(items()).toEqual(["赌石"]);
    expect(root.textContent).not.toContain(D.saved);
  });

  it("of the categories leave what was changed in them", async () => {
    const server = new FakeServer();
    const LIST = `${A}/categories`;
    const games = { key: "games", names: { "zh-Hans": "游戏", en: "Games" } };
    server.answer("GET", LIST, 200, { v: 1, version: 4, categories: [games] });
    server.answer("PUT", LIST, 500);
    show("directory/categories", server);
    await shows(D.categoriesVersion(4));
    const name = () => root.querySelector<HTMLInputElement>(`input[aria-label="${D.categoryZh}"]`);
    type(name(), "电子游戏");
    click(button(D.save));
    await shows(D.failed);
    expect(name()?.value).toBe("电子游戏");
    expect(root.textContent).toContain(D.categoriesVersion(4));
    expect(root.textContent).not.toContain(D.saved);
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
