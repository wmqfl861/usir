// SPDX-License-Identifier: AGPL-3.0-only
// Every page when nothing can be read: it says so, goes on neither as if it still read nor as
// if there were nothing, and reads again at the press of a button. And when answers come in
// another order than they were asked for: the page shows what was asked last.

import { render } from "preact";
import { act } from "preact/test-utils";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { AdminApi, type Fetch } from "../src/api.ts";
import { App } from "../src/app.tsx";
import { DirectoryApi } from "../src/directory.ts";
import {
  COMMON_TEXT,
  DIRECTORY_PAGES,
  DIRECTORY_TEXT,
  NOTICES,
  OVERVIEW_TEXT,
  PAGES,
} from "../src/strings.ts";
import { dom } from "./dom.ts";
import { FakeServer } from "./fake.ts";

const API = "/_usir/admin/v1";
const HOUR = 3_600_000;

let root: HTMLElement;

beforeEach(() => {
  root = document.createElement("div");
  document.body.append(root);
});

afterEach(() => {
  act(() => render(null, root));
  root.remove();
  window.history.replaceState(null, "", "/admin/");
});

/** The page of files reads nothing before the operator says which. */
const READING = [...PAGES, ...DIRECTORY_PAGES].map(({ path }) => path).filter((p) => p !== "media");

/** Opens a page, signed in; `answer` answers what the page itself asks for. */
function open(path: string, answer: (url: string) => Response | Promise<Response>): void {
  const server = new FakeServer();
  const now = Date.now();
  server.answer("GET", `${API}/session`, 200, { v: 1, actor: "ak", expires_ts: now + HOUR });
  server.answer("POST", `${API}/directory_assertion`, 200, {
    v: 1,
    assertion: "c2lnbmVk",
    expires_ts: now + HOUR,
    directory_url: "https://directory.usir.test",
  });
  const consoles = ["session", "directory_assertion", "updates"].map((name) => `${API}/${name}`);
  const fetch: Fetch = async (url, init) =>
    consoles.includes(url) ? server.fetch(url, init) : answer(url);
  const api = new AdminApi(fetch);
  window.history.replaceState(null, "", `/admin/${path}`);
  render(<App api={api} directory={new DirectoryApi(api, fetch)} window={window} />, root);
}

/** Presses every button that reads again. */
function reload(): void {
  const { buttons, click } = dom(root);
  expect(buttons()).toContain(COMMON_TEXT.reload);
  for (const button of root.querySelectorAll("button")) {
    if (button.textContent === COMMON_TEXT.reload) {
      click(button);
    }
  }
}

const NO_NETWORK = [NOTICES.network, DIRECTORY_TEXT.unreachable, OVERVIEW_TEXT.unavailable];
const error = () => new Response('{"errcode":"M_UNKNOWN"}', { status: 500 });
const noNetwork = () => new TypeError("network down");

const FAILURES: readonly [string, () => Response][] = [
  ["answers with an error", error],
  [
    "cannot be reached",
    () => {
      throw noNetwork();
    },
  ],
];

describe.each(FAILURES)("when the server %s", (_, answer) => {
  it.each(READING)("/admin/%s says so, and reads again when asked to", async (path) => {
    let reads: string[] = [];
    open(path, (url) => {
      reads.push(url);
      return answer();
    });
    const failed = async () => {
      await vi.waitFor(() => {
        expect(reads).not.toEqual([]);
        expect(root.textContent).not.toContain(COMMON_TEXT.loading);
      });
      expect([
        NOTICES.unknown,
        NOTICES.network,
        DIRECTORY_TEXT.failed,
        DIRECTORY_TEXT.unreachable,
        OVERVIEW_TEXT.unavailable,
      ]).toSatisfy((notices: string[]) => notices.some((n) => root.textContent?.includes(n)));
      const paragraphs = [...root.querySelectorAll("p")].map((p) => p.textContent);
      expect(paragraphs).not.toContain(COMMON_TEXT.empty);
    };
    await failed();
    const first = [...new Set(reads)].sort();

    reads = [];
    reload();
    await failed();
    expect([...new Set(reads)].sort()).toEqual(first);
  });
});

/** These have no button to read again before something has failed, so there is never a second
 * question while the first is open. */
const ONE_AT_A_TIME = [
  "contact",
  "retention",
  "storage",
  "settings",
  "directory/servers",
  "directory/keywords",
  "directory/categories",
];

interface Question {
  url: string;
  answer: (response: Response) => void;
  fail: (error: Error) => void;
}

/** Until what has been answered is on the page. */
const settled = () => act(() => new Promise<void>((done) => setTimeout(done, 0)));

const LATE: readonly [string, () => Response][] = [
  ["an error", error],
  // An empty page with more behind it: that shows whatever the list is of, where lists have pages.
  ["an answer", () => Response.json({ v: 1, items: [], next_cursor: "c1" })],
];

describe.each(LATE)("when %s comes only after the one to a later question", (_, make) => {
  it.each(READING)("/admin/%s goes by the later one", async (path) => {
    let asked: Question[] = [];
    open(path, (url) => new Promise((answer, fail) => asked.push({ url, answer, fail })));
    await vi.waitFor(() => expect(asked).not.toEqual([]));
    await settled();
    if (ONE_AT_A_TIME.includes(path)) {
      expect(dom(root).buttons()).not.toContain(COMMON_TEXT.reload);
      return;
    }
    const first = asked;
    asked = [];
    reload();
    await vi.waitFor(() => expect(asked).not.toEqual([]));
    await settled();
    for (const { fail } of asked) {
      fail(noNetwork());
    }
    await settled();
    const shown = root.textContent;
    expect(NO_NETWORK.some((notice) => shown.includes(notice))).toBe(true);

    const again = asked.map(({ url }) => url);
    const late = first.filter(({ url }) => again.includes(url));
    expect(late).not.toEqual([]);
    for (const question of late) {
      const response = make();
      question.answer(response);
      await vi.waitFor(() => expect(response.bodyUsed).toBe(true));
    }
    await settled();
    expect(root.textContent).toBe(shown);
  });
});
