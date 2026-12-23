// SPDX-License-Identifier: AGPL-3.0-only
// The communities that are being closed, against a stand-in admin API: listed page by page
// with when each will be dissolved, and given back after a confirmation.
import { render } from "preact";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { AdminApi } from "../src/api.ts";
import { ClosingCommunities } from "../src/closing-communities.tsx";
import type { ClosingCommunity } from "../src/governance.ts";
import {
  COMMON_TEXT as C,
  formatTime,
  CLOSING_TEXT as L,
  COMMUNITY_TEXT as T,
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

describe("the communities that are being closed", () => {
  it("are listed a page at a time, with when each was closed and will be dissolved", async () => {
    const server = new FakeServer();
    server.answer("GET", CLOSING, 200, {
      v: 1,
      items: [closing(1, { name: "转卖\u202E群", note: "诈骗" })],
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
    expect(first?.textContent).toContain(C.note("诈骗"));

    page.click(page.button(C.more));
    await vi.waitFor(() => expect(page.entries()).toHaveLength(2));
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
