// SPDX-License-Identifier: AGPL-3.0-only
// The invite codes page against a stand-in admin API: whether registering needs a code,
// issuing one with a number of uses and an expiry, the list of every code with its
// state, and revoking one after a confirmation.
import { render } from "preact";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { AdminApi } from "../src/api.ts";
import type { InviteCode, Tunable } from "../src/config.ts";
import { InvitesPage } from "../src/invite-pages.tsx";
import {
  COMMON_TEXT as C,
  CONFIG_TEXT,
  formatTime,
  INVITE_TEXT as I,
  INVITE_STATES,
  NOTICES,
} from "../src/strings.ts";
import { called, dom } from "./dom.ts";
import { FakeServer } from "./fake.ts";

const API = "/_usir/admin/v1";
const LIST = `${API}/invite_codes`;
const CONFIG = `${API}/config`;
const NOW = 1_765_000_000_000;
const DAY = 86_400_000;

const REQUIRED: Tunable = {
  value: false,
  default: false,
  type: "boolean",
  description: "注册新账号必须有邀请码",
};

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

function code(prefix: string, fields: Partial<InviteCode> = {}): InviteCode {
  return { v: 1, code: `${prefix}-2XRA-9WEH`, uses: 0, created_ts: NOW - DAY, ...fields };
}

function show(server: FakeServer, items: InviteCode[], onSessionEnded: () => void = () => {}) {
  // This computer's clock, which is the real one, says something else.
  server.now = () => NOW;
  server.answer("GET", LIST, 200, { v: 1, items });
  server.answer("GET", CONFIG, 200, {
    v: 1,
    values: { "auth.invite_code_required": REQUIRED, "auth.registration_key": REQUIRED },
  });
  render(<InvitesPage api={new AdminApi(server.fetch)} onSessionEnded={onSessionEnded} />, root);
}

function codes(): string[] {
  return page.entries().map((entry) => entry.querySelector("h3")?.textContent ?? "");
}

function stateOf(entry: HTMLElement | undefined): string | undefined {
  return entry?.querySelector(".meta strong")?.textContent ?? undefined;
}

/** The page's section under the heading ``title``. */
function section(title: string): HTMLElement {
  const found = [...root.querySelectorAll("section")].find(
    (candidate) => candidate.querySelector("h3")?.textContent === title,
  );
  if (found === undefined) {
    throw new Error(`no section ${title}`);
  }
  return found;
}

function issueForm(): HTMLFormElement {
  const found = section(I.create).querySelector("form");
  if (found === null) {
    throw new Error("no form");
  }
  return found;
}

/** The confirmation's button in the first entry. */
const confirmRevoke = () =>
  page.button(I.revoke, page.entries()[0]?.querySelector(".note-form") ?? undefined);

const usesInput = () => issueForm().querySelectorAll("input")[0];
const expiryInput = () => issueForm().querySelectorAll("input")[1];

/** The datetime-local text of a time, in the test's time zone. */
function local(ts: number): string {
  const d = new Date(ts);
  const two = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${two(d.getMonth() + 1)}-${two(d.getDate())}T${two(d.getHours())}:${two(d.getMinutes())}`;
}

describe("the invite codes page", () => {
  it("switches whether registering needs a code, as one of the tunables", async () => {
    const server = new FakeServer();
    show(server, []);
    const toggle = () => root.querySelector<HTMLInputElement>("li.tunable input[type=checkbox]");
    await vi.waitFor(() => expect(toggle()).not.toBeNull());
    expect(root.querySelectorAll("li.tunable")).toHaveLength(1);
    expect(root.textContent).toContain(I.required);

    page.click(toggle());
    server.answer("PATCH", CONFIG, 200, {
      v: 1,
      values: { "auth.invite_code_required": { ...REQUIRED, value: true } },
    });
    page.click(page.button(CONFIG_TEXT.saveCount(1)));

    expect(await called(server, "PATCH", CONFIG)).toEqual({
      v: 1,
      values: { "auth.invite_code_required": true },
    });
    await page.shows(CONFIG_TEXT.saved);
  });

  it("lists every code with its state, uses, expiry and time", async () => {
    show(new FakeServer(), [
      code("AAAA", { uses: 2 }),
      code("BBBB", { revoked: true }),
      code("CCCC", { expires_ts: NOW - 1 }),
      code("DDDD", { max_uses: 3, uses: 3 }),
      code("EEEE", { max_uses: 3, uses: 1, expires_ts: NOW + DAY }),
    ]);

    await vi.waitFor(() => expect(codes()).toHaveLength(5));
    const [unlimited, revoked, expired, usedUp, limited] = page.entries();
    expect(page.entries().map(stateOf)).toEqual([
      INVITE_STATES.usable,
      INVITE_STATES.revoked,
      INVITE_STATES.expired,
      INVITE_STATES.used_up,
      INVITE_STATES.usable,
    ]);
    const facts = (entry?: HTMLElement) => entry?.querySelector(".meta")?.textContent?.split(" · ");
    const created = I.createdAt(formatTime(NOW - DAY));
    expect(facts(unlimited)).toEqual([INVITE_STATES.usable, I.uses(2), created]);
    expect(facts(limited)).toEqual([
      INVITE_STATES.usable,
      I.usesOf(1, 3),
      I.expiresAt(formatTime(NOW + DAY)),
      created,
    ]);
    // Every code that is not revoked yet can be revoked, an expired or used up one too.
    expect(page.buttons(revoked)).toEqual([]);
    for (const entry of [unlimited, expired, usedUp, limited]) {
      expect(page.buttons(entry)).toEqual([I.revoke]);
    }
  });

  it("reads the next page and says when there are none", async () => {
    const server = new FakeServer();
    show(server, []);
    await page.shows(C.empty);

    server.answer("GET", LIST, 200, { v: 1, items: [code("AAAA")], next_cursor: "c1" });
    server.answer("GET", `${LIST}?cursor=c1`, 200, { v: 1, items: [code("BBBB")] });
    page.click(page.button(C.reload, section(I.list)));
    await vi.waitFor(() => expect(codes()).toEqual(["AAAA-2XRA-9WEH"]));
    page.click(page.button(C.more));

    await vi.waitFor(() => expect(codes()).toEqual(["AAAA-2XRA-9WEH", "BBBB-2XRA-9WEH"]));
    expect(page.buttons()).not.toContain(C.more);
  });

  it("issues a code with the uses and expiry typed, shows it and puts it in order", async () => {
    const server = new FakeServer();
    const expiry = NOW + 7 * DAY;
    // datetime-local has minutes: the time sent is that minute's start.
    const sent = new Date(local(expiry)).getTime();
    show(server, [code("AAAA"), code("ZZZZ")]);
    await vi.waitFor(() => expect(codes()).toHaveLength(2));
    server.answer("POST", LIST, 200, code("MMMM", { max_uses: 5, expires_ts: sent }));

    page.type(usesInput(), " 5 ");
    page.type(expiryInput(), local(expiry));
    page.submit(issueForm());

    expect(await called(server, "POST", LIST)).toEqual({ v: 1, max_uses: 5, expires_ts: sent });
    await vi.waitFor(() =>
      expect(root.querySelector(".issued code.code")?.textContent).toBe("MMMM-2XRA-9WEH"),
    );
    expect(codes()).toEqual(["AAAA-2XRA-9WEH", "MMMM-2XRA-9WEH", "ZZZZ-2XRA-9WEH"]);
    expect(usesInput()?.value).toBe("");
    expect(expiryInput()?.value).toBe("");
  });

  it("issues one code however often the button is pressed meanwhile", async () => {
    const server = new FakeServer();
    show(server, []);
    await page.shows(C.empty);
    const answer = server.hold("POST", LIST);
    server.answer("POST", LIST, 200, code("NEWA"));
    const button = issueForm().querySelector<HTMLButtonElement>("button[type=submit]");
    page.click(button);
    expect(button?.disabled).toBe(true);
    page.click(button);
    answer();
    await vi.waitFor(() => expect(codes()).toEqual(["NEWA-2XRA-9WEH"]));
    expect(server.callsTo("POST", LIST)).toHaveLength(1);
    expect(button?.disabled).toBe(false);
  });

  it("says when no code was issued, and keeps what was typed for another try", async () => {
    const server = new FakeServer();
    show(server, []);
    await page.shows(C.empty);
    server.answer("POST", LIST, 500, { errcode: "M_UNKNOWN" });
    page.type(usesInput(), "3");
    page.submit(issueForm());
    await page.shows(NOTICES.unknown);
    expect(usesInput()?.value).toBe("3");
    expect(codes()).toEqual([]);

    server.answer("POST", LIST, 200, code("NEWA", { max_uses: 3 }));
    page.submit(issueForm());
    await vi.waitFor(() => expect(codes()).toEqual(["NEWA-2XRA-9WEH"]));
    expect(server.callsTo("POST", LIST).map(({ body }) => body)).toEqual([
      { v: 1, max_uses: 3 },
      { v: 1, max_uses: 3 },
    ]);
    expect(root.querySelector("[role=alert]")).toBeNull();
    expect(usesInput()?.value).toBe("");

    // The last one does not stand there as if it were the new one.
    expect(root.querySelector(".issued")?.textContent).toContain("NEWA-2XRA-9WEH");
    server.answer("POST", LIST, 500, { errcode: "M_UNKNOWN" });
    page.submit(issueForm());
    await page.shows(NOTICES.unknown);
    expect(root.querySelector(".issued")).toBeNull();
  });

  it("issues a code without limits when nothing is typed", async () => {
    const server = new FakeServer();
    show(server, []);
    await page.shows(C.empty);
    server.answer("POST", LIST, 200, code("MMMM"));

    page.submit(issueForm());

    expect(await called(server, "POST", LIST)).toEqual({ v: 1 });
    await vi.waitFor(() => expect(codes()).toEqual(["MMMM-2XRA-9WEH"]));
  });

  it("leaves a new code past the codes read for the next pages", async () => {
    const server = new FakeServer();
    server.answer("GET", LIST, 200, { v: 1, items: [code("AAAA")], next_cursor: "c1" });
    server.answer("GET", CONFIG, 200, { v: 1, values: {} });
    render(<InvitesPage api={new AdminApi(server.fetch)} onSessionEnded={() => {}} />, root);
    await vi.waitFor(() => expect(codes()).toHaveLength(1));
    server.answer("POST", LIST, 200, code("MMMM"));

    page.submit(issueForm());

    await vi.waitFor(() =>
      expect(root.querySelector(".issued code.code")?.textContent).toBe("MMMM-2XRA-9WEH"),
    );
    expect(codes()).toEqual(["AAAA-2XRA-9WEH"]);
  });

  it.each([
    ["0", I.badUses],
    ["1000001", I.badUses],
    ["1.5", I.badUses],
    ["五", I.badUses],
  ])("refuses %s uses without asking the server", async (uses, text) => {
    const server = new FakeServer();
    show(server, []);
    await page.shows(C.empty);

    page.type(usesInput(), uses);
    page.submit(issueForm());

    await page.shows(text);
    expect(server.callsTo("POST", LIST)).toEqual([]);

    server.answer("POST", LIST, 200, code("NEWA", { max_uses: 1_000_000 }));
    page.type(usesInput(), "1000000");
    page.submit(issueForm());
    expect(await called(server, "POST", LIST)).toEqual({ v: 1, max_uses: 1_000_000 });
    await vi.waitFor(() => expect(codes()).toEqual(["NEWA-2XRA-9WEH"]));
    expect(root.querySelector("[role=alert]")).toBeNull();
  });

  it("refuses an expiry that is not in the future", async () => {
    const server = new FakeServer();
    show(server, []);
    await page.shows(C.empty);

    page.type(expiryInput(), local(NOW - DAY));
    page.submit(issueForm());

    await page.shows(I.badExpiry);
    expect(server.callsTo("POST", LIST)).toEqual([]);
  });

  it("revokes a code after a confirmation and marks it revoked", async () => {
    const server = new FakeServer();
    show(server, [code("AAAA", { uses: 1 }), code("BBBB")]);
    await vi.waitFor(() => expect(codes()).toHaveLength(2));
    server.answer("DELETE", `${LIST}/AAAA-2XRA-9WEH`, 200, { v: 1 });

    page.click(page.button(I.revoke));
    expect(root.textContent).toContain(I.revokeHint);
    page.click(page.button(C.cancel));
    expect(server.callsTo("DELETE", `${LIST}/AAAA-2XRA-9WEH`)).toEqual([]);
    page.click(page.button(I.revoke));
    page.click(confirmRevoke());

    await called(server, "DELETE", `${LIST}/AAAA-2XRA-9WEH`);
    await vi.waitFor(() => expect(stateOf(page.entries()[0])).toBe(INVITE_STATES.revoked));
    expect(page.buttons(page.entries()[0])).toEqual([]);
    expect(codes()).toEqual(["AAAA-2XRA-9WEH", "BBBB-2XRA-9WEH"]);
    expect(stateOf(page.entries()[1])).toBe(INVITE_STATES.usable);
  });

  it("says when the code to revoke is gone", async () => {
    const server = new FakeServer();
    show(server, [code("AAAA")]);
    await vi.waitFor(() => expect(codes()).toHaveLength(1));
    server.answer("DELETE", `${LIST}/AAAA-2XRA-9WEH`, 404, { errcode: "M_NOT_FOUND" });

    page.click(page.button(I.revoke));
    page.click(confirmRevoke());

    await page.shows(I.notFound);
    expect(stateOf(page.entries()[0])).toBe(INVITE_STATES.usable);
  });

  it("leaves the page when the session ended", async () => {
    const server = new FakeServer();
    server.answer("GET", LIST, 401, { errcode: "USIR_ADMIN_SESSION_INVALID" });
    server.answer("GET", CONFIG, 401, { errcode: "USIR_ADMIN_SESSION_INVALID" });
    const ended = vi.fn();
    render(<InvitesPage api={new AdminApi(server.fetch)} onSessionEnded={ended} />, root);

    await vi.waitFor(() => expect(ended).toHaveBeenCalled());
  });
});
