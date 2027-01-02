// SPDX-License-Identifier: AGPL-3.0-only
// Deleting the messages of a report: which ones an operator can pick and when, what they
// read before they do it, what is sent, and what the report shows afterwards.
import { render } from "preact";
import { act } from "preact/test-utils";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { AdminApi } from "../src/api.ts";
import type { EvidenceItem } from "../src/evidence.tsx";
import { ReportsPage } from "../src/report-pages.tsx";
import type { DeletedMessage, Report } from "../src/reports.ts";
import {
  COMMON_TEXT as C,
  DELETION_TEXT as D,
  formatTime,
  REPORT_TEXT as R,
  reasonLabel,
  sentences,
  TOLD_TEXT,
} from "../src/strings.ts";
import { called, dom } from "./dom.ts";
import { FakeServer } from "./fake.ts";

const T = TOLD_TEXT.message;
const HERE = "hs1.usir.test";
const ID = `r_${"a".repeat(22)}`;
const SPACE = `!${"s".repeat(43)}`;
const CHANNEL = `!${"c".repeat(43)}`;
const REPORT = `/_usir/admin/v1/reports/${ID}`;
const DELETIONS = `${REPORT}/deletions`;
const NOW = 1_765_000_000_000;

/** The ID of the ``n``th message. */
const id = (n: number): string => `$${String(n).repeat(43)}`;

/** The ``n``th message of the report, with its content. */
const message = (n: number, about: Partial<EvidenceItem> = {}): EvidenceItem => ({
  type: "room",
  status: "verified",
  verified_by: HERE,
  room_id: CHANNEL,
  event_id: id(n),
  sender: `@li${n}:${HERE}`,
  origin_server_ts: NOW + n * 60_000,
  event_type: "m.room.message",
  content: { msgtype: "m.text", body: `第 ${n} 条广告` },
  ...about,
});

const deleted = (n: number, about: Partial<DeletedMessage> = {}): DeletedMessage => ({
  event_id: id(n),
  deleted_ts: NOW + 3_600_000 * n,
  ...about,
});

let root: HTMLElement;
let page: ReturnType<typeof dom>;
let server: FakeServer;

beforeEach(() => {
  root = document.createElement("div");
  document.body.append(root);
  page = dom(root);
  server = new FakeServer();
});

afterEach(() => {
  render(null, root);
  root.remove();
});

/** What the server says of the report from now on. */
function given(evidence: EvidenceItem[], about: Partial<Report> = {}): void {
  const report: Report = {
    report_id: ID,
    origin: "local",
    from_server: HERE,
    created_ts: NOW,
    received_ts: NOW,
    target: { kind: "community", community: { server_name: HERE, space_id: SPACE } },
    reason: "scam",
    listed: false,
    state: "open",
    evidence_count: evidence.length,
    evidence: evidence.map(({ content: _content, event_type: _type, ...item }) => item),
    ...about,
  };
  server.answer("GET", REPORT, 200, { v: 1, report });
  server.answer("POST", `${REPORT}/decrypt`, 200, { v: 1, evidence });
}

/** Opens the report by its number. */
async function open(): Promise<void> {
  const api = new AdminApi(server.fetch);
  const nowhere = () => {};
  render(<ReportsPage api={api} about={ID} onNavigate={nowhere} onSessionEnded={nowhere} />, root);
  await page.shows(R.id(ID));
}

/** Opens it and looks at what the messages say. */
async function look(): Promise<void> {
  await open();
  page.click(page.button(R.showContent));
  page.click(page.button(R.showNow));
  await vi.waitFor(() => expect(page.buttons()).not.toContain(R.showNow));
}

const form = () => root.querySelector<HTMLFormElement>("form.note-form");
const boxes = () => [...(form()?.querySelectorAll<HTMLInputElement>("input[type=checkbox]") ?? [])];
const warning = () => form()?.querySelector(".confirm")?.textContent;
const submit = () => page.button(D.submit, form() ?? undefined);
/** The two fields for words: what the sender reads, and the note. */
const fields = () => [...(form()?.querySelectorAll("textarea") ?? [])];

/** Ticks or unticks one of the messages. */
function pick(index: number): void {
  act(() => boxes()[index]?.click());
}

/** What the report says of the messages that are deleted. */
const listed = (): string[] =>
  [...root.querySelectorAll(".deleted li")].map((li) => li.textContent ?? "");

describe("the button for deleting messages", () => {
  it("comes with the content of the evidence", async () => {
    given([message(1)]);
    await open();
    expect(page.buttons()).not.toContain(D.open);
    page.click(page.button(R.showContent));
    page.click(page.button(R.showNow));
    await vi.waitFor(() => expect(page.buttons()).toContain(D.open));
  });

  it("is not there when nothing in the report can be deleted here", async () => {
    const elsewhere = { server_name: "hs2.usir.test", space_id: SPACE };
    given([message(1)], { target: { kind: "community", community: elsewhere } });
    await look();
    await page.shows("第 1 条广告");
    expect(page.buttons()).not.toContain(D.open);
  });
});

describe("the form for deleting messages", () => {
  it("shows whose they are and what they say, and wants one of them picked", async () => {
    given([message(1), message(2, { content: { msgtype: "m.text", body: "长".repeat(200) } })]);
    await look();
    page.click(page.button(D.open));
    const choices = [...(form()?.querySelectorAll("label") ?? [])].filter((label) =>
      label.querySelector("input[type=checkbox]"),
    );
    expect(choices.map((label) => label.textContent?.trim())).toEqual([
      `@li1:${HERE} · ${formatTime(NOW + 60_000)} · 第 1 条广告`,
      `@li2:${HERE} · ${formatTime(NOW + 120_000)} · ${"长".repeat(80)}…`,
    ]);
    expect(submit().disabled).toBe(true);
    pick(1);
    expect(submit().disabled).toBe(false);
    pick(1);
    expect(submit().disabled).toBe(true);
    page.submit(form());
    expect(server.callsTo("POST", DELETIONS)).toHaveLength(0);
  });

  it("has the only message picked, and picks all of several at once", async () => {
    given([message(1)]);
    await look();
    page.click(page.button(D.open));
    expect(boxes().map((box) => box.checked)).toEqual([true]);
    expect(page.buttons()).not.toContain(D.all);

    render(null, root);
    given([message(1), message(2), message(3)]);
    await look();
    page.click(page.button(D.open));
    expect(boxes().map((box) => box.checked)).toEqual([false, false, false]);
    page.click(page.button(D.all));
    expect(boxes().map((box) => box.checked)).toEqual([true, true, true]);
    expect(page.buttons()).not.toContain(D.all);
  });

  it("says what becomes of what is picked", async () => {
    given([message(1), message(2, { type: "megolm" })]);
    await look();
    page.click(page.button(D.open));
    expect(warning()).toBe(sentences(D.forGood, D.plain, D.encrypted));
    pick(0);
    expect(warning()).toBe(sentences(D.forGood, D.plain));
    pick(0);
    pick(1);
    expect(warning()).toBe(sentences(D.forGood, D.encrypted));
  });

  it("begins with the rule that was reported, if that names one", async () => {
    for (const [reason, chosen] of [
      ["scam", "scam"],
      ["other", ""],
      ["a_new_one", ""],
    ] as const) {
      render(null, root);
      given([message(1)], { reason });
      await look();
      page.click(page.button(D.open));
      expect(form()?.querySelector("select")?.value).toBe(chosen);
    }
  });

  it("sends what is picked and written, and shows the report as it is then", async () => {
    const evidence = [message(1), message(2), message(3)];
    given(evidence);
    await look();
    page.click(page.button(D.open));
    pick(2);
    pick(0);
    const [words, note] = fields();
    page.type(words, "不能转让账号。");
    page.type(note, "第三次了");
    const told = { reason: "scam", message: "不能转让账号。" };
    const written = { note: "第三次了", told };
    given(evidence, { deleted_messages: [deleted(1, written), deleted(3, written)] });
    server.answer("POST", DELETIONS, 200, { v: 1, gone: [] });
    page.submit(form());
    // In the order of the report, whichever was picked first.
    const event_ids = [id(1), id(3)];
    expect(await called(server, "POST", DELETIONS)).toEqual({ v: 1, event_ids, ...written });

    await page.shows(D.title);
    expect(form()).toBeNull();
    expect(listed()).toEqual(
      [1, 3].map((n) =>
        [
          `@li${n}:${HERE} · ${formatTime(NOW + n * 60_000)} · `,
          D.deletedAt(formatTime(NOW + n * 3_600_000)),
          id(n),
          T.why(reasonLabel("scam")),
          T.words("不能转让账号。"),
          C.note("第三次了"),
          D.edit,
        ].join(""),
      ),
    );
    // The evidence marks them, and what it says stays.
    const marks = [...root.querySelectorAll(".evidence > ol > li > .meta")];
    expect(marks.map((meta) => meta.textContent?.includes(D.deleted))).toEqual([true, false, true]);
    expect(root.textContent).toContain("第 1 条广告");
    // Only the other one can still be deleted.
    page.click(page.button(D.open));
    expect(boxes().map((box) => box.value)).toEqual([id(2)]);
  });

  it("asks for nothing that the operator need not write", async () => {
    given([message(1)], { reason: "other" });
    await look();
    page.click(page.button(D.open));
    server.answer("POST", DELETIONS, 200, { v: 1, gone: [] });
    page.submit(form());
    expect(await called(server, "POST", DELETIONS)).toEqual({ v: 1, event_ids: [id(1)] });
  });

  it("goes away without deleting anything", async () => {
    given([message(1)]);
    await look();
    page.click(page.button(D.open));
    page.click(page.button(C.cancel));
    expect(form()).toBeNull();
    expect(page.buttons()).toContain(D.open);
    expect(server.callsTo("POST", DELETIONS)).toHaveLength(0);
  });
});

describe("after deleting messages", () => {
  it("says how many were gone already, and offers them no more", async () => {
    const evidence = [message(1), message(2), message(3)];
    given(evidence);
    await look();
    page.click(page.button(D.open));
    page.click(page.button(D.all));
    given(evidence, { deleted_messages: [deleted(3)] });
    server.answer("POST", DELETIONS, 200, { v: 1, gone: [id(1), id(2)] });
    page.submit(form());
    await page.shows(D.gone(2));
    await page.shows(D.title);
    expect(listed()).toHaveLength(1);
    expect(page.buttons()).not.toContain(D.open);
  });

  it("shows what is deleted although it broke off, and goes on with the rest", async () => {
    const evidence = [message(1), message(2)];
    given(evidence);
    await look();
    page.click(page.button(D.open));
    page.click(page.button(D.all));
    given(evidence, { deleted_messages: [deleted(1)] });
    server.answer("POST", DELETIONS, 500, { errcode: "M_UNKNOWN" });
    page.submit(form());
    await page.shows(D.brokeOff);
    await vi.waitFor(() => expect(listed()).toHaveLength(1));
    expect(boxes().map(({ value, checked }) => [value, checked])).toEqual([[id(2), true]]);
    server.answer("POST", DELETIONS, 200, { v: 1, gone: [] });
    page.submit(form());
    const body = await called(server, "POST", DELETIONS, 2);
    expect(body).toMatchObject({ event_ids: [id(2)] });
    await vi.waitFor(() => expect(root.textContent).not.toContain(D.brokeOff));
    expect(root.textContent).not.toContain(D.gone(0));
  });

  it("says why the server deletes nothing", async () => {
    for (const [status, errcode, text] of [
      [410, "USIR_COMMUNITY_DISSOLVED", D.dissolved],
      [404, "USIR_COMMUNITY_NOT_FOUND", D.dissolved],
      [400, "M_INVALID_PARAM", D.refused],
    ] as const) {
      render(null, root);
      given([message(1)]);
      await look();
      page.click(page.button(D.open));
      server.answer("POST", DELETIONS, status, { errcode });
      page.submit(form());
      await page.shows(text);
      expect(form()).not.toBeNull();
    }
  });

  it("has the report down as dealt with, for the operator to confirm", async () => {
    const outcome = () => root.querySelector<HTMLInputElement>("input[type=radio]:checked")?.value;
    given([message(1)]);
    await open();
    page.click(page.button(C.resolve));
    expect(outcome()).toBe("no_action");
    render(null, root);
    given([message(1)], { deleted_messages: [deleted(1)] });
    await open();
    page.click(page.button(C.resolve));
    expect(outcome()).toBe("action_taken");
  });
});

describe("what was written about a deleted message", () => {
  const told = { reason: "spam" as const, message: "发了三遍。\n想申诉就写信来" };

  it("can be read without looking at the content, and is none of the page's markup", async () => {
    given([message(1), message(2)], {
      deleted_messages: [deleted(1, { told: { message: "<b>不行</b>" } }), deleted(2)],
    });
    await open();
    expect(listed()[0]).toContain(T.words("<b>不行</b>"));
    expect(listed()[1]).toContain(T.nothing);
    expect(root.querySelector(".deleted b")).toBeNull();
  });

  it("can be changed", async () => {
    given([message(1)], { deleted_messages: [deleted(1, { note: "第三次了", told })] });
    await open();
    page.click(page.button(D.edit));
    const [words, note] = fields();
    expect(form()?.querySelector("select")?.value).toBe("spam");
    expect([words?.value, note?.value]).toEqual([told.message, "第三次了"]);
    expect(warning()).toBeUndefined();
    page.choose(form()?.querySelector("select"), "scam");
    page.type(words, "");
    page.type(note, "问过群主");
    const written = { note: "问过群主", told: { reason: "scam" as const } };
    given([message(1)], { deleted_messages: [deleted(1, written)] });
    server.answer("POST", DELETIONS, 200, { v: 1, gone: [] });
    page.submit(form());
    const body = await called(server, "POST", DELETIONS);
    expect(body).toEqual({ v: 1, event_ids: [id(1)], ...written });
    await vi.waitFor(() => expect(form()).toBeNull());
    expect(listed()[0]).toContain(T.why(reasonLabel("scam")));
    expect(listed()[0]).toContain(C.note("问过群主"));
  });

  it("stays in the form when it did not work", async () => {
    given([message(1)], { deleted_messages: [deleted(1, { told })] });
    await open();
    page.click(page.button(D.edit));
    page.type(fields()[0], "改过的话");
    server.failNetwork("POST", DELETIONS);
    page.submit(form());
    await called(server, "POST", DELETIONS);
    await vi.waitFor(() => expect(root.querySelector(".deleted [role=alert]")).not.toBeNull());
    expect(fields()[0]?.value).toBe("改过的话");
    page.click(page.button(C.cancel));
    expect(listed()[0]).toContain(T.words(told.message));
  });
});
