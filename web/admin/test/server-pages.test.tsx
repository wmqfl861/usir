// SPDX-License-Identifier: AGPL-3.0-only
// The page of blocked servers against a stand-in admin API: the list, blocking a server or
// a domain and lifting a block, each after a confirmation, and the note.
import { render } from "preact";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { AdminApi } from "../src/api.ts";
import type { BlockedServer } from "../src/governance.ts";
import { ServersPage } from "../src/server-pages.tsx";
import { COMMON_TEXT as C, formatTime, NOTICES, SERVER_TEXT as S } from "../src/strings.ts";
import { called, dom } from "./dom.ts";
import { FakeServer } from "./fake.ts";

const API = "/_usir/admin/v1";
const LIST = `${API}/blocked_servers`;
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

function show(
  server: FakeServer,
  items: BlockedServer[],
  { about, onSessionEnded = () => {} }: { about?: string; onSessionEnded?: () => void } = {},
) {
  server.answer("GET", LIST, 200, { v: 1, items });
  const props = { about, onSessionEnded };
  render(<ServersPage api={new AdminApi(server.fetch)} {...props} />, root);
}

function form(): HTMLFormElement {
  const found = root.querySelector<HTMLFormElement>("section form");
  if (found === null) {
    throw new Error("no form");
  }
  return found;
}

/** Submits the form and confirms the warning about the entry it now shows. */
function block(entry: string) {
  page.submit(form());
  expect(root.querySelector("section .confirm")?.textContent).toBe(S.confirmBlock(entry));
  expect(root.querySelector("[role=alert]")).toBeNull();
  page.click(page.button(S.confirm));
}

function names(): string[] {
  return page.entries().map((entry) => entry.querySelector("h3")?.textContent ?? "");
}

const SPAM: BlockedServer = { entry: "spam.example", note: "群发广告", blocked_ts: NOW };

describe("the blocked servers", () => {
  it("are listed by entry with their time and note", async () => {
    const server = new FakeServer();
    show(server, [{ entry: "*.bad.example", blocked_ts: NOW - 1 }, SPAM]);

    await vi.waitFor(() => expect(names()).toEqual(["*.bad.example", "spam.example"]));
    expect(page.entries()[1]?.textContent).toContain(S.blockedAt(formatTime(NOW)));
    expect(page.entries()[1]?.textContent).toContain(C.note("群发广告"));
    expect(page.entries()[0]?.querySelector(".note")).toBeNull();
    expect(root.textContent).toContain(S.hint);
  });

  it("take a server in lower case, or every server below a domain, with a note", async () => {
    const server = new FakeServer();
    server.answer("PUT", `${LIST}/spam.example`, 200, { v: 1, server: SPAM });
    server.answer("PUT", `${LIST}/*.bad.example`, 200, {
      v: 1,
      server: { entry: "*.bad.example", blocked_ts: NOW + 1 },
    });
    server.answer("PUT", `${LIST}/zzzz.example`, 200, {
      v: 1,
      server: { entry: "zzzz.example", blocked_ts: NOW + 2 },
    });
    show(server, [{ entry: "zzz.example", blocked_ts: NOW - 1 }]);
    await vi.waitFor(() => expect(names()).toEqual(["zzz.example"]));

    page.type(form().querySelector("input"), " Spam.Example ");
    page.type(form().querySelector("textarea"), " 群发广告 ");
    block("spam.example");
    expect(await called(server, "PUT", `${LIST}/spam.example`)).toEqual({
      v: 1,
      note: "群发广告",
    });
    await vi.waitFor(() => expect(names()).toEqual(["spam.example", "zzz.example"]));
    expect((form().querySelector("input") as HTMLInputElement).value).toBe("");
    expect((form().querySelector("textarea") as HTMLTextAreaElement).value).toBe("");
    expect(root.querySelector("section .confirm")).toBeNull();

    page.type(form().querySelector("input"), "*.bad.example");
    block("*.bad.example");
    expect(await called(server, "PUT", `${LIST}/*.bad.example`)).toEqual({ v: 1 });
    await vi.waitFor(() =>
      expect(names()).toEqual(["*.bad.example", "spam.example", "zzz.example"]),
    );

    page.type(form().querySelector("input"), "zzzz.example");
    block("zzzz.example");
    await vi.waitFor(() =>
      expect(names()).toEqual(["*.bad.example", "spam.example", "zzz.example", "zzzz.example"]),
    );
  });

  it("begin with the server that the page is about in the form, and block nothing yet", async () => {
    const server = new FakeServer();
    server.answer("PUT", `${LIST}/spam.example`, 200, { v: 1, server: SPAM });
    show(server, [], { about: "spam.example" });
    await page.shows(C.empty);
    expect((form().querySelector("input") as HTMLInputElement).value).toBe("spam.example");
    expect(root.querySelector("section .confirm")).toBeNull();
    block("spam.example");
    await vi.waitFor(() => expect(names()).toEqual(["spam.example"]));
  });

  it("take nothing before the confirmation, and ask again about another entry", async () => {
    const server = new FakeServer();
    server.answer("PUT", `${LIST}/spam.example`, 200, { v: 1, server: SPAM });
    show(server, []);
    await page.shows(C.empty);

    page.type(form().querySelector("input"), "spam.exampel");
    page.submit(form());
    await page.shows(S.confirmBlock("spam.exampel"));
    page.click(page.button(C.cancel));
    await vi.waitFor(() => expect(root.querySelector(".confirm")).toBeNull());
    expect((form().querySelector("input") as HTMLInputElement).value).toBe("spam.exampel");

    page.submit(form());
    await page.shows(S.confirmBlock("spam.exampel"));
    page.type(form().querySelector("input"), "spam.example");
    await vi.waitFor(() => expect(root.querySelector(".confirm")).toBeNull());
    expect(server.calls).toHaveLength(1); // the list
    block("spam.example");
    await vi.waitFor(() => expect(names()).toEqual(["spam.example"]));
  });

  it("change only their note without a confirmation when entered again", async () => {
    const server = new FakeServer();
    server.answer("PUT", `${LIST}/spam.example`, 200, {
      v: 1,
      server: { ...SPAM, note: "还在群发" },
    });
    show(server, [SPAM]);
    await vi.waitFor(() => expect(names()).toEqual(["spam.example"]));
    page.type(form().querySelector("input"), "SPAM.example");
    page.type(form().querySelector("textarea"), "还在群发");
    page.submit(form());
    expect(await called(server, "PUT", `${LIST}/spam.example`)).toEqual({
      v: 1,
      note: "还在群发",
    });
    await page.shows(C.note("还在群发"));
    expect(names()).toEqual(["spam.example"]);
  });

  it("refuse what is no entry without asking", async () => {
    const server = new FakeServer();
    show(server, []);
    await page.shows(C.empty);
    for (const bad of ["spam.example:8448", "*.", "spam example", "https://spam.example", "**.x"]) {
      page.type(form().querySelector("input"), bad);
      page.submit(form());
      await page.shows(S.badEntry);
      expect(root.querySelector(".confirm")).toBeNull();
    }
    expect(server.calls).toHaveLength(1);
  });

  it("cannot hold this server itself", async () => {
    const server = new FakeServer();
    server.answer("PUT", `${LIST}/hs1.usir.test`, 400, { errcode: "M_INVALID_PARAM" });
    show(server, []);
    await page.shows(C.empty);
    page.type(form().querySelector("input"), "hs1.usir.test");
    block("hs1.usir.test");
    await page.shows(S.own);
    expect((form().querySelector("input") as HTMLInputElement).value).toBe("hs1.usir.test");
  });

  it("change their note, and lose their block after a confirmation", async () => {
    const server = new FakeServer();
    server.queue("PUT", `${LIST}/spam.example`, {
      status: 500,
      body: { errcode: "M_UNKNOWN" },
    });
    server.answer("PUT", `${LIST}/spam.example`, 200, {
      v: 1,
      server: { ...SPAM, note: "群发广告，屡教不改" },
    });
    server.queue("DELETE", `${LIST}/spam.example`, {
      status: 404,
      body: { errcode: "M_NOT_FOUND" },
    });
    server.answer("DELETE", `${LIST}/spam.example`, 200, { v: 1 });
    show(server, [SPAM, { entry: "scam.example", note: "诈骗", blocked_ts: NOW }]);
    await vi.waitFor(() => expect(names()).toEqual(["spam.example", "scam.example"]));

    page.click(page.button(S.editNote, page.entries()[0]));
    const note = page.entries()[0]?.querySelector("textarea") as HTMLTextAreaElement;
    expect(note.value).toBe("群发广告");
    page.type(note, "群发广告，屡教不改");
    page.submit(page.entries()[0]?.querySelector("form"));
    const failure = () => page.entries()[0]?.querySelector("[role=alert]")?.textContent;
    await vi.waitFor(() => expect(failure()).toBe(NOTICES.unknown));
    expect(note.value).toBe("群发广告，屡教不改");
    page.submit(page.entries()[0]?.querySelector("form"));
    expect(await called(server, "PUT", `${LIST}/spam.example`, 2)).toEqual({
      v: 1,
      note: "群发广告，屡教不改",
    });
    await page.shows(C.note("群发广告，屡教不改"));
    expect(failure()).toBeUndefined();
    expect(names()).toEqual(["spam.example", "scam.example"]);
    expect(page.entries()[1]?.textContent).toContain(C.note("诈骗"));

    page.click(page.button(S.unblock, page.entries()[0]));
    expect(page.entries()[0]?.querySelector(".confirm")?.textContent).toBe(S.unblockHint);
    expect(server.callsTo("DELETE", `${LIST}/spam.example`)).toEqual([]);
    page.click(page.button(S.unblock, page.entries()[0]));
    await page.shows(S.notFound);
    page.click(page.button(S.unblock, page.entries()[0]));
    await vi.waitFor(() => expect(names()).toEqual(["scam.example"]));
    expect(server.callsTo("DELETE", `${LIST}/spam.example`)[1]?.init.body).toBeUndefined();
  });

  it("leave the page when the backend session has ended", async () => {
    const server = new FakeServer();
    server.answer("GET", LIST, 401, { errcode: "USIR_ADMIN_SESSION_INVALID" });
    const ended = vi.fn();
    render(<ServersPage api={new AdminApi(server.fetch)} onSessionEnded={ended} />, root);
    await vi.waitFor(() => expect(ended).toHaveBeenCalledOnce());
  });
});
