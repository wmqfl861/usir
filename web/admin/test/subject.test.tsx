// SPDX-License-Identifier: AGPL-3.0-only
// What an operator sees of a community or an account before they decide: what it is, how
// often it was reported and dealt with, and the way to the pages that have more of it.
import type { ComponentChildren } from "preact";
import { render } from "preact";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { AdminApi } from "../src/api.ts";
import type { KnownCommunity } from "../src/governance.ts";
import {
  COMMON_TEXT as C,
  CLOSING_TEXT,
  COMMUNITY_TEXT,
  FILE_TEXT as F,
  formatTime,
  JOIN_MODES,
  SUBJECT_TEXT as S,
} from "../src/strings.ts";
import { Before, CommunityFacts, CommunityName, Owned } from "../src/subject.tsx";
import { called, defined, dom, type Overrides } from "./dom.ts";
import { FakeServer } from "./fake.ts";

const API = "/_usir/admin/v1";
const ALICE = "@alice:hs1.usir.test";
const REPORT = `r_${"a".repeat(22)}`;
const SPACE = `!${"s".repeat(43)}`;
const OTHER = `!${"o".repeat(43)}`;
const REPORTS = `${API}/reports?about=%40alice%3Ahs1.usir.test`;
const ACTIONS = `${API}/actions?target=%40alice%3Ahs1.usir.test`;
const COMMUNITIES = `${API}/accounts/%40alice%3Ahs1.usir.test/communities`;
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

const draw = (what: ComponentChildren) => render(what, root);

/** What the page says of a community, on a server that says nothing more of it. */
const facts = (about: KnownCommunity, server = new FakeServer()) => (
  <CommunityFacts community={about} api={new AdminApi(server.fetch)} onSessionEnded={() => {}} />
);

function community(overrides: Overrides<KnownCommunity> = {}): KnownCommunity {
  return defined<KnownCommunity>({
    space_id: SPACE,
    server_name: "hs1.usir.test",
    local: true,
    state: "active",
    listed: true,
    blocked: false,
    name: "骑行社",
    description: "周末\n一起骑车",
    owner: ALICE,
    join_mode: "approval",
    created_ts: NOW,
    member_count: 128,
    local_member_count: 120,
    ...overrides,
  });
}

describe("which community it is", () => {
  it("is told by its name, members, owner and description", () => {
    draw(facts(community()));
    expect(root.querySelector(".meta")?.textContent).toBe(
      [S.members(128, 120), JOIN_MODES.approval, S.created(formatTime(NOW)), S.listed].join(" · "),
    );
    expect(root.querySelector(".ids")?.textContent).toBe(S.owner(ALICE));
    expect(root.querySelector("blockquote")?.textContent).toBe("周末\n一起骑车");
    expect(page.buttons()).toEqual([]);
  });

  it("is told by its picture, for which the operator asks", async () => {
    const server = new FakeServer();
    draw(facts(community({ avatar: "mxc://hs1.usir.test/Bikes" }), server));
    expect(server.calls).toEqual([]);
    page.click(page.button(F.showPicture));
    await called(server, "POST", `${API}/media/hs1.usir.test/Bikes/view`);

    // Another picture is another one to ask for.
    draw(facts(community({ avatar: "mxc://hs1.usir.test/Cars" }), server));
    expect(page.buttons()).toEqual([F.showPicture]);
    expect(server.calls).toHaveLength(1);
  });

  it("is told as far as it is known", () => {
    const bare = community({
      name: undefined,
      description: undefined,
      owner: undefined,
      join_mode: undefined,
      created_ts: undefined,
      listed: false,
      member_count: 0,
      local_member_count: 0,
    });
    draw(facts(bare));
    expect(root.textContent).toBe(S.members(0, 0));
    draw(<CommunityName community={bare} />);
    expect(root.textContent).toBe(S.unnamed);
  });

  it("has a flag when it is being closed, gone or blocked", () => {
    const flag = (overrides: Overrides<KnownCommunity>) => {
      draw(<CommunityName community={community(overrides)} />);
      expect(root.textContent?.startsWith("骑行社")).toBe(true);
      return root.querySelector(".flag")?.textContent;
    };
    expect(flag({})).toBeUndefined();
    expect(flag({ state: "closing", dissolves_ts: NOW })).toBe(
      S.closing + CLOSING_TEXT.line(formatTime(NOW)),
    );
    expect(flag({ state: "closing" })).toBe(S.closing);
    expect(flag({ state: "dissolved" })).toBe(S.dissolved);
    expect(flag({ blocked: true })).toBe(S.blocked);
  });

  it("shows what its owner wrote as text, with characters that hide spelled out", () => {
    const name = "<b>骑行</b>\u202E";
    draw(
      <>
        <CommunityName community={community({ name })} />
        {facts(community({ description: `<img src=x>${"长".repeat(400)}` }))}
      </>,
    );
    expect(root.textContent).toContain("<b>骑行</b>[U+202E]");
    expect(root.querySelector("b, img")).toBeNull();
    // A long description is cut.
    expect(root.querySelector("blockquote")?.textContent?.length).toBeLessThan(320);
  });
});

describe("what became of it before", () => {
  const went = vi.fn();
  const onSessionEnded = vi.fn();

  function past(server: FakeServer, reportOnIt = false, round = 0) {
    const api = new AdminApi(server.fetch);
    const props = { api, onNavigate: went, onSessionEnded, reportOnIt, round };
    draw(<Before subject={ALICE} here={REPORT} {...props} />);
    return (next: number) => draw(<Before subject={ALICE} here={REPORT} {...props} round={next} />);
  }

  const lines = () => [...root.querySelectorAll("li")].map((li) => li.querySelector("span"));
  const says = async (...texts: string[]) => {
    await vi.waitFor(() => expect(lines().map((line) => line?.textContent)).toEqual(texts));
  };
  const answer = (server: FakeServer, reports: number, actions: number, more = false) => {
    const next = more ? { next_cursor: "c1" } : {};
    server.answer("GET", REPORTS, 200, { v: 1, items: Array(reports).fill({}), ...next });
    server.answer("GET", ACTIONS, 200, { v: 1, items: Array(actions).fill({}), ...next });
  };

  it("is counted, and each count leads to its list and back", async () => {
    const server = new FakeServer();
    answer(server, 2, 1);
    past(server);
    await says(S.reports + S.count(2, false), S.actions + S.count(1, false));
    const [reports, actions] = root.querySelectorAll("button");
    page.click(reports);
    expect(went).toHaveBeenLastCalledWith("reports", ALICE, REPORT);
    page.click(actions);
    expect(went).toHaveBeenLastCalledWith("log", ALICE, REPORT);
  });

  it("says when there was nothing, or more than a page", async () => {
    const server = new FakeServer();
    answer(server, 0, 0);
    past(server);
    await says(S.reports + S.none, S.actions + S.none);
    expect(page.buttons()).toEqual([]);

    draw(null);
    answer(server, 50, 50, true);
    past(server);
    await says(S.reports + S.count(50, true), S.actions + S.count(50, true));
  });

  it("does not lead from a report to the list that has only this one", async () => {
    const server = new FakeServer();
    answer(server, 1, 0);
    past(server, true);
    await says(S.reports + S.onlyThis, S.actions + S.none);
    expect(page.buttons()).toEqual([]);

    // From elsewhere the one report is news.
    draw(null);
    past(server);
    await says(S.reports + S.count(1, false), S.actions + S.none);
    expect(page.buttons()).toEqual([S.look]);
  });

  it("is read again after an action, and shows the old count until then", async () => {
    const server = new FakeServer();
    answer(server, 1, 0);
    const again = past(server);
    await says(S.reports + S.count(1, false), S.actions + S.none);
    answer(server, 1, 1);
    again(1);
    expect(root.textContent).not.toContain(C.loading);
    await says(S.reports + S.count(1, false), S.actions + S.count(1, false));
    await called(server, "GET", ACTIONS, 2);
  });

  it("says when it cannot be read, one apart from the other", async () => {
    const server = new FakeServer();
    answer(server, 1, 1);
    server.failNetwork("GET", REPORTS);
    past(server);
    await says(S.reports + S.unavailable, S.actions + S.count(1, false));
    expect(onSessionEnded).not.toHaveBeenCalled();

    server.answer("GET", REPORTS, 401, { errcode: "USIR_ADMIN_SESSION_INVALID" });
    draw(null);
    past(server);
    await vi.waitFor(() => expect(onSessionEnded).toHaveBeenCalledOnce());
  });
});

describe("the communities of an account", () => {
  const went = vi.fn();

  function owned(server: FakeServer) {
    const api = new AdminApi(server.fetch);
    draw(<Owned userId={ALICE} api={api} onNavigate={went} onSessionEnded={() => {}} />);
  }

  it("are named with their state and server, and lead to their pages", async () => {
    const server = new FakeServer();
    server.answer("GET", COMMUNITIES, 200, {
      v: 1,
      items: [
        community({ state: "closing", dissolves_ts: NOW }),
        community({
          space_id: OTHER,
          name: undefined,
          server_name: "hs2.usir.test",
          local: false,
        }),
      ],
    });
    owned(server);
    expect(root.textContent).toBe(S.owned + C.loading);
    await vi.waitFor(() => expect(root.querySelectorAll("li")).toHaveLength(2));
    const [here, there] = [...root.querySelectorAll("li")].map((li) => li.children[0]?.textContent);
    expect(here).toBe(`骑行社 ${S.closing}${CLOSING_TEXT.line(formatTime(NOW))}`);
    expect(there).toBe(S.unnamed + C.aside(COMMUNITY_TEXT.createdOn("hs2.usir.test")));
    page.click(root.querySelectorAll("button")[1]);
    expect(went).toHaveBeenCalledExactlyOnceWith("communities", OTHER, ALICE);
  });

  it("are none, or cannot be read", async () => {
    const server = new FakeServer();
    server.answer("GET", COMMUNITIES, 200, { v: 1, items: [] });
    owned(server);
    await vi.waitFor(() => expect(root.textContent).toBe(S.owned + S.none));
    draw(null);
    server.failNetwork("GET", COMMUNITIES);
    owned(server);
    await vi.waitFor(() => expect(root.textContent).toBe(S.owned + S.unavailable));
  });
});
