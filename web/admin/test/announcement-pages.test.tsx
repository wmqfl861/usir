// SPDX-License-Identifier: AGPL-3.0-only
// The announcements page against a stand-in admin API: the list, publishing, changing and
// taking down, the limits, and text shown as text.
import { render } from "preact";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { AnnouncementsPage } from "../src/announcement-pages.tsx";
import type { Announcement } from "../src/announcements.ts";
import { AdminApi } from "../src/api.ts";
import {
  ANNOUNCEMENT_TEXT as A,
  COMMON_TEXT as C,
  formatTime,
  LANG_LABELS,
} from "../src/strings.ts";
import { called, dom } from "./dom.ts";
import { FakeServer } from "./fake.ts";

const LIST = "/_usir/admin/v1/announcements";
const NOW = 1_765_000_000_000;
const ID1 = "A".repeat(22);
const ID2 = "B".repeat(22);
const ID3 = "C".repeat(22);
const SHUTDOWN: Announcement = {
  id: ID1,
  ts: NOW,
  title: "停止服务的通知",
  body: "本服务器将于 2027 年 3 月 1 日停止服务。\n请在此之前导出聊天记录。",
  lang: "zh",
};
const MAINTENANCE: Announcement = { id: ID2, ts: NOW - 60_000, body: "今晚停机维护一小时。" };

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

function show(server: FakeServer, items: Announcement[], onSessionEnded: () => void = () => {}) {
  server.answer("GET", LIST, 200, { v: 1, items });
  render(
    <AnnouncementsPage api={new AdminApi(server.fetch)} onSessionEnded={onSessionEnded} />,
    root,
  );
}

/** The form of a new announcement, the first on the page. */
function publishForm(): HTMLFormElement {
  const found = root.querySelector<HTMLFormElement>("section form");
  if (found === null) {
    throw new Error("no form");
  }
  return found;
}

function field<T extends Element>(form: ParentNode | null | undefined, name: string): T {
  const found = form?.querySelector<T>(`[name='${name}']`);
  if (found === null || found === undefined) {
    throw new Error(`no field ${name}`);
  }
  return found;
}

function titles(): string[] {
  return page.entries().map((entry) => entry.querySelector("h3")?.textContent ?? "");
}

describe("the announcements page", () => {
  it("lists the announcements newest first, with their time, language and text", async () => {
    const server = new FakeServer();
    show(server, [MAINTENANCE, SHUTDOWN]);

    await vi.waitFor(() => expect(titles()).toEqual(["停止服务的通知", A.untitled]));
    const [first, second] = page.entries();
    expect(first?.textContent).toContain(A.updatedAt(formatTime(NOW)));
    expect(first?.textContent).toContain(LANG_LABELS.zh);
    expect(second?.textContent).toContain(LANG_LABELS[""]);
    expect(first?.querySelector("blockquote")?.textContent).toBe(SHUTDOWN.body);
    expect(root.textContent).toContain(A.hint);
    expect(root.querySelector(".usage")?.textContent).toMatch(/^共 2 条，约 0\.\d KB；/);
  });

  it("says when there is none", async () => {
    const server = new FakeServer();
    show(server, []);
    await page.shows(C.empty);
    expect(root.querySelector(".usage")?.textContent).toBe(A.usage(0, "0.0"));
  });

  it("publishes a trimmed body without an empty title or language, on top of the list", async () => {
    const server = new FakeServer();
    const made: Announcement = { id: ID3, ts: NOW + 1, body: "明早八点前恢复。" };
    server.answer("POST", LIST, 200, { v: 1, announcement: made });
    show(server, [SHUTDOWN]);
    await vi.waitFor(() => expect(titles()).toEqual(["停止服务的通知"]));

    page.type(field(publishForm(), "title"), "   ");
    page.type(field(publishForm(), "body"), "  明早八点前恢复。\n ");
    page.submit(publishForm());
    expect(await called(server, "POST", LIST)).toEqual({ v: 1, body: "明早八点前恢复。" });
    await vi.waitFor(() => expect(titles()).toEqual([A.untitled, "停止服务的通知"]));
    expect(field<HTMLTextAreaElement>(publishForm(), "body").value).toBe("");
    expect(root.querySelector(".usage")?.textContent).toContain("共 2 条");
  });

  it("publishes once however often the button is pressed meanwhile", async () => {
    const server = new FakeServer();
    show(server, []);
    await page.shows(C.empty);
    const answer = server.hold("POST", LIST);
    server.answer("POST", LIST, 200, { v: 1, announcement: MAINTENANCE });
    page.type(field(publishForm(), "body"), MAINTENANCE.body);
    const button = publishForm().querySelector<HTMLButtonElement>("button[type=submit]");
    page.click(button);
    expect(button?.disabled).toBe(true);
    page.click(button);
    answer();
    await vi.waitFor(() => expect(titles()).toEqual([A.untitled]));
    expect(server.callsTo("POST", LIST)).toHaveLength(1);
    expect(button?.disabled).toBe(false);
  });

  it("publishes with a title and a language", async () => {
    const server = new FakeServer();
    server.answer("POST", LIST, 200, { v: 1, announcement: SHUTDOWN });
    show(server, []);
    await page.shows(C.empty);

    page.type(field(publishForm(), "title"), " 停止服务的通知 ");
    page.type(field(publishForm(), "body"), SHUTDOWN.body);
    page.choose(field(publishForm(), "lang"), "zh");
    page.submit(publishForm());
    expect(await called(server, "POST", LIST)).toEqual({
      v: 1,
      title: "停止服务的通知",
      body: SHUTDOWN.body,
      lang: "zh",
    });
    await vi.waitFor(() => expect(titles()).toEqual(["停止服务的通知"]));
    expect(field<HTMLSelectElement>(publishForm(), "lang").value).toBe("");
  });

  it("asks for a body before calling the server", async () => {
    const server = new FakeServer();
    show(server, []);
    await page.shows(C.empty);
    page.type(field(publishForm(), "title"), "只有标题");
    page.type(field(publishForm(), "body"), " \n ");
    page.submit(publishForm());
    await page.shows(A.noBody);
    expect(server.callsTo("POST", LIST)).toEqual([]);
  });

  it("counts what was written in characters, as the server does", async () => {
    const server = new FakeServer();
    show(server, []);
    await page.shows(C.empty);
    page.type(field(publishForm(), "body"), " 停机📢 ");
    expect(publishForm().querySelector(".written")?.textContent).toBe(A.written(3));
  });

  it("says what to do when the list is full, and keeps what was written", async () => {
    const server = new FakeServer();
    server.answer("POST", LIST, 413, { errcode: "M_TOO_LARGE", error: "too large" });
    show(server, [SHUTDOWN]);
    await vi.waitFor(() => expect(titles()).toHaveLength(1));

    page.type(field(publishForm(), "body"), "又一条");
    page.submit(publishForm());
    await page.shows(A.full);
    expect(field<HTMLTextAreaElement>(publishForm(), "body").value).toBe("又一条");
    expect(titles()).toEqual(["停止服务的通知"]);
  });

  it("changes an announcement, which moves to the top and loses a cleared title", async () => {
    const server = new FakeServer();
    const changed: Announcement = {
      id: ID2,
      ts: NOW + 5,
      body: "今晚停机维护两小时。",
      lang: "en",
    };
    server.answer("PUT", `${LIST}/${ID2}`, 200, { v: 1, announcement: changed });
    show(server, [SHUTDOWN, { ...MAINTENANCE, title: "维护" }]);
    await vi.waitFor(() => expect(titles()).toEqual(["停止服务的通知", "维护"]));

    page.click(page.button(A.edit, page.entries()[1]));
    const form = page.entries()[1]?.querySelector("form");
    expect(form?.querySelector(".confirm")?.textContent).toBe(A.changeHint);
    expect(field<HTMLInputElement>(form, "title").value).toBe("维护");
    expect(field<HTMLTextAreaElement>(form, "body").value).toBe(MAINTENANCE.body);
    expect(field<HTMLSelectElement>(form, "lang").value).toBe("");

    page.type(field(form, "title"), "");
    page.type(field(form, "body"), "今晚停机维护两小时。");
    page.choose(field(form, "lang"), "en");
    page.submit(form);
    expect(await called(server, "PUT", `${LIST}/${ID2}`)).toEqual({
      v: 1,
      body: "今晚停机维护两小时。",
      lang: "en",
    });
    await vi.waitFor(() => expect(titles()).toEqual([A.untitled, "停止服务的通知"]));
    expect(page.entries()[0]?.querySelector("form")).toBeNull();
    expect(page.entries()[0]?.textContent).toContain(LANG_LABELS.en);
  });

  it("keeps a language the form does not offer", async () => {
    const server = new FakeServer();
    const japanese: Announcement = { ...SHUTDOWN, lang: "ja" };
    server.answer("PUT", `${LIST}/${ID1}`, 200, { v: 1, announcement: japanese });
    show(server, [japanese]);
    await vi.waitFor(() => expect(titles()).toHaveLength(1));
    expect(page.entries()[0]?.textContent).toContain("· ja");

    page.click(page.button(A.edit));
    const form = page.entries()[0]?.querySelector("form");
    const select = field<HTMLSelectElement>(form, "lang");
    expect([...select.options].map((option) => option.value)).toEqual(["", "zh", "en", "ja"]);
    expect(select.options[select.selectedIndex]?.textContent).toBe("ja");
    page.submit(form);
    expect(await called(server, "PUT", `${LIST}/${ID1}`)).toEqual({
      v: 1,
      title: SHUTDOWN.title,
      body: SHUTDOWN.body,
      lang: "ja",
    });
  });

  it("keeps the change open when the server refuses it", async () => {
    const server = new FakeServer();
    server.answer("PUT", `${LIST}/${ID1}`, 413, { errcode: "M_TOO_LARGE", error: "too large" });
    show(server, [SHUTDOWN]);
    await vi.waitFor(() => expect(titles()).toHaveLength(1));

    page.click(page.button(A.edit));
    const form = page.entries()[0]?.querySelector("form");
    page.type(field(form, "body"), "长".repeat(100));
    page.submit(form);
    await page.shows(A.full);
    expect(page.entries()[0]?.querySelector("form")).not.toBeNull();
    expect(page.entries()[0]?.querySelector("blockquote")?.textContent).toBe(SHUTDOWN.body);
    page.click(page.button(C.cancel, page.entries()[0]));
    expect(page.entries()[0]?.querySelector("form")).toBeNull();
  });

  it("takes one down after a confirmation", async () => {
    const server = new FakeServer();
    server.queue("DELETE", `${LIST}/${ID2}`, { status: 404, body: { errcode: "M_NOT_FOUND" } });
    server.answer("DELETE", `${LIST}/${ID2}`, 200, { v: 1 });
    show(server, [SHUTDOWN, MAINTENANCE]);
    await vi.waitFor(() => expect(titles()).toHaveLength(2));

    page.click(page.button(A.takeDown, page.entries()[1]));
    expect(page.entries()[1]?.querySelector(".confirm")?.textContent).toBe(A.takeDownHint);
    expect(server.callsTo("DELETE", `${LIST}/${ID2}`)).toEqual([]);
    page.click(page.button(A.takeDown, page.entries()[1]));
    await page.shows(A.gone);
    page.click(page.button(A.takeDown, page.entries()[1]));
    await vi.waitFor(() => expect(titles()).toEqual(["停止服务的通知"]));
    expect(server.callsTo("DELETE", `${LIST}/${ID2}`)[1]?.init.body).toBeUndefined();
  });

  it("shows titles and bodies as text, never as markup", async () => {
    const server = new FakeServer();
    const markup: Announcement = {
      id: ID1,
      ts: NOW,
      title: "<i>标题</i>",
      body: "<b>粗体</b>\n<img src=x onerror=alert(1)>",
    };
    show(server, [markup]);
    await vi.waitFor(() => expect(titles()).toEqual(["<i>标题</i>"]));
    const entry = page.entries()[0];
    expect(entry?.querySelector("i, b, img")).toBeNull();
    expect(entry?.querySelector("blockquote")?.textContent).toBe(markup.body);
  });

  it("reads the list again", async () => {
    const server = new FakeServer();
    show(server, [SHUTDOWN]);
    await vi.waitFor(() => expect(titles()).toHaveLength(1));
    server.answer("GET", LIST, 200, { v: 1, items: [] });
    page.click(page.button(C.reload));
    await page.shows(C.empty);
    expect(server.callsTo("GET", LIST)).toHaveLength(2);
  });

  it("says when the list cannot be read", async () => {
    const server = new FakeServer();
    server.failNetwork("GET", LIST);
    render(<AnnouncementsPage api={new AdminApi(server.fetch)} onSessionEnded={() => {}} />, root);
    await vi.waitFor(() => expect(root.querySelector("[role=alert]")).not.toBeNull());
    expect(root.querySelector(".usage")).toBeNull();
    expect(root.textContent).not.toContain(C.empty);
  });

  it("leaves the page when the backend session has ended", async () => {
    const server = new FakeServer();
    const ended = vi.fn();
    server.answer("GET", LIST, 401, { errcode: "USIR_ADMIN_SESSION_INVALID" });
    render(<AnnouncementsPage api={new AdminApi(server.fetch)} onSessionEnded={ended} />, root);
    await vi.waitFor(() => expect(ended).toHaveBeenCalled());
  });
});
