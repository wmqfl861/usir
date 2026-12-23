// SPDX-License-Identifier: AGPL-3.0-only
// The communities page against a stand-in admin API and directory: closing only with the
// space ID typed again, and what is being closed; blocking, the list of blocked communities,
// and delisting in the directory only where this backend manages it.
import { render } from "preact";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { AdminApi } from "../src/api.ts";
import { CommunitiesPage } from "../src/community-pages.tsx";
import { DirectoryApi } from "../src/directory.ts";
import type { BlockedCommunity, ClosingCommunity } from "../src/governance.ts";
import {
  COMMON_TEXT as C,
  DIRECTORY_TEXT,
  formatTime,
  COMMUNITY_TEXT as T,
} from "../src/strings.ts";
import { called, defined, dom, type Overrides } from "./dom.ts";
import { FakeServer } from "./fake.ts";

const API = "/_usir/admin/v1";
const ASSERTION = `${API}/directory_assertion`;
const DIRECTORY = "https://directory.usir.test";
const SPACE = `!${"s".repeat(43)}`;
const OTHER = `!${"o".repeat(43)}`;
const SPACE_PATH = encodeURIComponent(SPACE);
const BLOCKED = `GET ${API}/blocked_communities`;
const LISTED = `GET ${API}/listed_communities?problems=true`;
const CLOSING = `GET ${API}/closing_communities`;
const NOW = 1_765_000_000_000;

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

function show(server: FakeServer, { hasDirectory = false, onSessionEnded = () => {} } = {}) {
  if (hasDirectory) {
    server.answer("POST", ASSERTION, 200, {
      v: 1,
      assertion: "tok",
      expires_ts: Date.now() + 5 * 60_000,
      directory_url: DIRECTORY,
    });
  }
  const api = new AdminApi(server.fetch);
  render(
    <CommunitiesPage
      api={api}
      directory={new DirectoryApi(api, server.fetch)}
      hasDirectory={hasDirectory}
      onSessionEnded={onSessionEnded}
    />,
    root,
  );
}

function blocked(overrides: Overrides<BlockedCommunity> = {}): BlockedCommunity {
  return defined<BlockedCommunity>({
    space_id: SPACE,
    server_name: "hs2.usir.test",
    name: "转卖群",
    note: "诈骗",
    blocked_ts: NOW,
    ...overrides,
  });
}

/** The list of blocked communities; none is being closed. */
function listing(server: FakeServer, items: BlockedCommunity[], next?: string) {
  server.answer("GET", `${API}/closing_communities`, 200, { v: 1, items: [] });
  server.answer(
    "GET",
    `${API}/blocked_communities`,
    200,
    next === undefined ? { v: 1, items } : { v: 1, items, next_cursor: next },
  );
}

/** Everything the page asked for, sorted. */
const asked = (server: FakeServer) => server.calls.map((c) => `${c.method} ${c.url}`).sort();

/** Gives SPACE (or another ID) to the first form and waits for its panel. */
function pick(spaceId: string = SPACE) {
  page.type(root.querySelector("form.add input"), ` ${spaceId} `);
  page.submit(root.querySelector("form.add"));
}

function panel(): HTMLElement {
  const found = root.querySelectorAll("section")[0]?.querySelector<HTMLElement>("article.entry");
  if (found === null || found === undefined) {
    throw new Error("no community picked");
  }
  return found;
}

/** The entries of the list of blocked communities. */
function listed(): HTMLElement[] {
  return [
    ...root.querySelectorAll<HTMLElement>(
      "section:not(.listed, .closing) ul.entries article.entry",
    ),
  ];
}

describe("closing and blocking a community", () => {
  it("asks nothing for what is no space ID", async () => {
    const server = new FakeServer();
    listing(server, []);
    show(server);
    await page.shows(C.empty);

    for (const bad of ["s".repeat(10), "#room:hs1.usir.test", `!${"a".repeat(255)}`, "! x"]) {
      pick(bad);
      await page.shows(T.badSpaceId);
    }
    expect(root.querySelectorAll("section")[0]?.querySelector("article.entry")).toBeNull();
    expect(asked(server)).toEqual([BLOCKED, CLOSING, LISTED]);
  });

  it("closes a community of this server only once the space ID is typed again", async () => {
    const server = new FakeServer();
    const community: ClosingCommunity = {
      space_id: SPACE,
      name: "转卖群",
      note: "长期发布违法内容",
      closed_ts: NOW,
      dissolves_ts: NOW + 7 * 86_400_000,
    };
    listing(server, []);
    server.answer("POST", `${API}/communities/${SPACE_PATH}/closure`, 200, { v: 1, community });
    show(server);
    await page.shows(C.empty);
    pick();

    expect(page.buttons(panel())).toEqual([T.close, T.block]);
    page.click(page.button(T.close, panel()));
    expect(panel().querySelector(".confirm")?.textContent).toBe(T.closeHint);
    expect(panel().textContent).toContain(T.confirmClose(SPACE));
    const confirm = page.button(T.close, panel());
    expect(confirm.disabled).toBe(true);
    page.type(panel().querySelector("input.confirm-input"), SPACE.slice(0, 20));
    page.submit(panel().querySelector("form"));
    expect(confirm.disabled).toBe(true);
    expect(server.callsTo("POST", `${API}/communities/${SPACE_PATH}/closure`)).toEqual([]);

    server.answer("GET", `${API}/closing_communities`, 200, { v: 1, items: [community] });
    page.type(panel().querySelector("input.confirm-input"), SPACE);
    page.type(panel().querySelector("textarea"), "长期发布违法内容");
    page.submit(panel().querySelector("form"));

    expect(await called(server, "POST", `${API}/communities/${SPACE_PATH}/closure`)).toEqual({
      v: 1,
      note: "长期发布违法内容",
    });
    await page.shows(T.closed(formatTime(community.dissolves_ts)));
    expect(page.buttons(panel())).toEqual([]);
    // It is frozen, and can be given back from the list below.
    await vi.waitFor(() =>
      expect(root.querySelector(".closing article.entry")?.textContent).toContain("转卖群"),
    );
    server.answer("DELETE", `${API}/communities/${SPACE_PATH}/closure`, 200, { v: 1 });
    const entry = root.querySelector(".closing article.entry") as HTMLElement;
    page.click(page.button(T.reopen, entry));
    page.click(page.button(T.reopen, entry));
    await vi.waitFor(() => expect(root.querySelector(".closing article.entry")).toBeNull());
    // Then the form no longer says that it is closed, and can close it again.
    expect(root.textContent).not.toContain(T.closed(formatTime(community.dissolves_ts)));
    pick();
    expect(page.buttons(panel())).toEqual([T.close, T.block]);
  });

  it("says to block a community of another server, and to close one of this server", async () => {
    const server = new FakeServer();
    listing(server, []);
    server.answer("POST", `${API}/communities/${SPACE_PATH}/closure`, 409, {
      errcode: "USIR_GOVERNANCE_NOT_LOCAL",
    });
    server.answer("PUT", `${API}/blocked_communities/${SPACE_PATH}`, 409, {
      errcode: "USIR_GOVERNANCE_IS_LOCAL",
    });
    show(server);
    await page.shows(C.empty);
    pick();

    page.click(page.button(T.close, panel()));
    page.type(panel().querySelector("input.confirm-input"), SPACE);
    page.submit(panel().querySelector("form"));
    await page.shows(T.notLocal);

    page.click(page.button(C.cancel, panel()));
    page.click(page.button(T.block, panel()));
    page.submit(panel().querySelector("form"));
    await page.shows(T.isLocal);
    expect(await called(server, "PUT", `${API}/blocked_communities/${SPACE_PATH}`)).toEqual({
      v: 1,
    });
  });

  it("says when there is no such community", async () => {
    const server = new FakeServer();
    listing(server, []);
    server.answer("POST", `${API}/communities/${SPACE_PATH}/closure`, 404, {
      errcode: "USIR_COMMUNITY_NOT_FOUND",
    });
    show(server);
    await page.shows(C.empty);
    pick();
    page.click(page.button(T.close, panel()));
    page.type(panel().querySelector("input.confirm-input"), SPACE);
    page.submit(panel().querySelector("form"));
    await page.shows(T.notFound);

    // Its owner was faster.
    server.answer("POST", `${API}/communities/${SPACE_PATH}/closure`, 410, {
      errcode: "USIR_COMMUNITY_DISSOLVED",
    });
    page.submit(panel().querySelector("form"));
    await page.shows(T.dissolved);
  });

  it("blocks a community of another server and puts it first in the list", async () => {
    const server = new FakeServer();
    listing(server, [blocked({ space_id: OTHER, name: "旧的\u202E", note: undefined })]);
    server.answer("PUT", `${API}/blocked_communities/${SPACE_PATH}`, 200, {
      v: 1,
      community: blocked({ blocked_ts: NOW + 1 }),
    });
    show(server);
    await page.shows("旧的");
    pick();

    page.click(page.button(T.block, panel()));
    expect(panel().textContent).toContain(T.blockHint);
    page.type(panel().querySelector("textarea"), "诈骗");
    page.submit(panel().querySelector("form"));

    expect(await called(server, "PUT", `${API}/blocked_communities/${SPACE_PATH}`)).toEqual({
      v: 1,
      note: "诈骗",
    });
    await page.shows(T.blockedNow);
    expect(listed().map((entry) => entry.querySelector("h3")?.textContent)).toEqual([
      "转卖群",
      "旧的[U+202E]",
    ]);
  });
});

describe("the blocked communities", () => {
  it("are listed a page at a time with their server, time and note", async () => {
    const server = new FakeServer();
    listing(server, [blocked()], "c1");
    server.answer("GET", `${API}/blocked_communities?cursor=c1`, 200, {
      v: 1,
      items: [{ space_id: OTHER, blocked_ts: NOW - 1 }],
    });
    show(server);

    await page.shows("转卖群");
    const [first] = listed();
    expect(first?.textContent).toContain(T.blockedAt(formatTime(NOW)));
    expect(first?.textContent).toContain(T.createdOn("hs2.usir.test"));
    expect(first?.querySelector(".ids")?.textContent).toBe(SPACE);
    expect(first?.textContent).toContain(C.note("诈骗"));

    page.click(page.button(C.more));
    await vi.waitFor(() => expect(listed()).toHaveLength(2));
    // Blocked ahead of time: no name, no server.
    expect(listed()[1]?.querySelector("h3")?.textContent).toBe(OTHER);
    expect(listed()[1]?.textContent).not.toContain(T.createdOn(""));
    expect(page.buttons()).not.toContain(C.more);
  });

  it("change their note, and lose their block after a confirmation", async () => {
    const server = new FakeServer();
    listing(server, [blocked()]);
    server.answer("PUT", `${API}/blocked_communities/${SPACE_PATH}`, 200, {
      v: 1,
      community: blocked({ note: "诈骗，已报警" }),
    });
    server.answer("DELETE", `${API}/blocked_communities/${SPACE_PATH}`, 200, { v: 1 });
    show(server);
    await page.shows("转卖群");

    page.click(page.button(T.editNote, listed()[0]));
    const note = listed()[0]?.querySelector("textarea") as HTMLTextAreaElement;
    expect(note.value).toBe("诈骗");
    page.type(note, "诈骗，已报警");
    page.submit(listed()[0]?.querySelector("form"));
    expect(await called(server, "PUT", `${API}/blocked_communities/${SPACE_PATH}`)).toEqual({
      v: 1,
      note: "诈骗，已报警",
    });
    await page.shows(C.note("诈骗，已报警"));

    page.click(page.button(T.unblock, listed()[0]));
    expect(listed()[0]?.querySelector(".confirm")?.textContent).toBe(T.unblockHint);
    expect(server.callsTo("DELETE", `${API}/blocked_communities/${SPACE_PATH}`)).toEqual([]);
    page.click(page.button(T.unblock, listed()[0]));
    await called(server, "DELETE", `${API}/blocked_communities/${SPACE_PATH}`);
    await vi.waitFor(() => expect(listed()).toEqual([]));
  });

  it("offer delisting in the directory only on the official server, for a known server", async () => {
    const server = new FakeServer();
    listing(server, [
      blocked(),
      blocked({ space_id: OTHER, server_name: undefined, name: "无名" }),
    ]);
    show(server);
    await page.shows("转卖群");
    expect(page.buttons()).not.toContain(T.delistToo);
    expect(asked(server)).toEqual([BLOCKED, CLOSING, LISTED]);
  });

  it("are delisted in the directory with a note, on the official server", async () => {
    const server = new FakeServer();
    listing(server, [
      blocked(),
      blocked({ space_id: OTHER, server_name: undefined, name: "无名" }),
    ]);
    const target = `${DIRECTORY}/admin/v1/listings/hs2.usir.test/${SPACE_PATH}`;
    server.queue(
      "PATCH",
      target,
      { status: 404, body: { errcode: "USIR_DIRECTORY_NOT_LISTED" } },
      { status: 200, body: { server_name: "hs2.usir.test", space_id: SPACE, status: "removed" } },
    );
    show(server, { hasDirectory: true });
    await page.shows("转卖群");
    expect(page.buttons(listed()[1])).not.toContain(T.delistToo);

    page.click(page.button(T.delistToo, listed()[0]));
    expect(listed()[0]?.textContent).toContain(T.delistHint);
    page.type(listed()[0]?.querySelector("textarea"), "诈骗");
    page.submit(listed()[0]?.querySelector("form"));
    expect(await called(server, "PATCH", target)).toEqual({ v: 1, listed: false, note: "诈骗" });
    await page.shows(T.notListed);

    page.submit(listed()[0]?.querySelector("form"));
    await page.shows(T.delisted);
    expect(server.callsTo("PATCH", target)[1]?.init.headers).toMatchObject({
      Authorization: "Bearer tok",
    });
    expect(page.buttons(listed()[0])).not.toContain(T.delistToo);
    expect(root.textContent).not.toContain(T.notListed);
  });

  it("say when the directory cannot be reached", async () => {
    const server = new FakeServer();
    listing(server, [blocked()]);
    server.failNetwork("PATCH", `${DIRECTORY}/admin/v1/listings/hs2.usir.test/${SPACE_PATH}`);
    show(server, { hasDirectory: true });
    await page.shows("转卖群");
    page.click(page.button(T.delistToo, listed()[0]));
    page.submit(listed()[0]?.querySelector("form"));
    await page.shows(DIRECTORY_TEXT.unreachable);
  });

  it("leave the page when the backend session has ended", async () => {
    const server = new FakeServer();
    server.answer("GET", `${API}/blocked_communities`, 401, {
      errcode: "USIR_ADMIN_SESSION_INVALID",
    });
    const ended = vi.fn();
    show(server, { onSessionEnded: ended });
    await vi.waitFor(() => expect(ended).toHaveBeenCalledOnce());
  });
});
