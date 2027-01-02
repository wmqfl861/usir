// SPDX-License-Identifier: AGPL-3.0-only
// What the directory said about the listed communities, against a stand-in admin API: first
// those that it has not got, then all, page by page, and what each state means.
import { render } from "preact";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { AdminApi } from "../src/api.ts";
import type { ListedCommunity, Removal } from "../src/governance.ts";
import { ListedCommunities } from "../src/listed-communities.tsx";
import {
  COMMON_TEXT as C,
  formatTime,
  LISTED_TEXT as L,
  listingState,
  reasonLabel,
  refusal,
} from "../src/strings.ts";
import { dom } from "./dom.ts";
import { FakeServer } from "./fake.ts";

const LISTED = "/_usir/admin/v1/listed_communities";
const PROBLEMS = `${LISTED}?problems=true`;
const DIRECTORY = "directory.usir.test";
const NOW = 1_765_000_000_000;
const space = (n: number) => `!${String(n).repeat(43)}`;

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

function show(server: FakeServer, onSessionEnded = () => {}) {
  render(
    <ListedCommunities api={new AdminApi(server.fetch)} onSessionEnded={onSessionEnded} />,
    root,
  );
}

const answer = (items: ListedCommunity[], more: Record<string, unknown> = {}) => ({
  v: 1,
  directory: DIRECTORY,
  items,
  ...more,
});

describe("the listed communities", () => {
  it("shows first those that the directory has not got, and why", async () => {
    const server = new FakeServer();
    server.answer(
      "GET",
      PROBLEMS,
      200,
      answer([
        {
          space_id: space(1),
          name: "桌游俱乐部",
          state: "refused",
          reason: "removed",
          since_ts: NOW,
          answered_ts: NOW + 60_000,
          next_ts: NOW + 120_000,
        },
        { space_id: space(2), state: "unreachable", since_ts: NOW, answered_ts: NOW },
        { space_id: space(3), state: "no_answer", since_ts: NOW },
      ]),
    );
    show(server);

    await page.shows("桌游俱乐部");
    expect(root.textContent).toContain(L.hint(DIRECTORY));
    const [refused, away, silent] = page.entries().map((entry) => entry.textContent);
    expect(refused).toContain(space(1));
    expect(refused).toContain(L.since("目录没有收", formatTime(NOW)));
    expect(refused).toContain(refusal("removed"));
    expect(refused).toContain(L.answered(formatTime(NOW + 60_000)));
    expect(refused).toContain(L.next(formatTime(NOW + 120_000)));
    expect(away).toContain(listingState("unreachable").hint);
    expect(away).not.toContain(refusal(undefined));
    expect(silent).toContain(listingState("no_answer").hint);
    expect(silent).toContain(L.neverAnswered);
  });

  it("says when the directory's operators took one off, and what they told the owner", async () => {
    const server = new FakeServer();
    const off = (n: number, removal?: Removal): ListedCommunity => ({
      space_id: space(n),
      state: "refused",
      reason: "removed",
      ...(removal && { removal }),
    });
    const message = "转卖别人的账号。\n申诉请写信到 <b>ops@example.org</b>";
    server.answer(
      "GET",
      PROBLEMS,
      200,
      answer([
        off(1, { removed_ts: NOW, reason: "scam", message }),
        off(2, { removed_ts: NOW + 60_000 }),
        // The directory has not said it, such as one of an older version.
        off(3),
        off(4, { removed_ts: NOW, message }),
        off(5, { removed_ts: NOW, reason: "spam" }),
      ]),
    );
    show(server);

    await page.shows(L.removedAt(formatTime(NOW)));
    const [told, silent, unknown, words, rule] = page.entries();
    const notes = (entry?: Element) =>
      [...(entry?.querySelectorAll(".note") ?? [])].map((note) => note.textContent);
    expect(notes(told)).toEqual([L.why(reasonLabel("scam")), L.words(message)]);
    expect(told?.textContent).not.toContain(L.noWords);
    expect(silent?.textContent).toContain(L.removedAt(formatTime(NOW + 60_000)));
    expect(silent?.textContent).toContain(L.noWords);
    expect(notes(silent)).toEqual([]);
    expect(unknown?.textContent).toContain(refusal("removed"));
    expect(unknown?.textContent).not.toContain(L.noWords);
    expect(notes(words)).toEqual([L.words(message)]);
    expect(notes(rule)).toEqual([L.why(reasonLabel("spam"))]);
    for (const half of [words, rule]) {
      expect(half?.textContent).not.toContain(L.noWords);
    }
    expect(root.querySelector("b")).toBeNull();
  });

  it("shows all of them when asked, and reads again", async () => {
    const server = new FakeServer();
    server.answer("GET", PROBLEMS, 200, answer([]));
    server.answer("GET", LISTED, 200, answer([{ space_id: space(1), state: "taken" }]));
    show(server);

    await page.shows(L.noProblems);
    page.choose(root.querySelector("select"), "all");
    await page.shows(listingState("taken").label);
    expect(root.textContent).not.toContain(L.noProblems);
    server.answer("GET", LISTED, 200, answer([]));
    page.click(page.button(C.reload));
    await page.shows(C.empty);
    expect(server.callsTo("GET", LISTED)).toHaveLength(2);
  });

  it("goes on after a page that is empty", async () => {
    const server = new FakeServer();
    server.answer("GET", PROBLEMS, 200, answer([], { next_cursor: space(5) }));
    const next = `${PROBLEMS}&${new URLSearchParams({ cursor: space(5) }).toString()}`;
    server.answer("GET", next, 200, answer([{ space_id: space(6), state: "refused" }]));
    show(server);

    await page.shows(C.more);
    expect(root.textContent).not.toContain(L.noProblems);
    page.click(page.button(C.more));
    await page.shows(space(6));
    expect(root.textContent).toContain(refusal(undefined));
    expect(root.textContent).not.toContain(C.more);
  });

  it("says when this server takes part in no directory", async () => {
    const server = new FakeServer();
    server.answer("GET", PROBLEMS, 200, { v: 1, items: [] });
    show(server);

    await page.shows(L.noDirectory);
    expect(root.querySelector("select")).toBeNull();
  });

  it("takes a state of tomorrow for one without a result, and names a new reason", () => {
    expect(listingState("a_state_of_tomorrow")).toEqual(listingState("waiting"));
    expect(refusal("a_reason_of_tomorrow")).toContain("a_reason_of_tomorrow");
    expect(refusal("card_invalid")).not.toContain("card_invalid");
  });

  it("says when it cannot be read, and leaves when the session ended", async () => {
    const server = new FakeServer();
    server.answer("GET", PROBLEMS, 500, { errcode: "M_UNKNOWN" });
    show(server);
    await page.shows(L.title);
    await vi.waitFor(() => expect(root.querySelector('[role="alert"]')).not.toBeNull());
    expect(root.textContent).not.toContain(L.noDirectory);
    expect(root.textContent).not.toContain(L.noProblems);

    const ended = vi.fn();
    render(null, root);
    server.answer("GET", PROBLEMS, 401, { errcode: "USIR_ADMIN_SESSION_INVALID" });
    show(server, ended);
    await vi.waitFor(() => expect(ended).toHaveBeenCalled());
  });
});
