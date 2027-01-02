// SPDX-License-Identifier: AGPL-3.0-only
// Looking at one file: what is asked of the server and when, what the page shows of the
// answer, and that nothing of it stays once the operator has closed the file.
import { render } from "preact";
import { act } from "preact/test-utils";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { AdminApi, type Fetch } from "../src/api.ts";
import { FileActions } from "../src/file-entry.tsx";
import type { Attachment, FileKeys } from "../src/files.ts";
import {
  COMMON_TEXT as C,
  FILE_TEXT as F,
  formatSize,
  MEDIA_TEXT as M,
  NOTICES,
} from "../src/strings.ts";
import { called, dom } from "./dom.ts";
import { FakeServer } from "./fake.ts";

const FILE = "/_usir/admin/v1/media/hs2.usir.test/AbCdEfGh0123";
const VIEW = `${FILE}/view`;
const TARGET = { serverName: "hs2.usir.test", mediaId: "AbCdEfGh0123" };
const NOT_HELD = { errcode: "USIR_GOVERNANCE_MEDIA_NOT_HELD", error: "for developers only" };
const REPORT_ID = "r_7Kq2VxZ1aB3cD4eF5gH6jw";
const OTHER_REPORT_ID = "r_0a1b2c3d4e5f6g7h8i9jAw";

const ascii = (text: string) => Uint8Array.from(text, (char) => char.charCodeAt(0));
const GIF = ascii("GIF89a\x01\x00\x01\x00\x80\x00\x00");
const VOICE = ascii(`OggS${"\x00".repeat(22)}\x01\x13OpusHead`);
const VIDEO = ascii("\x00\x00\x00\x1cftypisom\x00\x00\x02\x00");
const PAGE = ascii("<!DOCTYPE html><script>parent.close()</script>");

let root: HTMLElement;
let page: ReturnType<typeof dom>;
let made: Map<string, Blob>;
let revoked: string[];

beforeEach(() => {
  root = document.createElement("div");
  document.body.append(root);
  page = dom(root);
  made = new Map();
  revoked = [];
  vi.spyOn(URL, "createObjectURL").mockImplementation((source) => {
    const url = `blob:https://hs1.usir.test/${made.size + 1}`;
    made.set(url, source as Blob);
    return url;
  });
  vi.spyOn(URL, "revokeObjectURL").mockImplementation((url) => {
    revoked.push(url);
  });
});

afterEach(() => {
  act(() => render(null, root)); // with the clean-up, or it falls into the next test
  root.remove();
  vi.restoreAllMocks();
});

interface Shown {
  keys?: Attachment["keys"];
  ended?: () => void;
  reportId?: string | null | undefined;
}

function show(fetcher: Fetch, { keys = null, ended = () => {}, reportId }: Shown = {}) {
  render(
    <FileActions
      api={new AdminApi(fetcher)}
      onSessionEnded={ended}
      target={TARGET}
      reportId={reportId}
      keys={keys}
      quarantined={null}
    />,
    root,
  );
}

/** A server that gives these bytes, and the page after the operator asked for them. */
async function opened(
  stored: Uint8Array,
  { keptFor, ...shown }: Shown & { keptFor?: string | undefined } = {},
): Promise<FakeServer> {
  const server = new FakeServer();
  const headers = keptFor === undefined ? {} : { "Usir-Kept-For-Report": keptFor };
  server.answer("POST", VIEW, 200, stored, headers);
  show(server.fetch, shown);
  page.click(page.button(F.show));
  await page.shows(F.close);
  return server;
}

/** ``content`` as an app encrypts it, and what the message says to open it with. */
async function encrypted(content: Uint8Array<ArrayBuffer>) {
  const key = new Uint8Array(32).fill(7);
  const iv = new Uint8Array(16).fill(9, 0, 8);
  const way = { name: "AES-CTR", counter: iv, length: 128 };
  const usable = await crypto.subtle.importKey("raw", key, "AES-CTR", false, ["encrypt"]);
  const stored = new Uint8Array(await crypto.subtle.encrypt(way, usable, content));
  const sha256 = new Uint8Array(await crypto.subtle.digest("SHA-256", stored));
  return { stored, keys: { key, iv, sha256 } satisfies FileKeys };
}

const bytesOf = async (blob: Blob | undefined) => new Uint8Array((await blob?.arrayBuffer()) ?? []);

describe("a file", () => {
  it("comes only when the operator asks, and is shown as what its bytes are", async () => {
    const server = new FakeServer();
    server.answer("POST", VIEW, 200, GIF);
    show(server.fetch);
    expect(server.calls).toEqual([]);

    page.click(page.button(F.show));
    expect(root.textContent).toContain(F.loading);
    expect(await called(server, "POST", VIEW)).toEqual({ v: 1 });
    await page.shows(F.close);
    const [url = "", blob] = [...made][0] ?? [];
    expect(blob?.type).toBe("image/gif");
    expect(await bytesOf(blob)).toEqual(GIF);
    expect(root.querySelector("img")?.getAttribute("src")).toBe(url);
    expect(root.querySelector("img")?.alt).toBe(F.picture);

    const link = root.querySelector("a");
    expect(link?.getAttribute("href")).toBe(url);
    expect(link?.getAttribute("download")).toBe("AbCdEfGh0123.gif");
    expect(link?.textContent).toBe(F.save("AbCdEfGh0123.gif"));
    expect(root.textContent).toContain(formatSize(GIF.length));
    expect(root.textContent).not.toContain(F.unchecked);
    expect(root.textContent).not.toContain(F.saveHint);
    expect(server.calls).toHaveLength(1);
  });

  it.each([
    ["audio", "ogg", VOICE],
    ["video", "mp4", VIDEO],
  ])("of %s has the browser's controls and does not start by itself", async (tag, ext, stored) => {
    await opened(stored);
    const player = root.querySelector(tag);
    expect(player?.getAttribute("src")).toBe([...made.keys()][0]);
    expect(player?.hasAttribute("controls")).toBe(true);
    expect(player?.hasAttribute("autoplay")).toBe(false);
    expect(root.querySelector("a")?.getAttribute("download")).toBe(`AbCdEfGh0123.${ext}`);
  });

  it("of no kind the page knows can only be saved, under a name that runs nothing", async () => {
    await opened(PAGE);
    expect(root.querySelector("img, audio, video, iframe, object, embed")).toBeNull();
    expect(root.textContent).toContain(F.unknownOrEncrypted);
    expect(root.textContent).toContain(F.saveHint);
    expect([...made.values()][0]?.type).toBe("application/octet-stream");
    expect(root.querySelector("a")?.getAttribute("download")).toBe("AbCdEfGh0123.bin");
  });

  it.each([
    ["img", GIF],
    ["audio", VOICE],
    ["video", VIDEO],
  ])("can still be saved when the browser cannot show it (%s)", async (tag, stored) => {
    await opened(stored);
    expect(root.textContent).not.toContain(F.broken);
    act(() => {
      root.querySelector(tag)?.dispatchEvent(new Event("error"));
    });
    await page.shows(F.broken);
    expect(root.querySelector(tag)).toBeNull();
    expect(root.querySelector("a")?.getAttribute("href")).toBe([...made.keys()][0]);
  });
});

describe("an encrypted file", () => {
  it("is opened in the page: the server gets no key", async () => {
    const { stored, keys } = await encrypted(GIF);
    const server = await opened(stored, { keys, reportId: REPORT_ID });
    expect(server.calls.map((call) => call.init.body)).toEqual([
      `{"v":1,"report_id":"${REPORT_ID}"}`,
    ]);
    expect(await bytesOf([...made.values()][0])).toEqual(GIF);
    expect(root.querySelector("img")).not.toBeNull();
  });

  it("is said to be another one when it is not what the message was sent with", async () => {
    const { keys } = await encrypted(GIF);
    await opened(GIF, { keys });
    expect(root.textContent).toContain(F.other);
    expect(made.size).toBe(0);
    expect(root.querySelector("a, img")).toBeNull();
    page.click(page.button(F.close));
    expect(page.buttons()).toContain(F.show);
  });

  it("of no kind the page knows is not taken for a mere ciphertext", async () => {
    const { stored, keys } = await encrypted(PAGE);
    await opened(stored, { keys });
    expect(root.textContent).toContain(F.unknown);
    expect(root.textContent).not.toContain(F.unknownOrEncrypted);
  });

  it("cannot be opened with half a key, but quarantined it can be", () => {
    show(new FakeServer().fetch, { keys: "incomplete" });
    expect(root.textContent).toContain(F.incomplete);
    expect(page.buttons()).toEqual([M.quarantine, M.unquarantine, M.delete]);
  });
});

describe("a file of another server that this one holds no copy of", () => {
  it("is asked for there only when the operator says so", async () => {
    const server = new FakeServer();
    server.queue("POST", VIEW, { status: 404, body: NOT_HELD }, { status: 200, body: GIF });
    show(server.fetch);
    page.click(page.button(F.show));
    await page.shows(F.notHeld(TARGET.serverName));
    expect(root.textContent).not.toContain(M.notFound);
    expect(server.calls).toHaveLength(1);

    page.click(page.button(F.fetch(TARGET.serverName)));
    expect(await called(server, "POST", VIEW, 2)).toEqual({ v: 1, fetch: true });
    await page.shows(F.unchecked); // nothing vouches for these bytes
    expect(root.querySelector("img")).not.toBeNull();
  });

  it("needs no such word when it is encrypted: its hash was checked", async () => {
    const { stored, keys } = await encrypted(GIF);
    const server = new FakeServer();
    server.queue("POST", VIEW, { status: 404, body: NOT_HELD }, { status: 200, body: stored });
    show(server.fetch, { keys });
    page.click(page.button(F.show));
    await page.shows(F.notHeld(TARGET.serverName));
    page.click(page.button(F.fetch(TARGET.serverName)));
    await page.shows(F.close);
    expect(root.querySelector("img")).not.toBeNull();
    expect(root.textContent).not.toContain(F.unchecked);
  });

  it("can be left there", async () => {
    const server = new FakeServer();
    server.answer("POST", VIEW, 404, NOT_HELD);
    show(server.fetch);
    page.click(page.button(F.show));
    await page.shows(F.notHeld(TARGET.serverName));
    page.click(page.button(C.cancel));
    expect(page.buttons()).toContain(F.show);
    expect(server.calls).toHaveLength(1);
  });
});

describe("where a file comes from", () => {
  /** What the page says about it, and whether that is a warning. */
  function note(): [string | null | undefined, boolean] {
    const [warning, hint] = [root.querySelector("p.confirm"), root.querySelector("p.hint")];
    return [(warning ?? hint)?.textContent, warning !== null];
  }

  it.each([
    ["kept for this report", REPORT_ID, REPORT_ID, F.kept, false],
    ["not kept for this report", REPORT_ID, undefined, `${F.notKept}${F.unchecked}`, true],
    [
      "kept only for another report",
      REPORT_ID,
      OTHER_REPORT_ID,
      `${F.keptForOther(OTHER_REPORT_ID)}${F.unchecked}`,
      true,
    ],
    ["of a report of the directory", null, undefined, F.unchecked, true],
    [
      "of a report of the directory, kept for one of this server",
      null,
      OTHER_REPORT_ID,
      `${F.keptForOther(OTHER_REPORT_ID)}${F.unchecked}`,
      true,
    ],
    ["found by its address", undefined, OTHER_REPORT_ID, F.keptForOther(OTHER_REPORT_ID), false],
  ])("is said of one %s", async (_which, reportId, keptFor, text, warns) => {
    await opened(GIF, { reportId, keptFor });
    expect(root.querySelector("img")).not.toBeNull();
    expect(note()).toEqual([text, warns]);
  });

  it.each([
    ["kept for this report", REPORT_ID, F.kept],
    ["not kept", undefined, F.notKept],
    ["kept only for another report", OTHER_REPORT_ID, F.keptForOther(OTHER_REPORT_ID)],
  ])("needs no warning when it is encrypted: %s", async (_which, keptFor, text) => {
    const { stored, keys } = await encrypted(GIF);
    await opened(stored, { keys, reportId: REPORT_ID, keptFor });
    expect(root.querySelector("img")).not.toBeNull();
    expect(note()).toEqual([text, false]);
  });
});

describe("a file that does not come", () => {
  it.each([
    [404, "M_NOT_FOUND", M.notFound],
    [502, "M_UNKNOWN", M.unreachable],
    [502, "M_TOO_LARGE", M.tooLarge],
  ])("is explained: %d %s", async (status, errcode, notice) => {
    const server = new FakeServer();
    server.answer("POST", VIEW, status, { errcode, error: "for developers only" });
    show(server.fetch);
    page.click(page.button(F.show));
    await page.shows(notice);
    expect(root.textContent).not.toContain("for developers only");
    expect(page.buttons()).toContain(F.show); // to try again
  });

  it("is a network failure also when it breaks off in the middle", async () => {
    show(async () => {
      const body = new ReadableStream({
        start: (stream) => {
          stream.enqueue(GIF.slice(0, 6));
          stream.error(new TypeError("broke off"));
        },
      });
      return new Response(body, { status: 200 });
    });
    page.click(page.button(F.show));
    await page.shows(NOTICES.network);
    expect(made.size).toBe(0);
  });

  it("ends the visit when the session has ended", async () => {
    const server = new FakeServer();
    const ended = vi.fn();
    server.answer("POST", VIEW, 401, { errcode: "M_MISSING_TOKEN" });
    show(server.fetch, { ended });
    page.click(page.button(F.show));
    await vi.waitFor(() => expect(ended).toHaveBeenCalledTimes(1));
  });
});

describe("nothing of a file stays", () => {
  it("once the operator has closed it", async () => {
    await opened(GIF);
    page.click(page.button(F.close));
    expect(revoked).toEqual([...made.keys()]);
    expect(root.querySelector("img, a")).toBeNull();
    page.click(page.button(F.show)); // it comes, and is recorded, anew
    await page.shows(F.close);
    expect(made.size).toBe(2);
  });

  it("once the page is another", async () => {
    await opened(GIF);
    act(() => render(null, root));
    expect(revoked).toEqual([...made.keys()]);
  });

  it("when the operator leaves before it has come", async () => {
    let signal: AbortSignal | null | undefined;
    let give: (answer: Response) => void = () => {};
    show((_url, init) => {
      signal = init.signal;
      return new Promise((resolve) => {
        give = resolve;
      });
    });
    page.click(page.button(F.show));
    await page.shows(F.loading);
    page.click(page.button(C.cancel));
    expect(signal?.aborted).toBe(true);
    expect(page.buttons()).toContain(F.show);
    await act(async () => {
      give(new Response(GIF)); // it had come at that very moment
      await new Promise((resolve) => setTimeout(resolve, 20));
    });
    expect(made.size).toBe(0);
    expect(page.buttons()).toContain(F.show);
    expect(root.querySelector(".error, .look")).toBeNull();
  });

  it("once it is deleted", async () => {
    const server = await opened(GIF);
    server.answer("DELETE", FILE, 200, { v: 1 });
    page.click(page.button(M.delete));
    page.click(page.button(M.confirmDelete));
    await page.shows(M.deleted);
    expect(revoked).toEqual([...made.keys()]);
    expect(page.buttons()).toEqual([]);
  });
});
