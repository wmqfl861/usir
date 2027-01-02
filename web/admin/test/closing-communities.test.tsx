// SPDX-License-Identifier: AGPL-3.0-only
// The communities that are being closed, against a stand-in admin API: listed page by page
// with when each will be dissolved and what its owner is told, and given back after a
// confirmation.
import { render } from "preact";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { AdminApi } from "../src/api.ts";
import { ClosingCommunities } from "../src/closing-communities.tsx";
import type { ClosingCommunity } from "../src/governance.ts";
import {
  COMMON_TEXT as C,
  formatTime,
  CLOSING_TEXT as L,
  reasonLabel,
  COMMUNITY_TEXT as T,
  TOLD_TEXT,
} from "../src/strings.ts";
import { called, dom } from "./dom.ts";
import { FakeServer } from "./fake.ts";

const API = "/_usir/admin/v1";
const CLOSING = `${API}/closing_communities`;
const NOW = 1_765_000_000_000;
const DAY = 86_400_000;
const space = (n: number) => `!${String(n).repeat(43)}`;
const closure = (n: number) => `${API}/communities/${encodeURIComponent(space(n))}/closure`;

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

function show(server: FakeServer, { onSessionEnded = () => {}, onReopened = () => {} } = {}) {
  render(
    <ClosingCommunities
      api={new AdminApi(server.fetch)}
      onSessionEnded={onSessionEnded}
      onReopened={onReopened}
    />,
    root,
  );
}

const closing = (n: number, more: Partial<ClosingCommunity> = {}): ClosingCommunity => ({
  space_id: space(n),
  closed_ts: NOW,
  dissolves_ts: NOW + n * DAY,
  ...more,
});

const TOLD = { reason: "scam", message: "转卖别人的账号。\n申诉请写信到 ops@example.org" };

const notes = (entry: Element | undefined) =>
  [...(entry?.querySelectorAll(".note") ?? [])].map((note) => note.textContent);

describe("the communities that are being closed", () => {
  it("are listed a page at a time, with when each was closed and will be dissolved", async () => {
    const server = new FakeServer();
    server.answer("GET", CLOSING, 200, {
      v: 1,
      items: [closing(1, { name: "转卖\u202E群", note: "诈骗", told: TOLD })],
      next_cursor: "c1",
    });
    server.answer("GET", `${CLOSING}?cursor=c1`, 200, { v: 1, items: [closing(2)] });
    show(server);

    await page.shows("诈骗");
    expect(root.textContent).toContain(L.hint);
    const [first] = page.entries();
    expect(first?.querySelector("h3")?.textContent).toBe("转卖[U+202E]群");
    expect(first?.querySelector(".ids")?.textContent).toBe(space(1));
    expect(first?.textContent).toContain(L.closedAt(formatTime(NOW)));
    expect(first?.textContent).toContain(L.dissolvesAt(formatTime(NOW + DAY)));
    expect(notes(first)).toEqual([
      TOLD_TEXT.community.why(reasonLabel("scam")),
      TOLD_TEXT.community.words(TOLD.message),
      C.note("诈骗"),
    ]);
    expect(first?.textContent).not.toContain(TOLD_TEXT.community.nothing);

    page.click(page.button(C.more));
    await vi.waitFor(() => expect(page.entries()).toHaveLength(2));
    expect(page.entries()[1]?.textContent).toContain(TOLD_TEXT.community.nothing);
    // Without a name the space ID stands for it, once.
    expect(page.entries()[1]?.querySelector("h3")?.textContent).toBe(space(2));
    expect(page.entries()[1]?.querySelector(".ids")).toBeNull();
    expect(page.buttons()).not.toContain(C.more);
  });

  it("are given back once the operator confirms it", async () => {
    const server = new FakeServer();
    server.answer("GET", CLOSING, 200, { v: 1, items: [closing(1), closing(2)] });
    server.answer("DELETE", closure(1), 200, { v: 1 });
    const reopened = vi.fn();
    show(server, { onReopened: reopened });
    await page.shows(space(1));

    page.click(page.button(T.reopen, page.entries()[0]));
    expect(page.entries()[0]?.querySelector(".confirm")?.textContent).toBe(L.reopenHint);
    page.click(page.button(C.cancel, page.entries()[0]));
    expect(page.entries()[0]?.querySelector(".confirm")).toBeNull();
    page.click(page.button(T.reopen, page.entries()[0]));
    expect(server.callsTo("DELETE", closure(1))).toEqual([]);
    page.click(page.button(T.reopen, page.entries()[0]));

    await called(server, "DELETE", closure(1));
    await vi.waitFor(() => expect(page.entries()).toHaveLength(1));
    expect(page.entries()[0]?.textContent).toContain(space(2));
    expect(reopened).toHaveBeenCalledExactlyOnceWith(space(1));
  });

  it("change what the owner is told and the note, and nothing else", async () => {
    const server = new FakeServer();
    const items = [closing(1, { note: "三个人举报", told: { reason: "spam" } }), closing(2)];
    server.answer("GET", CLOSING, 200, { v: 1, items });
    server.queue(
      "PUT",
      closure(1),
      { status: 503, body: { errcode: "M_UNKNOWN" } },
      { status: 200, body: { v: 1, community: closing(1, { told: TOLD }) } },
    );
    const reopened = vi.fn();
    show(server, { onReopened: reopened });
    await page.shows(space(1));
    const entry = () => page.entries()[0] as HTMLElement;

    page.click(page.button(L.editNote, entry()));
    expect(entry().textContent).toContain(TOLD_TEXT.community.hint);
    // Nothing is dissolved by this, so nothing has to be confirmed.
    expect(entry().querySelector(".confirm, .confirm-input")).toBeNull();
    const reason = entry().querySelector("select[name=reason]") as HTMLSelectElement;
    const message = entry().querySelector("textarea[name=message]") as HTMLTextAreaElement;
    const note = entry().querySelector("textarea[name=note]") as HTMLTextAreaElement;
    expect([reason.value, message.value, note.value]).toEqual(["spam", "", "三个人举报"]);
    page.choose(reason, TOLD.reason);
    page.type(message, ` ${TOLD.message}\n`);
    page.type(note, " ");
    page.submit(entry().querySelector("form"));

    // What was typed is still there when it could not be stored.
    await vi.waitFor(() => expect(entry().querySelector(".notice")).not.toBeNull());
    expect(message.value).toContain(TOLD.message);
    page.submit(entry().querySelector("form"));
    await vi.waitFor(() => expect(entry().querySelector("form")).toBeNull());
    const sent = server.callsTo("PUT", closure(1)).map((call) => call.body);
    expect(sent).toEqual([
      { v: 1, told: TOLD },
      { v: 1, told: TOLD },
    ]);
    expect(entry().querySelector(".notice")).toBeNull();
    expect(notes(entry())).toEqual([
      TOLD_TEXT.community.why(reasonLabel("scam")),
      TOLD_TEXT.community.words(TOLD.message),
    ]);
    expect(page.entries().map((e) => e.querySelector("h3")?.textContent)).toEqual([
      space(1),
      space(2),
    ]);
    expect(reopened).not.toHaveBeenCalled();
  });

  it("are not closed again by a change of what is written", async () => {
    const server = new FakeServer();
    server.answer("GET", CLOSING, 200, { v: 1, items: [closing(1)] });
    server.answer("PUT", closure(1), 404, { errcode: "M_NOT_FOUND" });
    show(server);
    await page.shows(space(1));
    page.click(page.button(L.editNote));
    page.submit(root.querySelector("form"));
    await page.shows(L.notClosing);
    expect(server.callsTo("POST", closure(1))).toEqual([]);
  });

  it("say when it is too late to give one back", async () => {
    const server = new FakeServer();
    server.answer("GET", CLOSING, 200, { v: 1, items: [closing(1)] });
    server.queue(
      "DELETE",
      closure(1),
      { status: 404, body: { errcode: "M_NOT_FOUND" } },
      { status: 410, body: { errcode: "USIR_COMMUNITY_DISSOLVED" } },
    );
    show(server);
    await page.shows(space(1));
    page.click(page.button(T.reopen));
    page.click(page.button(T.reopen));
    await page.shows(L.notClosing);
    page.click(page.button(T.reopen));
    await page.shows(T.dissolved);
    expect(page.entries()).toHaveLength(1);
  });

  it("are read again on demand, and say when there are none or they cannot be read", async () => {
    const server = new FakeServer();
    server.failNetwork("GET", CLOSING);
    show(server);
    await vi.waitFor(() => expect(root.querySelector(".notice")).not.toBeNull());
    expect(root.textContent).not.toContain(C.empty);
    server.answer("GET", CLOSING, 200, { v: 1, items: [] });
    page.click(page.button(C.reload));
    await page.shows(C.empty);
    expect(root.querySelector(".notice")).toBeNull();
  });

  it("leave the page when the backend session has ended", async () => {
    const server = new FakeServer();
    server.answer("GET", CLOSING, 401, { errcode: "USIR_ADMIN_SESSION_INVALID" });
    const ended = vi.fn();
    show(server, { onSessionEnded: ended });
    await vi.waitFor(() => expect(ended).toHaveBeenCalledOnce());
  });
});
