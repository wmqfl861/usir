// SPDX-License-Identifier: AGPL-3.0-only
// The directory's log against a stand-in directory and a stand-in admin API: what operators
// did there, in words, who it was according to this server's governance log, what came from one
// login or was done to one community, and where it leads.

import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { render } from "preact";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { AdminApi } from "../src/api.ts";
import { type DirectoryAction, DirectoryApi } from "../src/directory.ts";
import { DirectoryLog } from "../src/directory-log.tsx";
import {
  DIRECTORY_ACTION_LABELS as ACTION_LABELS,
  DIRECTORY_TEXT as D,
  formatTime,
  LOG_TEXT as L,
  SUBJECT_TEXT as S,
  DIRECTORY_LOG_TEXT as T,
} from "../src/strings.ts";
import { dom } from "./dom.ts";
import { FakeServer } from "./fake.ts";

const LOG = "https://directory.usir.test/admin/v1/actions";
const TS = 1_765_000_000_000;
const DAY = "ZGF5LXNoaWZ0LXNlc3Npb2";
const NIGHT = "bmlnaHQtc2hpZnQtc2Vzc2";
const SPACE = `!${"a".repeat(43)}`;
const COMMUNITY = `hs2.usir.test:8448 ${SPACE}`;
const REPORT = "dr_AAAAAAAAAAAAAAAAAAAAAA";

/** Where this server's own log says who logged in. */
const names = (session: string) =>
  `/_usir/admin/v1/actions?kind=directory&target=${encodeURIComponent(session)}`;

let root: HTMLElement;
let page: ReturnType<typeof dom>;
let server: FakeServer;
/** Where the page led: the page, what it is about, and what this one is about afterwards. */
let went: ReturnType<typeof vi.fn<(to: string, about?: string, here?: string) => void>>;

beforeEach(() => {
  root = document.createElement("div");
  document.body.append(root);
  page = dom(root);
  went = vi.fn();
  server = new FakeServer();
  server.answer("POST", "/_usir/admin/v1/directory_assertion", 200, {
    v: 1,
    assertion: "tok",
    expires_ts: Date.now() + 5 * 60_000,
    directory_url: "https://directory.usir.test",
  });
  knows(DAY, "ak");
  knows(NIGHT, "night-shift");
});

afterEach(() => {
  render(null, root);
  root.remove();
});

/** This server's log has the login: once more after each restart of the server. */
function knows(session: string, actor: string): void {
  const entry = { action_id: "a1", ts: TS, actor, action: "directory.session", target: session };
  server.answer("GET", names(session), 200, { v: 1, items: [entry, { ...entry, ts: TS - 1 }] });
}

let made = 0;
function did(action: string, target: string, session_id = DAY): DirectoryAction {
  made += 1;
  return { action_id: String(made), ts: TS, session_id, action, target };
}

function has(url: string, items: DirectoryAction[], next?: string): void {
  server.answer("GET", url, 200, { v: 1, items, ...(next ? { next_cursor: next } : {}) });
}

function show({ about, ended = () => {} }: { about?: string; ended?: () => void } = {}): void {
  const api = new AdminApi(server.fetch);
  render(
    <DirectoryLog
      directory={new DirectoryApi(api, server.fetch)}
      api={api}
      about={about}
      onNavigate={went}
      onSessionEnded={ended}
    />,
    root,
  );
}

const lines = (item: ParentNode) =>
  [...item.querySelectorAll("h3, p:not(.actions)")].map((e) => e.textContent);
const by = (name: string) => L.when(formatTime(TS), name);

describe("the directory's log", () => {
  it("says who did what, when and to what", async () => {
    has(LOG, [
      did("listing.remove", COMMUNITY),
      did("rejected_server.add", "*.spam.example", NIGHT),
      did("report.resolve", REPORT),
      did("keywords.set", "12"),
      did("categories.set", "3"),
      did("listing.feature", COMMUNITY),
    ]);
    show();
    await vi.waitFor(() => expect(root.textContent).toContain(by("night-shift")));
    expect(page.entries().map(lines)).toEqual([
      ["下架社群", by("ak"), COMMUNITY],
      ["拒收服务器", by("night-shift"), "*.spam.example"],
      ["处理完一条举报", by("ak"), T.report(REPORT)],
      ["改关键词", by("ak"), T.keywords("12")],
      ["改分类", by("ak"), T.categories("3")],
      // One that the console does not know yet.
      ["listing.feature", by("ak"), COMMUNITY],
    ]);
    // Each login is looked up once, on this server, and the directory hears no name.
    for (const session of [DAY, NIGHT]) {
      expect(server.callsTo("GET", names(session))).toHaveLength(1);
    }
    const abroad = server.calls.filter((call) => call.url.startsWith("https:"));
    expect(abroad.map((call) => call.url)).toEqual([LOG]);
  });

  it("says so when nobody knows who it was, or it could not be looked up", async () => {
    has(LOG, [did("listing.remove", COMMUNITY), did("listing.restore", COMMUNITY, NIGHT)]);
    // This server was restored from a backup from before the login.
    server.answer("GET", names(DAY), 200, { v: 1, items: [] });
    server.answer("GET", names(NIGHT), 500, { errcode: "M_UNKNOWN" });
    show();
    await vi.waitFor(() => expect(root.textContent).toContain(T.failed));
    expect(page.entries().map((item) => lines(item)[1])).toEqual([
      by(T.unknown(DAY)),
      by(T.failed),
    ]);
    // Asked for again with the next list, but not who is known not to be known.
    knows(NIGHT, "night-shift");
    page.click(page.button(D.reload));
    await vi.waitFor(() => expect(root.textContent).toContain(by("night-shift")));
    expect(server.callsTo("GET", names(NIGHT))).toHaveLength(2);
    expect(server.callsTo("GET", names(DAY))).toHaveLength(1);
  });

  it("does not wait for the names", async () => {
    has(LOG, [did("listing.remove", COMMUNITY)]);
    const answer = server.fetch;
    const slow = vi.fn<typeof answer>((url, init) =>
      url === names(DAY) ? new Promise(() => {}) : answer(url, init),
    );
    const api = new AdminApi(slow);
    const props = { api, onNavigate: went, onSessionEnded: () => {} };
    render(<DirectoryLog directory={new DirectoryApi(api, slow)} {...props} />, root);
    await vi.waitFor(() => expect(page.entries()).toHaveLength(1));
    await vi.waitFor(() => expect(slow.mock.calls.map(([url]) => url)).toContain(names(DAY)));
    expect(lines(page.entries()[0] as Element)[1]).toBe(by(T.asking));
  });

  it("shows what came from one login, and then all again", async () => {
    const first = did("listing.remove", COMMUNITY, NIGHT);
    has(`${LOG}?session_id=${NIGHT}`, [first], "c1");
    has(`${LOG}?session_id=${NIGHT}&cursor=c1`, [did("keywords.set", "0", NIGHT)]);
    has(LOG, [did("listing.restore", COMMUNITY), first]);
    show({ about: NIGHT });
    await vi.waitFor(() => expect(page.entries()).toHaveLength(1));
    expect(root.textContent).toContain(T.onlySession(NIGHT));
    expect(server.callsTo("GET", LOG)).toHaveLength(0);
    // It shows the whole login already.
    expect(page.buttons()).not.toContain(T.sameSession);
    page.click(page.button(D.more));
    await vi.waitFor(() => expect(page.entries()).toHaveLength(2));
    expect(page.buttons()).not.toContain(D.more);

    page.click(page.button(D.showAll));
    await vi.waitFor(() => expect(root.textContent).toContain("恢复社群"));
    expect(root.textContent).not.toContain(T.onlySession(NIGHT));
    expect(page.buttons()).not.toContain(D.showAll);
  });

  it("shows what was done to one community, and leads to it, a report and a login", async () => {
    const query = new URLSearchParams({ target: COMMUNITY }).toString();
    has(`${LOG}?${query}`, [did("listing.remove", COMMUNITY, NIGHT)]);
    show({ about: COMMUNITY });
    await vi.waitFor(() => expect(page.entries()).toHaveLength(1));
    expect(root.textContent).toContain(L.onlyTarget(COMMUNITY));
    page.click(page.button(S.look, page.entries()[0]));
    expect(went).toHaveBeenLastCalledWith("directory", SPACE, COMMUNITY);
    page.click(page.button(T.sameSession, page.entries()[0]));
    expect(went).toHaveBeenLastCalledWith("directory/log", NIGHT, COMMUNITY);

    has(LOG, [did("report.note", REPORT), did("rejected_server.remove", "spam.example")]);
    page.click(page.button(D.showAll));
    await vi.waitFor(() => expect(page.entries()).toHaveLength(2));
    page.click(page.button(S.look, page.entries()[0]));
    expect(went).toHaveBeenLastCalledWith("directory/reports", REPORT, undefined);
    // The list of refused servers has them all by their names.
    expect(page.buttons(page.entries()[1])).toEqual([T.sameSession]);
  });

  it("keeps what is there when more of it cannot be read", async () => {
    has(LOG, [did("listing.remove", COMMUNITY)], "c1");
    server.failNetwork("GET", `${LOG}?cursor=c1`);
    show();
    await vi.waitFor(() => expect(page.entries()).toHaveLength(1));
    page.click(page.button(D.more));
    await vi.waitFor(() => expect(root.textContent).toContain(D.unreachable));
    expect(page.entries()).toHaveLength(1);
  });

  it("leaves when the session has ended, whichever of the two says so", async () => {
    has(LOG, []);
    show();
    await vi.waitFor(() => expect(root.textContent).toContain(D.empty));
    render(null, root);
    has(LOG, [did("listing.remove", COMMUNITY)]);
    server.answer("GET", names(DAY), 401, { errcode: "USIR_ADMIN_SESSION_INVALID" });
    const ended = vi.fn();
    show({ ended });
    await vi.waitFor(() => expect(ended).toHaveBeenCalledOnce());
  });

  it("has words for every action that the contract names", () => {
    const contract = readFileSync(
      resolve(import.meta.dirname, "../../../contracts/http/directory.yaml"),
      "utf8",
    );
    const named = [...contract.matchAll(/^ {12}- ([a-z_]+\.[a-z_]+)$/gm)].map((m) => m[1] ?? "");
    expect(named).toHaveLength(11);
    expect(Object.keys(ACTION_LABELS).sort()).toEqual([...named].sort());
  });
});
