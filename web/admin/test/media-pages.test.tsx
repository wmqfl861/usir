// SPDX-License-Identifier: AGPL-3.0-only
// The files page against a stand-in admin API: a file by its address, a community's files,
// quarantining and lifting it, and deleting only after a confirmation.
import { render } from "preact";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { AdminApi } from "../src/api.ts";
import type { MediaFile } from "../src/governance.ts";
import { MediaPage } from "../src/media-pages.tsx";
import {
  COMMON_TEXT as C,
  COMMUNITY_TEXT,
  FILE_TEXT as F,
  formatSize,
  formatTime,
  MEDIA_TEXT as M,
} from "../src/strings.ts";
import { called, defined, dom, type Overrides } from "./dom.ts";
import { FakeServer } from "./fake.ts";

const API = "/_usir/admin/v1";
const FILE = `${API}/media/hs1.usir.test/AbCdEfGh0123`;
const REMOTE = `${API}/media/hs2.usir.test/ZyXw_-9`;
const SPACE = `!${"s".repeat(43)}`;
const ROOM = `!${"c".repeat(43)}`;
const EVENT = `$${"e".repeat(43)}`;
const FILES = `${API}/communities/${encodeURIComponent(SPACE)}/media`;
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

function show(server: FakeServer, onSessionEnded: () => void = () => {}, about?: string) {
  const api = new AdminApi(server.fetch);
  render(<MediaPage api={api} about={about} onSessionEnded={onSessionEnded} />, root);
}

function file(overrides: Overrides<MediaFile> = {}): MediaFile {
  return defined<MediaFile>({
    claim_id: "cl_1",
    mxc_uri: "mxc://hs1.usir.test/AbCdEfGh0123",
    size: 2_400_000,
    media_type: "image/png",
    user_id: "@alice:hs1.usir.test",
    ts: NOW,
    room_id: ROOM,
    event_id: EVENT,
    quarantined: false,
    ...overrides,
  });
}

function forms(): HTMLFormElement[] {
  return [...root.querySelectorAll<HTMLFormElement>("form.add")];
}

/** Gives an address to the first form. */
function address(uri: string) {
  page.type(forms()[0]?.querySelector("input"), uri);
  page.submit(forms()[0]);
}

/** Gives a space ID to the second form. */
function community(spaceId: string) {
  page.type(forms()[1]?.querySelector("input"), spaceId);
  page.submit(forms()[1]);
}

function entry(index = 0): HTMLElement {
  const found = page.entries()[index];
  if (found === undefined) {
    throw new Error(`no file ${index}`);
  }
  return found;
}

describe("the page about a file or a community", () => {
  const inputs = () => forms().map((form) => form.querySelector("input")?.value);

  it("begins with the file", () => {
    const server = new FakeServer();
    const uri = "mxc://hs1.usir.test/AbCdEfGh0123";
    show(server, undefined, uri);
    expect(inputs()).toEqual([uri, ""]);
    expect(page.entries()).toHaveLength(1);
    expect(page.buttons(entry())).toContain(M.quarantine);
    expect(server.calls).toEqual([]);
  });

  it("begins with the community's files", async () => {
    const server = new FakeServer();
    server.answer("GET", FILES, 200, { v: 1, items: [file()] });
    show(server, undefined, SPACE);
    expect(inputs()).toEqual(["", SPACE]);
    await vi.waitFor(() => expect(page.entries()).toHaveLength(1));
    expect(server.calls).toHaveLength(1);
  });

  it("begins empty otherwise", () => {
    const server = new FakeServer();
    show(server);
    expect(inputs()).toEqual(["", ""]);
    expect(root.querySelector('[role="alert"]')).toBeNull();
    expect(server.calls).toEqual([]);
  });
});

describe("a file given by its address", () => {
  it("asks nothing for what is no mxc address", () => {
    const server = new FakeServer();
    show(server);
    for (const bad of [
      "https://hs1.usir.test/_matrix/media/v3/download/hs1.usir.test/AbC",
      "mxc://hs1.usir.test/a/b",
      "mxc://hs1.usir.test/a.b",
      "mxc://hs1 usir/abc",
      "mxc:///abc",
      `mxc://hs1.usir.test/${"a".repeat(256)}`,
      `mxc://${"a".repeat(256)}/abc`,
    ]) {
      address(bad);
      expect(root.textContent).toContain(M.badUri);
      expect(page.entries()).toEqual([]);
    }
    address("mxc://hs1.usir.test/AbCdEfGh0123");
    expect(root.textContent).not.toContain(M.badUri);
    expect(page.entries()).toHaveLength(1);
    expect(server.calls).toEqual([]);
  });

  it("is quarantined with a note, then the quarantine is lifted", async () => {
    const server = new FakeServer();
    server.answer("POST", `${FILE}/quarantine`, 200, { v: 1 });
    server.answer("DELETE", `${FILE}/quarantine`, 200, { v: 1 });
    show(server);
    address(" mxc://hs1.usir.test/AbCdEfGh0123 ");

    expect(entry().querySelector("h3")?.textContent).toBe("mxc://hs1.usir.test/AbCdEfGh0123");
    // Whether it is quarantined is not known: both are offered.
    expect(page.buttons(entry())).toEqual([F.show, M.quarantine, M.unquarantine, M.delete]);
    page.click(page.button(M.quarantine, entry()));
    expect(entry().textContent).toContain(M.quarantineHint);
    page.type(entry().querySelector("textarea"), "儿童不宜");
    page.submit(entry().querySelector("form"));

    expect(await called(server, "POST", `${FILE}/quarantine`)).toEqual({ v: 1, note: "儿童不宜" });
    await page.shows(M.quarantined);
    expect(page.buttons(entry())).toEqual([F.show, M.unquarantine, M.delete]);

    page.click(page.button(M.unquarantine, entry()));
    await called(server, "DELETE", `${FILE}/quarantine`);
    expect(server.callsTo("DELETE", `${FILE}/quarantine`)[0]?.init.body).toBeUndefined();
    await page.shows(M.unquarantined);
    expect(page.buttons(entry())).toEqual([F.show, M.quarantine, M.delete]);
  });

  it("is deleted only after a confirmation, and only when it is this server's", async () => {
    const server = new FakeServer();
    server.answer("DELETE", REMOTE, 409, { errcode: "USIR_GOVERNANCE_NOT_LOCAL" });
    server.answer("DELETE", FILE, 200, { v: 1 });
    show(server);

    address("mxc://hs2.usir.test/ZyXw_-9");
    page.click(page.button(M.delete, entry()));
    expect(entry().querySelector(".confirm")?.textContent).toBe(M.deleteHint);
    expect(server.calls).toEqual([]);
    page.click(page.button(M.confirmDelete, entry()));
    await page.shows(M.notLocal);
    expect(server.callsTo("DELETE", REMOTE)[0]?.init.body).toBeUndefined();

    address("mxc://hs1.usir.test/AbCdEfGh0123");
    expect(root.textContent).not.toContain(M.notLocal);
    page.click(page.button(M.delete, entry()));
    page.click(page.button(M.confirmDelete, entry()));
    await page.shows(M.deleted);
    expect(page.buttons(entry())).toEqual([]);
  });

  it("says when this server does not hold the file", async () => {
    const server = new FakeServer();
    server.answer("POST", `${REMOTE}/quarantine`, 404, { errcode: "M_NOT_FOUND" });
    show(server);
    address("mxc://hs2.usir.test/ZyXw_-9");
    page.click(page.button(M.quarantine, entry()));
    page.submit(entry().querySelector("form"));
    await page.shows(M.notFound);
    expect(server.callsTo("POST", `${REMOTE}/quarantine`)[0]?.body).toEqual({ v: 1 });
  });

  it("leaves the page when the backend session has ended", async () => {
    const server = new FakeServer();
    server.answer("DELETE", `${FILE}/quarantine`, 401, { errcode: "USIR_ADMIN_SESSION_INVALID" });
    const ended = vi.fn();
    show(server, ended);
    address("mxc://hs1.usir.test/AbCdEfGh0123");
    page.click(page.button(M.unquarantine, entry()));
    await vi.waitFor(() => expect(ended).toHaveBeenCalledOnce());
  });
});

describe("the files of a community", () => {
  it("are listed a page at a time, with the actions that fit each", async () => {
    const server = new FakeServer();
    server.answer("GET", FILES, 200, {
      v: 1,
      items: [file(), file({ claim_id: "cl_2", quarantined: true, media_type: undefined })],
      next_cursor: "cl_2",
    });
    server.answer("GET", `${FILES}?cursor=cl_2`, 200, {
      v: 1,
      items: [
        file({
          claim_id: "cl_3",
          mxc_uri: "mxc://hs1.usir.test/Other",
          size: 512,
          room_id: undefined,
          event_id: undefined,
        }),
      ],
    });
    server.answer("POST", `${FILE}/quarantine`, 200, { v: 1 });
    show(server);

    community(` ${SPACE} `);
    await vi.waitFor(() => expect(page.entries()).toHaveLength(2));
    expect(entry(0).querySelector(".meta")?.textContent).toBe(
      `${formatSize(2_400_000)} · image/png · ${M.uploaded("@alice:hs1.usir.test", formatTime(NOW))}`,
    );
    expect(entry(0).querySelector(".ids")?.textContent).toBe(`${M.inRoom(ROOM)} · ${EVENT}`);
    expect(page.buttons(entry(0))).toEqual([F.show, M.quarantine, M.delete]);
    expect(entry(1).textContent).toContain(M.quarantinedFlag);
    expect(page.buttons(entry(1))).toEqual([F.show, M.unquarantine, M.delete]);

    page.click(page.button(C.more));
    await vi.waitFor(() => expect(page.entries()).toHaveLength(3));
    expect(entry(2).querySelector(".meta")?.textContent).toContain("512 B");
    expect(entry(2).querySelector(".ids")).toBeNull();
    expect(page.buttons()).not.toContain(C.more);

    page.click(page.button(M.quarantine, entry(0)));
    page.submit(entry(0).querySelector("form"));
    await called(server, "POST", `${FILE}/quarantine`);
    await vi.waitFor(() =>
      expect(page.buttons(entry(0))).toEqual([F.show, M.unquarantine, M.delete]),
    );
  });

  it("asks nothing for what is no space ID", () => {
    const server = new FakeServer();
    show(server);
    community("#general:hs1.usir.test");
    expect(root.textContent).toContain(COMMUNITY_TEXT.badSpaceId);
    expect(server.calls).toEqual([]);
  });

  it("say when there is no such community, or the server cannot list files", async () => {
    const server = new FakeServer();
    server.queue(
      "GET",
      FILES,
      { status: 404, body: { errcode: "USIR_COMMUNITY_NOT_FOUND" } },
      { status: 404, body: { errcode: "M_UNRECOGNIZED" } },
      { status: 200, body: { v: 1, items: [] } },
    );
    show(server);
    community(SPACE);
    await page.shows(M.noCommunity);
    community(SPACE);
    await page.shows(M.noFileList);
    community(SPACE);
    await page.shows(C.empty);
    expect(root.textContent).not.toContain(M.noFileList);
  });

  it("drop an answer that comes after a later request", async () => {
    const server = new FakeServer();
    const other = `!${"t".repeat(43)}`;
    let release: () => void = () => {};
    const slow = new Promise<void>((resolve) => {
      release = resolve;
    });
    const fetcher = async (url: string, init: RequestInit) => {
      if (url === FILES) {
        await slow;
      }
      return server.fetch(url, init);
    };
    server.answer("GET", FILES, 200, { v: 1, items: [file()] });
    server.answer("GET", `${API}/communities/${encodeURIComponent(other)}/media`, 200, {
      v: 1,
      items: [],
    });
    render(<MediaPage api={new AdminApi(fetcher)} onSessionEnded={() => {}} />, root);

    community(SPACE);
    community(other);
    await page.shows(C.empty);
    release();
    await called(server, "GET", FILES);
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(page.entries()).toEqual([]);
    expect(root.textContent).toContain(C.empty);
  });
});
