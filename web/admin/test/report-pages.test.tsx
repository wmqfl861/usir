// SPDX-License-Identifier: AGPL-3.0-only
// The reports page against a stand-in admin API: what it shows, what it sends, that the
// content of evidence comes only on the operator's explicit request, and where it leads.
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { render } from "preact";
import { act } from "preact/test-utils";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { AdminApi } from "../src/api.ts";
import type { EvidenceItem } from "../src/evidence.tsx";
import { ReportsPage } from "../src/report-pages.tsx";
import { REPORT_REASONS, type Report, type ReportSummary } from "../src/reports.ts";
import {
  ADMIN_TEXT,
  ADVICE_TEXT,
  COMMON_TEXT as C,
  EVIDENCE_LABELS,
  FILE_TEXT as F,
  FAILURE_LABELS,
  failureLabel,
  formatTime,
  HANDED_OVER_KINDS,
  HANDED_OVER_STATES,
  NOTICES,
  OUTCOME_LABELS,
  REPORT_TEXT as R,
  reasonLabel,
  SUBJECT_TEXT as S,
} from "../src/strings.ts";
import { FakeServer } from "./fake.ts";

const API = "/_usir/admin/v1";
const ID = `r_${"a".repeat(22)}`;
const OTHER_ID = `r_${"b".repeat(22)}`;
const SPACE = `!${"s".repeat(43)}`;
const ROOM = `!${"d".repeat(43)}`;
const EVENT = `$${"e".repeat(43)}`;
const REPORT = `${API}/reports/${ID}`;

let root: HTMLElement;

beforeEach(() => {
  root = document.createElement("div");
  document.body.append(root);
});

afterEach(() => {
  render(null, root);
  root.remove();
});

/** Where the page led: the page, what it is about, and what this one is about afterwards. */
const went = vi.fn();

function show(
  server: FakeServer,
  { about, onSessionEnded = () => {} }: { about?: string; onSessionEnded?: () => void } = {},
) {
  const props = { about, onNavigate: went, onSessionEnded };
  render(<ReportsPage api={new AdminApi(server.fetch)} {...props} />, root);
}

function summary(overrides: Partial<ReportSummary> = {}): ReportSummary {
  return {
    report_id: ID,
    origin: "local",
    from_server: "hs1.usir.test",
    created_ts: 1_765_000_000_000,
    received_ts: 1_765_000_000_000,
    target: { kind: "community", community: { server_name: "hs2.usir.test", space_id: SPACE } },
    reason: "harassment",
    listed: true,
    state: "open",
    evidence_count: 2,
    verified_count: 1,
    verified_here_count: 1,
    ...overrides,
  };
}

function report(overrides: Partial<Report> = {}): Report {
  return {
    ...summary(),
    reporter: "@alice:hs1.usir.test",
    comment: "他在群里反复骚扰新成员",
    evidence: [
      {
        type: "megolm",
        status: "verified",
        verified_by: "hs1.usir.test",
        room_id: SPACE,
        event_id: EVENT,
        sender: "@mallory:hs2.usir.test",
        origin_server_ts: 1_764_999_000_000,
      },
      { type: "direct", status: "unverified", from: "reported", ts: 1_764_998_000_000 },
    ],
    handed_over: [
      { kind: "community_server", server_name: "hs2.usir.test", state: "picked_up" },
      { kind: "directory", server_name: "directory.usir.test", state: "pending" },
    ],
    ...overrides,
  };
}

function page(items: ReportSummary[], next?: string) {
  return next === undefined ? { v: 1, items } : { v: 1, items, next_cursor: next };
}

async function shows(text: string): Promise<void> {
  await vi.waitFor(() => expect(root.textContent).toContain(text));
}

function button(text: string): HTMLButtonElement {
  const found = [...root.querySelectorAll("button")].find((b) => b.textContent === text);
  if (found === undefined) {
    throw new Error(`no button ${text}`);
  }
  return found;
}

/** The text of each report on the page, without the filters around them. */
function articles(): string[] {
  return [...root.querySelectorAll("article.entry")].map((a) => a.textContent ?? "");
}

function buttons(): string[] {
  return [...root.querySelectorAll("button")].map((b) => b.textContent ?? "");
}

/** Clicks and lets the page render, as it has before a person's next click. */
function click(element: HTMLElement | null | undefined): void {
  act(() => {
    element?.click();
  });
}

function type(field: Element | null | undefined, value: string): void {
  const input = field as HTMLInputElement | HTMLTextAreaElement;
  act(() => {
    input.value = value;
    input.dispatchEvent(new Event("input", { bubbles: true }));
  });
}

function choose(index: number, value: string): void {
  const select = root.querySelectorAll("select")[index] as HTMLSelectElement;
  act(() => {
    select.value = value;
    select.dispatchEvent(new Event("change", { bubbles: true }));
  });
}

async function called(server: FakeServer, method: string, url: string, times = 1) {
  await vi.waitFor(() => expect(server.callsTo(method, url)).toHaveLength(times));
  return server.callsTo(method, url).at(-1)?.body;
}

/** Opens the details of the only report on the page. */
async function details(server: FakeServer, answer: Report = report()): Promise<void> {
  server.answer("GET", REPORT, 200, { v: 1, report: answer });
  await shows(R.details);
  click(button(R.details));
  await shows(R.handedOver);
}

describe("the list of reports", () => {
  it("shows the open reports first, a page at a time", async () => {
    const server = new FakeServer();
    server.answer("GET", `${API}/reports?state=open`, 200, page([summary()], "c1"));
    server.answer(
      "GET",
      `${API}/reports?state=open&cursor=c1`,
      200,
      page([
        summary({
          report_id: OTHER_ID,
          origin: "inbound",
          from_server: "hs2.usir.test",
          target: { kind: "dm", room_id: ROOM, user_id: "@mallory:hs1.usir.test" },
          reason: "scam",
          listed: false,
          evidence_count: 0,
          verified_count: 0,
          verified_here_count: 0,
        }),
      ]),
    );
    show(server);
    await shows(`${R.community} · ${reasonLabel("harassment")}`);
    const [first] = articles();
    expect(first).toContain(`${R.counts(2, 1)} · ${R.listed}`);
    expect(first).toContain(R.listed);
    expect(first).toContain(R.communityOn("hs2.usir.test"));
    expect(first).toContain(R.received(formatTime(1_765_000_000_000)));
    expect(first).toContain(R.local);
    expect(first).toContain(C.open);
    click(button(C.more));
    await shows(`${R.dm} · ${reasonLabel("scam")}`);
    const [, second] = articles();
    expect(second).toContain(R.reportedUser("@mallory:hs1.usir.test"));
    expect(second).toContain(R.receivedFrom(formatTime(1_765_000_000_000), "hs2.usir.test"));
    expect(second).toContain(R.inbound);
    expect(second).not.toContain(R.listed);
    expect(second).toContain(R.noEvidence);
    expect(articles()).toHaveLength(2);
    expect(buttons()).not.toContain(C.more);
    // They are about nothing in particular.
    expect(buttons()).not.toContain(C.showAll);
  });

  it("are filtered by state and origin", async () => {
    const server = new FakeServer();
    server.answer("GET", `${API}/reports?state=open`, 200, page([]));
    server.answer("GET", `${API}/reports?state=resolved`, 200, page([]));
    server.answer("GET", `${API}/reports?state=resolved&origin=inbound`, 200, page([summary()]));
    show(server);
    await shows(C.empty);
    choose(0, "resolved");
    await called(server, "GET", `${API}/reports?state=resolved`);
    choose(1, "inbound");
    await shows(R.details);
    click(button(C.reload));
    await called(server, "GET", `${API}/reports?state=resolved&origin=inbound`, 2);
  });

  it("are filtered by what they were made for", async () => {
    const server = new FakeServer();
    const scams = `${API}/reports?state=open&reason=scam`;
    server.answer("GET", `${API}/reports?state=open`, 200, page([]));
    server.answer("GET", scams, 200, page([summary({ reason: "scam" })], "c1"));
    const second = summary({ report_id: OTHER_ID, reason: "scam" });
    server.answer("GET", `${scams}&cursor=c1`, 200, page([second]));
    show(server);
    await shows(C.empty);
    const reasons = [...(root.querySelector('select[name="reason"]')?.children ?? [])];
    expect(reasons.map((option) => option.textContent)).toEqual([
      C.all,
      ...REPORT_REASONS.map(reasonLabel),
    ]);
    choose(2, "scam");
    await shows(C.more);
    click(button(C.more));
    await vi.waitFor(() => expect(articles()).toHaveLength(2));
  });

  it("begin with the open ones made for one reason, where the overview leads to them", async () => {
    const server = new FakeServer();
    const minors = summary({ reason: "minors" });
    server.answer("GET", `${API}/reports?state=open&reason=minors`, 200, page([minors]));
    server.answer("GET", `${API}/reports?state=open`, 200, page([]));
    show(server, { about: "minors" });
    await shows(` · ${reasonLabel("minors")}`);
    expect(root.querySelector<HTMLInputElement>("form.add input")?.value).toBe("");
    expect([...root.querySelectorAll("select")].map((s) => s.value)).toEqual([
      "open",
      "",
      "minors",
    ]);
    choose(2, "");
    await shows(C.empty);
  });

  it("say what failed, and leave the page when the session has ended", async () => {
    const server = new FakeServer();
    server.answer("GET", `${API}/reports?state=open`, 500, { errcode: "M_UNKNOWN" });
    show(server);
    await shows(NOTICES.unknown);

    const ended = vi.fn();
    const other = new FakeServer();
    other.answer("GET", `${API}/reports?state=open`, 401, { errcode: "M_UNKNOWN_TOKEN" });
    render(null, root);
    show(other, { onSessionEnded: ended });
    await vi.waitFor(() => expect(ended).toHaveBeenCalledOnce());
  });
});

describe("the page about an account or a community", () => {
  const MALLORY = "@mallory:hs2.usir.test";
  const ABOUT = `${API}/reports?about=%40mallory%3Ahs2.usir.test`;

  it("lists all the reports about it, and the open ones once that is taken away", async () => {
    const server = new FakeServer();
    const done = summary({ report_id: OTHER_ID, state: "resolved", reason: "scam" });
    server.answer("GET", ABOUT, 200, page([summary(), done]));
    server.answer(
      "GET",
      `${API}/reports?state=open&about=%40mallory%3Ahs2.usir.test`,
      200,
      page([summary()]),
    );
    server.answer("GET", `${API}/reports?state=open`, 200, page([]));
    show(server, { about: MALLORY });
    await shows(` · ${reasonLabel("scam")}`);
    expect(articles()).toHaveLength(2);
    expect(root.textContent).toContain(R.onlyAbout(MALLORY));
    expect(root.querySelector<HTMLInputElement>("form.add input")?.value).toBe("");

    choose(0, "open");
    await vi.waitFor(() => expect(articles()).toHaveLength(1));
    click(button(C.showAll));
    await shows(C.empty);
    expect(root.textContent).not.toContain(R.onlyAbout(MALLORY));
    expect(root.querySelectorAll("select")[0]?.value).toBe("open");
  });

  it("keeps to it while it reads on, and after a report was looked up", async () => {
    const server = new FakeServer();
    server.answer("GET", ABOUT, 200, page([summary()], "c1"));
    const second = summary({ report_id: OTHER_ID, reason: "scam" });
    server.answer("GET", `${ABOUT}&cursor=c1`, 200, page([second]));
    server.answer("GET", REPORT, 200, { v: 1, report: report() });
    show(server, { about: MALLORY });
    await shows(C.more);
    click(button(C.more));
    await shows(` · ${reasonLabel("scam")}`);
    type(root.querySelector("form.add input"), ID);
    click(button(R.find));
    await shows(R.id(ID));
    click(button(R.backToList));
    await shows(R.onlyAbout(MALLORY));
    await called(server, "GET", ABOUT, 2);
  });
});

describe("the page about one report", () => {
  it("opens it at once, and asks for the list only when the operator goes back to it", async () => {
    const server = new FakeServer();
    server.answer("GET", REPORT, 200, { v: 1, report: report() });
    server.answer("GET", `${API}/reports?state=open`, 200, page([]));
    show(server, { about: ID });
    expect(root.textContent).toContain(C.loading);
    await shows(R.id(ID));
    expect(root.textContent).not.toContain(C.loading);
    expect(articles()).toHaveLength(1);
    expect(root.querySelector<HTMLInputElement>("form.add input")?.value).toBe(ID);
    expect(server.callsTo("GET", REPORT)).toHaveLength(1);
    expect(server.callsTo("GET", `${API}/reports?state=open`)).toHaveLength(0);
    click(button(R.backToList));
    await shows(C.empty);
  });

  it("says when it is not there, with the list", async () => {
    const server = new FakeServer();
    server.answer("GET", REPORT, 404, { errcode: "USIR_GOVERNANCE_REPORT_NOT_FOUND" });
    server.answer("GET", `${API}/reports?state=open`, 200, page([summary({ reason: "scam" })]));
    show(server, { about: ID });
    await shows(R.unknownId);
    await shows(` · ${reasonLabel("scam")}`);
    expect(root.textContent).not.toContain(C.loading);
  });
});

describe("looking a report up by its number", () => {
  /** Types a number into the form above the list and asks for it. */
  function lookUp(id: string): void {
    type(root.querySelector("form.add input"), id);
    click(button(R.find));
  }

  it("shows it with its details, and then the list again as it was", async () => {
    const server = new FakeServer();
    server.answer("GET", `${API}/reports?state=open`, 200, page([]));
    const other = summary({ report_id: OTHER_ID, reason: "scam", state: "resolved" });
    server.answer("GET", `${API}/reports?state=resolved`, 200, page([other]));
    server.answer("GET", REPORT, 200, { v: 1, report: report() });
    show(server);
    await shows(C.empty);
    choose(0, "resolved");
    await shows(` · ${reasonLabel("scam")}`);

    lookUp(` ${ID}\n`);
    await shows(R.id(ID));
    expect(root.textContent).toContain(R.reporter("@alice:hs1.usir.test"));
    expect(articles()).toHaveLength(1);
    expect(root.textContent).not.toContain(reasonLabel("scam"));
    expect(server.callsTo("GET", REPORT)).toHaveLength(1);

    click(button(R.backToList));
    await shows(` · ${reasonLabel("scam")}`);
    expect(root.textContent).not.toContain(R.id(ID));
    await called(server, "GET", `${API}/reports?state=resolved`, 2);
  });

  it("asks the server for nothing that is no number", async () => {
    const server = new FakeServer();
    server.answer("GET", `${API}/reports?state=open`, 200, page([summary()]));
    server.answer("GET", REPORT, 200, { v: 1, report: report() });
    show(server);
    await shows(R.details);
    for (const wrong of [
      "",
      "42",
      ID.slice(0, -1),
      `${ID}a`,
      ID.toUpperCase(),
      `r_${"字".repeat(22)}`,
    ]) {
      lookUp(wrong);
      await shows(R.badId);
    }
    expect(server.calls.filter((call) => call.url.includes("r_"))).toHaveLength(0);
    // The list stays there.
    expect(articles()).toHaveLength(1);
    lookUp(ID);
    await shows(R.id(ID));
    expect(root.textContent).not.toContain(R.badId);
  });

  it("says when this server has no such report", async () => {
    const server = new FakeServer();
    server.answer("GET", `${API}/reports?state=open`, 200, page([summary()]));
    server.answer("GET", `${API}/reports/${OTHER_ID}`, 404, {
      errcode: "USIR_GOVERNANCE_REPORT_NOT_FOUND",
    });
    server.answer("GET", REPORT, 200, { v: 1, report: report() });
    show(server);
    await shows(R.details);
    lookUp(OTHER_ID);
    await shows(R.unknownId);
    expect(articles()).toHaveLength(1);

    // The next one takes the notice away, and one that fails the report.
    lookUp(ID);
    await shows(R.id(ID));
    expect(root.textContent).not.toContain(R.unknownId);
    lookUp(OTHER_ID);
    await shows(R.unknownId);
    expect(root.textContent).not.toContain(R.id(ID));
    expect(buttons()).not.toContain(R.backToList);
  });

  it("lets the operator deal with it there, and reads the list anew", async () => {
    const server = new FakeServer();
    server.answer("GET", `${API}/reports?state=open`, 200, page([summary()]));
    server.answer("GET", REPORT, 200, { v: 1, report: report() });
    const resolution = { outcome: "no_action" as const, ts: 1_765_000_500_000 };
    server.answer("PUT", `${REPORT}/resolution`, 200, {
      v: 1,
      report: report({ state: "resolved", resolution }),
    });
    show(server);
    await shows(R.details);
    lookUp(ID);
    await shows(R.id(ID));
    // What to do about it, as long as nobody has dealt with it.
    const { act: whatToDo } = ADVICE_TEXT.reasons.harassment;
    expect(root.querySelector(".advice")?.textContent).toContain(whatToDo);
    click(button(C.resolve));
    click(button(C.confirm));
    await shows(R.resolvedAt(formatTime(resolution.ts)));
    expect(root.querySelector(".advice")).toBeNull();
    expect(articles()[0]).toContain(` · ${C.resolved} · `);

    server.answer("GET", `${API}/reports?state=open`, 200, page([]));
    click(button(R.backToList));
    await shows(C.empty);
  });

  it("leaves the page when the session has ended", async () => {
    const server = new FakeServer();
    server.answer("GET", `${API}/reports?state=open`, 200, page([]));
    server.answer("GET", REPORT, 401, { errcode: "USIR_ADMIN_SESSION_INVALID" });
    const ended = vi.fn();
    show(server, { onSessionEnded: ended });
    await shows(C.empty);
    lookUp(ID);
    await vi.waitFor(() => expect(ended).toHaveBeenCalledOnce());
  });
});

describe("a report's details", () => {
  it("show the check results without content, and where the report went", async () => {
    const server = new FakeServer();
    server.answer("GET", `${API}/reports?state=open`, 200, page([summary()]));
    show(server);
    await details(server);
    expect(root.textContent).toContain(R.id(ID));
    expect(root.textContent).toContain(R.reporter("@alice:hs1.usir.test"));
    expect(root.textContent).toContain(`${C.comment}他在群里反复骚扰新成员`);
    expect(root.textContent).toContain(
      `${HANDED_OVER_KINDS.community_server} hs2.usir.test · ${HANDED_OVER_STATES.picked_up}`,
    );
    expect(root.textContent).toContain(
      `${HANDED_OVER_KINDS.directory} directory.usir.test · ${HANDED_OVER_STATES.pending}`,
    );
    expect(root.textContent).toContain(`${EVIDENCE_LABELS.verified} · ${C.checkedHere}`);
    expect(root.textContent).toContain(EVIDENCE_LABELS.unverified);
    expect(root.textContent).toContain(C.fromReported);
    expect(root.querySelector("blockquote.evidence, .evidence blockquote")).toBeNull();
    expect(server.callsTo("POST", `${REPORT}/decrypt`)).toHaveLength(0);
  });

  it("of an inbound report say where it came from, and never name a reporter", async () => {
    const server = new FakeServer();
    const inbound = summary({ origin: "inbound", from_server: "hs2.usir.test" });
    server.answer("GET", `${API}/reports?state=open`, 200, page([inbound]));
    show(server);
    const { reporter: _none, handed_over: _local, ...rest } = report(inbound);
    await shows(R.details);
    server.answer("GET", REPORT, 200, {
      v: 1,
      report: { ...rest, source_report_id: OTHER_ID },
    });
    click(button(R.details));
    await shows(R.sourceId(OTHER_ID));
    expect(articles()[0]).toContain(
      R.receivedFrom(formatTime(inbound.received_ts), "hs2.usir.test"),
    );
    expect(articles()[0]).toContain(R.inbound);
    expect(root.textContent).not.toContain(R.reporter(""));
    expect(root.textContent).not.toContain(R.reporterGone);
  });

  it("never pass off another server's word as a check of this one", async () => {
    const server = new FakeServer();
    const inbound = summary({
      origin: "inbound",
      from_server: "hs2.usir.test",
      evidence_count: 4,
      verified_count: 3,
      verified_here_count: 1,
    });
    server.answer("GET", `${API}/reports?state=open`, 200, page([inbound]));
    show(server);
    await shows(R.details);
    // The list says it too, before anyone opens the report.
    expect(articles()[0]).toContain(`${R.counts(4, 1)}${R.countsSaid(2, "hs2.usir.test")}`);
    expect(articles()[0]).toContain(R.listedSaid("hs2.usir.test"));
    const [message] = report().evidence;
    const evidence: EvidenceItem[] = [
      { ...(message as EvidenceItem), verified_by: "hs1.usir.test" },
      { ...(message as EvidenceItem), verified_by: "hs2.usir.test" },
      {
        type: "megolm",
        status: "failed",
        failure: "bad_mac",
        verified_by: "hs2.usir.test",
      },
      { type: "direct", status: "unverified", from: "reported" },
      { type: "room", status: "verified" }, // nobody named: not this server
    ];
    const { reporter: _none, handed_over: _local, ...rest } = report({ ...inbound, evidence });
    server.answer("GET", REPORT, 200, { v: 1, report: rest });
    click(button(R.details));
    await vi.waitFor(() => expect(root.querySelector(".evidence")).not.toBeNull());
    const found = [...root.querySelectorAll(".evidence > ol > li > .meta")].map((p) => ({
      text: p.textContent?.split(" · @")[0],
      strong: p.querySelector("strong")?.textContent,
    }));
    const said = (result: string) => `${C.said("hs2.usir.test", result)}（${C.notCheckedHere}）`;
    const { verified, failed, unverified } = EVIDENCE_LABELS;
    expect(found).toEqual([
      { text: `${verified} · ${C.checkedHere}`, strong: verified },
      { text: said(verified), strong: undefined },
      { text: said(`${failed}：${FAILURE_LABELS.bad_mac}`), strong: undefined },
      { text: `${unverified} · ${C.fromReported}`, strong: unverified },
      { text: said(verified), strong: undefined },
    ]);
  });

  it("say that the room of a private chat is gone, once the retention period is over", async () => {
    const target = { kind: "dm" as const, user_id: "@mallory:hs1.usir.test" };
    for (const origin of ["local", "inbound"] as const) {
      const server = new FakeServer();
      const listed = summary({ origin, from_server: `${origin}.example`, target });
      server.answer("GET", `${API}/reports?state=open`, 200, page([listed]));
      render(null, root);
      show(server);
      await shows(R.details);
      expect(root.querySelector("article .ids")?.textContent).toBe(R.reportedUser(target.user_id));
      const { reporter: _deleted, comment: _too, ...rest } = report(listed);
      server.answer("GET", REPORT, 200, { v: 1, report: rest });
      click(button(R.details));
      await shows(R.roomGone);
      expect(root.textContent?.includes(R.reporterGone)).toBe(origin === "local");
    }
  });

  it("say nothing that is not so of the report", async () => {
    const server = new FakeServer();
    const target = { kind: "dm" as const, user_id: "@mallory:hs1.usir.test", room_id: ROOM };
    const { comment: _none, ...bare } = report({ target, evidence: [] });
    server.answer("GET", `${API}/reports?state=open`, 200, page([summary({ target })]));
    show(server);
    await details(server, bare);
    for (const other of [R.roomGone, R.noContent, C.comment, "undefined"]) {
      expect(root.textContent).not.toContain(other);
    }
    expect(buttons()).toContain(C.resolve);
    for (const other of [C.reopen, R.showContent]) {
      expect(buttons()).not.toContain(other);
    }
  });

  it("say that the reporter was deleted, once the retention period is over", async () => {
    const server = new FakeServer();
    server.answer("GET", `${API}/reports?state=open`, 200, page([summary()]));
    show(server);
    const { reporter: _deleted, comment: _too, ...rest } = report();
    await shows(R.details);
    server.answer("GET", REPORT, 200, { v: 1, report: rest });
    click(button(R.details));
    await shows(R.reporterGone);
    expect(root.textContent).not.toContain(R.reporter(""));
    expect(root.textContent).not.toContain(C.comment);
    expect(root.textContent).not.toContain(R.roomGone);
  });

  it("show the content of the evidence only after the operator confirms", async () => {
    const server = new FakeServer();
    server.answer("GET", `${API}/reports?state=open`, 200, page([summary()]));
    server.answer("POST", `${REPORT}/decrypt`, 200, {
      v: 1,
      evidence: [
        {
          ...report().evidence[0],
          event_type: "m.room.message",
          content: { msgtype: "m.text", body: "新来的都滚出去" },
        },
        { type: "direct", status: "unverified", from: "reported", content: { body: "私下说的" } },
      ],
    });
    show(server);
    await details(server);
    click(button(R.showContent));
    await shows(R.contentHint);
    expect(server.callsTo("POST", `${REPORT}/decrypt`)).toHaveLength(0);
    server.answer("GET", REPORT, 200, {
      v: 1,
      report: report({ evidence_viewed_ts: 1_765_000_500_000 }),
    });
    click(button(R.showNow));
    expect(await called(server, "POST", `${REPORT}/decrypt`)).toEqual({ v: 1 });
    await shows("新来的都滚出去");
    expect(root.textContent).toContain("私下说的");
    expect(root.querySelector(".evidence pre")?.textContent).toContain('"msgtype": "m.text"');
    await called(server, "GET", REPORT, 2);
    await shows(R.viewed(formatTime(1_765_000_500_000)));
    expect(buttons()).not.toContain(R.showContent);
  });

  it("say what failed, and work the next time", async () => {
    const server = new FakeServer();
    server.answer("GET", `${API}/reports?state=open`, 200, page([summary()]));
    const fails = { errcode: "M_UNKNOWN" };
    const failures = () =>
      [...root.querySelectorAll("article.entry [role=alert]")].map((notice) => notice.textContent);
    const failed = () => vi.waitFor(() => expect(failures()).toEqual([NOTICES.unknown]));
    show(server);
    await vi.waitFor(() => expect(buttons()).toContain(R.details));

    server.answer("GET", REPORT, 500, fails);
    click(button(R.details));
    await failed();
    expect(root.textContent).not.toContain(C.loading);
    click(button(R.hideDetails));
    expect(failures()).toEqual([]);
    const resolution = { outcome: "no_action", ts: 1_765_000_900_000 } as const;
    await details(server, report({ state: "resolved", resolution }));
    expect(failures()).toEqual([]);

    server.answer("POST", `${REPORT}/decrypt`, 500, fails);
    click(button(R.showContent));
    click(button(R.showNow));
    await failed();
    // The content comes, and only the report with the time of this look at it does not.
    const evidence = [{ ...report().evidence[0], content: { body: "新来的都滚出去" } }];
    server.answer("POST", `${REPORT}/decrypt`, 200, { v: 1, evidence });
    server.answer("GET", REPORT, 500, fails);
    click(button(R.showNow));
    await shows("新来的都滚出去");
    await failed();

    server.answer("DELETE", `${REPORT}/resolution`, 500, fails);
    click(button(C.reopen));
    expect(failures()).toEqual([]);
    await failed();
    server.answer("DELETE", `${REPORT}/resolution`, 200, { v: 1, report: report() });
    click(button(C.reopen));
    await vi.waitFor(() => expect(buttons()).toContain(C.resolve));
    expect(failures()).toEqual([]);
  });

  it("let the operator look at a file in the message, on a request of its own", async () => {
    const server = new FakeServer();
    server.answer("GET", `${API}/reports?state=open`, 200, page([summary()]));
    const content = { msgtype: "m.image", body: "cat.jpg", url: "mxc://hs2.usir.test/Picture" };
    server.answer("POST", `${REPORT}/decrypt`, 200, {
      v: 1,
      evidence: [{ ...report().evidence[0], event_type: "m.room.message", content }],
    });
    const ended = vi.fn();
    show(server, { onSessionEnded: ended });
    await details(server);
    click(button(R.showContent));
    click(button(R.showNow));
    await shows(F.inMessage(1));
    const view = `${API}/media/hs2.usir.test/Picture/view`;
    expect(server.callsTo("POST", view)).toHaveLength(0);
    server.answer("POST", view, 401, { errcode: "M_MISSING_TOKEN" });
    click(button(F.show));
    expect(await called(server, "POST", view)).toEqual({ v: 1, report_id: summary().report_id });
    await vi.waitFor(() => expect(ended).toHaveBeenCalledTimes(1));
  });

  it("forget the content once closed", async () => {
    const server = new FakeServer();
    server.answer("GET", `${API}/reports?state=open`, 200, page([summary()]));
    server.answer("POST", `${REPORT}/decrypt`, 200, {
      v: 1,
      evidence: [{ ...report().evidence[0], content: { body: "只看一次" } }],
    });
    show(server);
    await details(server);
    click(button(R.showContent));
    click(button(R.showNow));
    await shows("只看一次");
    click(button(R.hideDetails));
    expect(root.textContent).not.toContain("只看一次");
    click(button(R.details));
    await shows(R.handedOver);
    expect(root.textContent).not.toContain("只看一次");
    expect(buttons()).toContain(R.showContent);
  });

  it("show an edited message as it was before and after", async () => {
    const server = new FakeServer();
    server.answer("GET", `${API}/reports?state=open`, 200, page([summary()]));
    const [message] = report().evidence;
    const edited = (relation: unknown, content: unknown) => ({
      msgtype: "m.text",
      body: "* 改后的话",
      "m.new_content": content,
      "m.relates_to": relation,
    });
    const replaces = { rel_type: "m.replace", event_id: "$original" };
    server.answer("POST", `${REPORT}/decrypt`, 200, {
      v: 1,
      evidence: [
        { ...message, event_id: "$original", content: { msgtype: "m.text", body: "原来的话" } },
        { ...message, event_id: "$edit", content: edited(replaces, { body: "改后的话" }) },
        // An edit without the new content, and relations that are no edit.
        { ...message, event_id: "$bare", content: edited(replaces, null) },
        ...[null, "m.replace", [], { rel_type: "m.replace" }, { rel_type: "m.thread" }].map(
          (relation, n) => ({
            ...message,
            event_id: `$other${n}`,
            content: edited(relation, { body: "不是编辑" }),
          }),
        ),
      ],
    });
    show(server);
    await details(server);
    click(button(R.showContent));
    click(button(R.showNow));
    await shows("原来的话");
    const items = [...root.querySelectorAll(".evidence > ol > li")].map((item) => ({
      text: item.querySelector("blockquote")?.textContent,
      edit: item.textContent?.includes(`${C.editOf}$original`),
    }));
    expect(items).toEqual([
      { text: "原来的话", edit: false },
      { text: "改后的话", edit: true },
      { text: "* 改后的话", edit: true },
      ...Array(5).fill({ text: "* 改后的话", edit: false }),
    ]);
  });

  it("say in words why a check failed", async () => {
    const server = new FakeServer();
    server.answer("GET", `${API}/reports?state=open`, 200, page([summary()]));
    show(server);
    const evidence = ["bad_mac", "message_size", "a_new_word"].map((failure) => ({
      type: "megolm" as const,
      status: "failed" as const,
      failure,
    }));
    await details(server, report({ evidence }));
    const items = [...root.querySelectorAll(".evidence > ol > li")].map((li) => li.textContent);
    expect(items).toEqual([
      `核对失败：${FAILURE_LABELS.bad_mac} · ${C.checkedHere}`,
      `核对失败：${FAILURE_LABELS.message_} · ${C.checkedHere}`,
      `核对失败：a_new_word · ${C.checkedHere}`,
    ]);
  });

  it("have words for every failure the contract names", () => {
    const read = (file: string) =>
      readFileSync(resolve(import.meta.dirname, "../../../contracts", file), "utf8");
    const { checks } = JSON.parse(read("testvectors/report/megolm-evidence.json")) as {
      checks: { result: { failure?: string } }[];
    };
    const failures = new Set(checks.flatMap(({ result }) => result.failure ?? []));
    expect(failures.size).toBeGreaterThan(10);
    for (const word of ["redacted", "encrypted", "not_encrypted", ...failures]) {
      expect(failureLabel(word), word).not.toBe(word);
    }
    const contract = read("http/public-governance.yaml");
    for (const word of Object.keys(FAILURE_LABELS)) {
      expect(contract).toMatch(new RegExp(`[ ]${word}[:,\\s]`));
    }
  });

  it("say when there is no content to show", async () => {
    const server = new FakeServer();
    server.answer("GET", `${API}/reports?state=open`, 200, page([summary()]));
    server.answer("POST", `${REPORT}/decrypt`, 200, { v: 1, evidence: report().evidence });
    show(server);
    await details(server);
    click(button(R.showContent));
    click(button(R.showNow));
    await shows(R.noContent);
  });

  it("render what reporters and senders wrote as text", async () => {
    const server = new FakeServer();
    server.answer("GET", `${API}/reports?state=open`, 200, page([summary()]));
    server.answer("POST", `${REPORT}/decrypt`, 200, {
      v: 1,
      evidence: [
        {
          ...report().evidence[0],
          content: { body: '<img src="x" onerror="alert(1)">', formatted_body: "<b>粗</b>" },
        },
      ],
    });
    show(server);
    await details(server, report({ comment: "<script>alert(2)</script>" }));
    click(button(R.showContent));
    click(button(R.showNow));
    await shows('<img src="x" onerror="alert(1)">');
    expect(root.textContent).toContain("<script>alert(2)</script>");
    expect(root.querySelector("img, script, b")).toBeNull();
  });

  it("show what the reporter wrote apart from the page's own words", async () => {
    const server = new FakeServer();
    server.answer("GET", `${API}/reports?state=open`, 200, page([summary()]));
    show(server);
    await details(server, report({ comment: "骂人\n\u202E：了过理处" }));
    const words = [...root.querySelectorAll("blockquote bdi")].map((item) => item.textContent);
    expect(words).toEqual(["骂人\n[U+202E]：了过理处"]);
  });
});

describe("what a report is about", () => {
  const COMMUNITY = `${API}/communities/${encodeURIComponent(SPACE)}`;
  const MALLORY = "@mallory:hs1.usir.test";
  const OWNER = "@owner:hs1.usir.test";
  const [message] = report().evidence;

  /** A report of this server's community, which it knows, with the messages of MALLORY. */
  function here(server: FakeServer) {
    const target = {
      kind: "community" as const,
      community: { server_name: "hs1.usir.test", space_id: SPACE },
    };
    const evidence = [1, 2].map(() => ({ ...(message as EvidenceItem), sender: MALLORY }));
    server.answer("GET", REPORT, 200, { v: 1, report: report({ target, evidence }) });
    server.answer("GET", COMMUNITY, 200, {
      v: 1,
      community: {
        space_id: SPACE,
        server_name: "hs1.usir.test",
        local: true,
        state: "active",
        listed: false,
        blocked: false,
        name: "转卖群",
        owner: OWNER,
        member_count: 12,
        local_member_count: 12,
      },
    });
  }

  /** The buttons that lead on, as ID and what it has to do with the report. */
  const leads = () => {
    const row = [...root.querySelectorAll(".details > .actions")].find((actions) =>
      actions.textContent?.startsWith(R.goTo),
    );
    return [...(row?.querySelectorAll("button") ?? [])];
  };
  const labels = () => leads().map((lead) => lead.textContent);

  it("is a community that it names, with what was reported of it before", async () => {
    const server = new FakeServer();
    here(server);
    const about = new URLSearchParams({ about: SPACE });
    server.answer("GET", `${API}/reports?${about}`, 200, page([summary(), summary()]));
    show(server, { about: ID });
    await shows("转卖群");
    expect(root.textContent).toContain(S.members(12, 12));
    expect(root.textContent).toContain(S.owner(OWNER));
    await shows(S.reports + S.count(2, false));
    click(button(S.look));
    expect(went).toHaveBeenLastCalledWith("reports", SPACE, ID);
  });

  it("leads to the community, its owner and who sent the messages, and back to it", async () => {
    const server = new FakeServer();
    here(server);
    show(server, { about: ID });
    await shows("转卖群");
    expect(labels()).toEqual([
      R.goToCommunity,
      R.goToAccount(MALLORY) + C.aside(R.hasSent(2)),
      R.goToAccount(OWNER) + C.aside(R.isOwner),
    ]);
    const to = [
      ["communities", SPACE],
      ["accounts", MALLORY],
      ["accounts", OWNER],
    ];
    for (const [n, [page, about]] of to.entries()) {
      click(leads()[n]);
      expect(went).toHaveBeenLastCalledWith(page, about, ID);
    }
  });

  it("leads to the other server, whether or not anybody here knows the community", async () => {
    const server = new FakeServer();
    server.answer("GET", REPORT, 200, { v: 1, report: report() });
    show(server, { about: ID });
    await shows(S.unknown);
    expect(labels()).toEqual([R.goToCommunity, R.goToServer("hs2.usir.test")]);
    click(leads()[1]);
    expect(went).toHaveBeenLastCalledWith("servers", "hs2.usir.test", ID);

    // It failed: that is no word on whether the community is known.
    render(null, root);
    server.answer("GET", COMMUNITY, 500, { errcode: "M_UNKNOWN" });
    show(server, { about: ID });
    await shows(R.id(ID));
    await called(server, "GET", COMMUNITY, 2);
    await vi.waitFor(() => expect(labels()).toHaveLength(2));
    expect(root.textContent).not.toContain(S.unknown);
  });

  it("is a community as it was when the report came in, too", async () => {
    const before = {
      name: "官方客服",
      description: "退款找我们",
      avatar: "mxc://hs2.usir.test/Logo",
    };
    for (const community of [200, 404]) {
      const server = new FakeServer();
      if (community === 200) {
        here(server);
      } else {
        server.answer("GET", COMMUNITY, 404, { errcode: "USIR_COMMUNITY_NOT_FOUND" });
      }
      const target = {
        kind: "community" as const,
        community: { server_name: "hs1.usir.test", space_id: SPACE },
      };
      const answer = report({ target, evidence: [], community_before: before });
      server.answer("GET", REPORT, 200, { v: 1, report: answer });
      show(server, { about: ID });
      await shows(community === 200 ? "转卖群" : S.unknown);
      const then = root.querySelector(".then");
      expect(then?.querySelector("p")?.textContent).toBe(`${R.communityThen}官方客服`);
      expect(then?.querySelector("blockquote")?.textContent).toBe("退款找我们");
      click([...(then?.querySelectorAll("button") ?? [])][0]);
      expect(await called(server, "POST", `${API}/media/hs2.usir.test/Logo/view`)).toEqual({
        v: 1,
        report_id: ID,
      });
      act(() => render(null, root));
    }
  });

  it("is an account in a private chat, and asks for no community", async () => {
    const server = new FakeServer();
    const target = { kind: "dm" as const, room_id: ROOM, user_id: MALLORY };
    server.answer("GET", REPORT, 200, { v: 1, report: report({ target, evidence: [] }) });
    const about = `${API}/reports?about=%40mallory%3Ahs1.usir.test`;
    server.answer("GET", about, 200, page([summary()]));
    show(server, { about: ID });
    await shows(S.reports + S.onlyThis);
    expect(labels()).toEqual([R.goToAccount(MALLORY) + C.aside(R.isReported)]);
    expect(server.calls.filter(({ url }) => url.includes("/communities/"))).toEqual([]);
    expect(root.textContent).not.toContain(R.people);
  });

  /** What the page says of the people, of what was before and of the messages, in its order. */
  const parts = () =>
    [...root.querySelectorAll(".people, .before, .evidence")].map(({ className }) => className);

  it("is somebody with a name, in a private chat: that comes first", async () => {
    const server = new FakeServer();
    const target = { kind: "dm" as const, room_id: ROOM, user_id: MALLORY };
    const people = [{ user_id: MALLORY, name: "官方客服", avatar: "mxc://hs1.usir.test/Logo" }];
    server.answer("GET", REPORT, 200, { v: 1, report: report({ target, evidence: [], people }) });
    show(server, { about: ID });
    await shows(R.people);
    expect(parts()).toEqual(["people", "before"]);
    expect(root.querySelector(".people")?.textContent).toContain(`官方客服 ${MALLORY}`);
    expect(server.calls.filter(({ method }) => method === "POST")).toEqual([]);
    click(button(F.showPicture));
    expect(await called(server, "POST", `${API}/media/hs1.usir.test/Logo/view`)).toEqual({ v: 1 });
  });

  it("has the names of who sent the messages, above these and next to each ID", async () => {
    const server = new FakeServer();
    here(server);
    const evidence = [MALLORY, OWNER].map((sender) => ({ ...(message as EvidenceItem), sender }));
    const people = [{ user_id: MALLORY, name: `${"长".repeat(100)}尾` }];
    const target = {
      kind: "community" as const,
      community: { server_name: "hs1.usir.test", space_id: SPACE },
    };
    server.answer("GET", REPORT, 200, { v: 1, report: report({ target, evidence, people }) });
    show(server, { about: ID });
    await shows("转卖群");
    expect(parts()).toEqual(["before", "people", "evidence"]);
    expect(root.querySelector(".people")?.textContent).toContain(`长尾 ${MALLORY}`);
    const [first, second] = [...root.querySelectorAll(".evidence li > .meta")];
    expect(first?.textContent).toContain(
      `${MALLORY}${C.called[0]}${"长".repeat(80)}…${C.called[1]} · `,
    );
    expect(second?.textContent).toContain(`${OWNER} · `);
    expect(second?.querySelector(".nickname")).toBeNull();
  });
});

describe("resolving a report", () => {
  it("records the outcome and the note, and reopens", async () => {
    const server = new FakeServer();
    const next = summary({ report_id: OTHER_ID, reason: "spam" });
    server.answer("GET", `${API}/reports?state=open`, 200, page([summary(), next]));
    const second = () => root.querySelectorAll("article")[1]?.textContent;
    const resolved = report({
      state: "resolved",
      resolution: { outcome: "action_taken", note: "已暂停 mallory", ts: 1_765_000_900_000 },
    });
    server.answer("PUT", `${REPORT}/resolution`, 200, { v: 1, report: resolved });
    server.answer("DELETE", `${REPORT}/resolution`, 200, { v: 1, report: report() });
    show(server);
    await details(server);
    const untouched = second();
    expect(untouched).toContain(reasonLabel("spam"));
    click(button(C.resolve));
    await shows(R.resolveHint);
    const radios = root.querySelectorAll<HTMLInputElement>("input[type=radio]");
    expect([...radios].map((r) => r.value)).toEqual(["no_action", "action_taken", "invalid"]);
    click(radios[1]);
    type(root.querySelector("form.note-form textarea"), "  已暂停 mallory  ");
    click(root.querySelector<HTMLButtonElement>("form.note-form button[type=submit]"));
    expect(await called(server, "PUT", `${REPORT}/resolution`)).toEqual({
      v: 1,
      outcome: "action_taken",
      note: "已暂停 mallory",
    });
    await shows(C.note("已暂停 mallory"));
    expect(root.querySelector("form.note-form")).toBeNull();
    expect(root.querySelector(".resolution strong")?.textContent).toBe(OUTCOME_LABELS.action_taken);
    expect(root.querySelector("article .meta")?.textContent).toContain(C.resolved);
    expect(second()).toBe(untouched);
    click(button(C.reopen));
    await called(server, "DELETE", `${REPORT}/resolution`);
    await vi.waitFor(() => expect(buttons()).toContain(C.resolve));
    expect(root.querySelector(".resolution")).toBeNull();
  });

  // Of a report from another server, and once the retention is over, this server does not
  // know who reported.
  it.each([
    [true, R.resolveHint, R.resolveHintUntold],
    [false, R.resolveHintUntold, R.resolveHint],
  ])("says who learns the outcome: reporter known %s", async (known, said, unsaid) => {
    const server = new FakeServer();
    const { reporter: _, ...unnamed } = report();
    server.answer("GET", REPORT, 200, { v: 1, report: known ? report() : unnamed });
    show(server, { about: ID });
    await vi.waitFor(() => expect(buttons()).toContain(C.resolve));
    click(button(C.resolve));
    await shows(said);
    expect(root.textContent).not.toContain(unsaid);
  });

  it("sends no note when there is none", async () => {
    const server = new FakeServer();
    server.answer("GET", `${API}/reports?state=open`, 200, page([summary()]));
    server.answer("PUT", `${REPORT}/resolution`, 200, {
      v: 1,
      report: report({ state: "resolved", resolution: { outcome: "no_action", ts: 1 } }),
    });
    show(server);
    await details(server);
    click(button(C.resolve));
    click(root.querySelector<HTMLButtonElement>("form.note-form button[type=submit]"));
    expect(await called(server, "PUT", `${REPORT}/resolution`)).toEqual({
      v: 1,
      outcome: "no_action",
    });
  });

  it("says when another operator got there first", async () => {
    const server = new FakeServer();
    server.answer("GET", `${API}/reports?state=open`, 200, page([summary()]));
    server.answer("PUT", `${REPORT}/resolution`, 404, { errcode: "M_NOT_FOUND" });
    show(server);
    await details(server);
    click(button(C.resolve));
    click(root.querySelector<HTMLButtonElement>("form.note-form button[type=submit]"));
    await shows(ADMIN_TEXT.notKnown);
  });
});
