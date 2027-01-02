// SPDX-License-Identifier: AGPL-3.0-only
// The accounts page against a stand-in admin API: looking up and listing, what became of an
// account before and its communities, suspending, what its owner is told about it, lifting, and
// deactivating only after the appeal period with the account ID typed again.
import { render } from "preact";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { AccountsPage } from "../src/account-pages.tsx";
import { AdminApi } from "../src/api.ts";
import type { Account } from "../src/governance.ts";
import { REPORT_REASONS } from "../src/reports.ts";
import {
  ACCOUNT_TEXT as A,
  ACCOUNT_STATES,
  ACCOUNT_TIERS,
  COMMON_TEXT as C,
  FILE_TEXT as F,
  formatTime,
  MEDIA_TEXT as M,
  NOTICES,
  reasonLabel,
  SUBJECT_TEXT as S,
  TOLD_TEXT,
} from "../src/strings.ts";
import { called, defined, dom, type Overrides } from "./dom.ts";
import { FakeServer } from "./fake.ts";

const API = "/_usir/admin/v1";
const ALICE = "@alice:hs1.usir.test";
const BOB = "@bob:hs1.usir.test";
const ALICE_PATH = `${API}/accounts/%40alice%3Ahs1.usir.test`;
const REPORTS = `${API}/reports?about=%40alice%3Ahs1.usir.test`;
const ACTIONS = `${API}/actions?target=%40alice%3Ahs1.usir.test`;
const OWNED = `${ALICE_PATH}/communities`;
const SPACE = `!${"s".repeat(43)}`;
const NOW = 1_765_000_000_000;
const DAY = 86_400_000;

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

/** Where the page led: the page, what it is about, and what this one is about afterwards. */
const went = vi.fn();

function show(
  server: FakeServer,
  { about, onSessionEnded = () => {} }: { about?: string; onSessionEnded?: () => void } = {},
) {
  // This computer's clock, which is the real one, says something else.
  server.now = () => NOW;
  render(
    <AccountsPage
      api={new AdminApi(server.fetch)}
      about={about}
      onNavigate={went}
      onSessionEnded={onSessionEnded}
    />,
    root,
  );
}

function account(overrides: Overrides<Account> = {}): Account {
  return defined<Account>({
    user_id: ALICE,
    state: "active",
    tier: "standard",
    created_ts: NOW - 40 * DAY,
    ...overrides,
  });
}

function suspended(overrides: Overrides<Account> = {}): Account {
  return account({
    state: "suspended",
    suspended_ts: NOW - 31 * DAY,
    appeal_until_ts: NOW - DAY,
    note: "群发广告",
    ...overrides,
  });
}

/** No suspended accounts yet: the list the page reads first. */
function nothingListed(server: FakeServer) {
  server.answer("GET", `${API}/accounts?state=suspended`, 200, { v: 1, items: [] });
}

/** Looks ALICE up and waits for her entry. */
async function lookUp(server: FakeServer, answer: Account) {
  server.answer("GET", ALICE_PATH, 200, { v: 1, account: answer });
  await page.shows(C.empty);
  page.type(root.querySelector("form.add input"), ` ${ALICE} `);
  page.submit(root.querySelector("form.add"));
  // Not page.shows: the list's select has "暂停中的账号" and the like.
  await becomes(answer.state);
}

/** Waits until the account found shows this state. */
async function becomes(state: Account["state"]) {
  await vi.waitFor(() =>
    expect(found().querySelector(".meta strong")?.textContent).toBe(ACCOUNT_STATES[state]),
  );
}

function found(): HTMLElement {
  const entry = root.querySelector<HTMLElement>(".found article.entry");
  if (entry === null) {
    throw new Error("no account found");
  }
  return entry;
}

/** What the entry quotes: what the owner was told, and the note. */
const notes = () => [...found().querySelectorAll(".note")].map((note) => note.textContent);

describe("finding accounts", () => {
  it("lists the suspended accounts a page at a time, and the deactivated ones", async () => {
    const server = new FakeServer();
    server.answer("GET", `${API}/accounts?state=suspended`, 200, {
      v: 1,
      items: [suspended()],
      next_cursor: "c1",
    });
    server.answer("GET", `${API}/accounts?state=suspended&cursor=c1`, 200, {
      v: 1,
      items: [
        suspended({ user_id: BOB, note: undefined, tier: "low", tier_upgrade_ts: NOW + DAY }),
      ],
    });
    server.answer("GET", `${API}/accounts?state=deactivated`, 200, {
      v: 1,
      items: [account({ user_id: BOB, state: "deactivated", deactivated_ts: NOW - DAY })],
    });
    show(server);

    await page.shows(ALICE);
    const [first] = page.entries();
    expect(first?.textContent).toContain(ACCOUNT_STATES.suspended);
    expect(first?.textContent).toContain(ACCOUNT_TIERS.standard);
    expect(first?.textContent).toContain(A.suspendedAt(formatTime(NOW - 31 * DAY)));
    expect(first?.textContent).toContain(A.appealUntil(formatTime(NOW - DAY)));
    expect(first?.textContent).toContain(C.note("群发广告"));

    page.click(page.button(C.more));
    await page.shows(BOB);
    const [, second] = page.entries();
    expect(second?.textContent).toContain(ACCOUNT_TIERS.low);
    expect(second?.textContent).toContain(A.tierUpgrade(formatTime(NOW + DAY)));
    expect(page.buttons()).not.toContain(C.more);

    page.choose(root.querySelector("select"), "deactivated");
    await page.shows(A.deactivatedAt(formatTime(NOW - DAY)));
    expect(page.entries()).toHaveLength(1);
    expect(page.entries()[0]?.textContent).toContain(A.final);
    expect(page.buttons(page.entries()[0])).toEqual([A.details]);
  });

  it("looks an account up by its ID, and asks nothing for what is no account ID", async () => {
    const server = new FakeServer();
    nothingListed(server);
    show(server);
    await page.shows(C.empty);

    for (const bad of [
      "alice",
      "@Alice:hs1.usir.test",
      "@alice",
      `@${"a".repeat(250)}:hs1.usir.test`,
    ]) {
      page.type(root.querySelector("form.add input"), bad);
      page.submit(root.querySelector("form.add"));
      await page.shows(A.badUserId);
    }
    expect(server.calls).toHaveLength(1);

    await lookUp(server, account());
    expect(root.textContent).not.toContain(A.badUserId);
    expect(found().textContent).toContain(ALICE);
    expect(found().textContent).toContain(A.created(formatTime(NOW - 40 * DAY)));
    expect(page.buttons(found())).toEqual([A.suspend, A.removeGuard]);
    expect(found().textContent).not.toContain(A.name);
  });

  it("shows the name that the account chose, and its picture once asked", async () => {
    const server = new FakeServer();
    nothingListed(server);
    const picture = `${API}/media/hs1.usir.test/Alice`;
    server.answer("POST", `${picture}/quarantine`, 200, { v: 1 });
    show(server);
    await lookUp(server, account({ name: "客服\u202E", avatar: "mxc://hs1.usir.test/Alice" }));
    expect(found().textContent).toContain(`${A.name}客服[U+202E]`);
    expect(found().querySelector("h3")?.textContent).toBe(ALICE);
    expect(page.buttons(found())).toEqual([F.showPicture, A.suspend, A.removeGuard]);
    expect(server.callsTo("POST", `${picture}/view`)).toEqual([]);

    page.click(page.button(F.showPicture));
    await called(server, "POST", `${picture}/view`);
    page.click(page.button(M.quarantine));
    page.submit(found().querySelector("form"));
    await page.shows(M.quarantined);
  });

  it("says when there is no such account, or it is another server's", async () => {
    const server = new FakeServer();
    nothingListed(server);
    server.answer("GET", ALICE_PATH, 404, { errcode: "M_NOT_FOUND" });
    server.answer("GET", `${API}/accounts/%40bob%3Ahs2.usir.test`, 409, {
      errcode: "USIR_GOVERNANCE_NOT_LOCAL",
    });
    show(server);
    await page.shows(C.empty);

    page.type(root.querySelector("form.add input"), ALICE);
    page.submit(root.querySelector("form.add"));
    await page.shows(A.notFound);
    page.type(root.querySelector("form.add input"), "@bob:hs2.usir.test");
    page.submit(root.querySelector("form.add"));
    await page.shows(A.notLocal);
  });

  it("leaves the page when the backend session has ended", async () => {
    const server = new FakeServer();
    server.answer("GET", `${API}/accounts?state=suspended`, 401, {
      errcode: "USIR_ADMIN_SESSION_INVALID",
    });
    const ended = vi.fn();
    show(server, { onSessionEnded: ended });
    await vi.waitFor(() => expect(ended).toHaveBeenCalledOnce());
  });
});

describe("what is known of an account", () => {
  const KNOWN = [REPORTS, ACTIONS, OWNED];
  const reads = (server: FakeServer) => KNOWN.map((path) => server.callsTo("GET", path).length);

  /** Reported once, nothing was done to it, and it owns SPACE. */
  function answers(server: FakeServer) {
    server.answer("GET", REPORTS, 200, { v: 1, items: [{}] });
    server.answer("GET", ACTIONS, 200, { v: 1, items: [] });
    const community = { space_id: SPACE, name: "骑行社", local: true, state: "active" };
    server.answer("GET", OWNED, 200, { v: 1, items: [community] });
  }

  it("shows at once when it is looked up, or when the page is about it", async () => {
    const server = new FakeServer();
    nothingListed(server);
    server.answer("GET", ALICE_PATH, 200, { v: 1, account: account() });
    answers(server);
    show(server, { about: ALICE });

    await page.shows("骑行社");
    expect(root.querySelector<HTMLInputElement>("form.add input")?.value).toBe(ALICE);
    await vi.waitFor(() => {
      expect(found().textContent).toContain(S.reports + S.count(1, false));
      expect(found().textContent).toContain(S.actions + S.none);
    });
    const [reports, community] = page.buttons(found());
    expect([reports, community]).toEqual([S.look, S.look]);
    page.click(found().querySelectorAll("button")[0]);
    expect(went).toHaveBeenLastCalledWith("reports", ALICE, ALICE);
    page.click(found().querySelectorAll("button")[1]);
    expect(went).toHaveBeenLastCalledWith("communities", SPACE, ALICE);
  });

  it("is read for one in the list only when the operator asks", async () => {
    const server = new FakeServer();
    server.answer("GET", `${API}/accounts?state=suspended`, 200, { v: 1, items: [suspended()] });
    answers(server);
    show(server);
    await page.shows(ALICE);
    expect(reads(server)).toEqual([0, 0, 0]);
    page.click(page.button(A.details));
    await page.shows("骑行社");
    expect(reads(server)).toEqual([1, 1, 1]);
    expect(page.buttons()).not.toContain(A.details);
  });

  it("is read again after each action, which the log has by then", async () => {
    const server = new FakeServer();
    nothingListed(server);
    answers(server);
    server.answer("DELETE", `${ALICE_PATH}/suspension`, 200, { v: 1, account: account() });
    server.answer("DELETE", `${ALICE_PATH}/login_guard`, 200, { v: 1 });
    show(server);
    await lookUp(server, suspended());
    await vi.waitFor(() => expect(found().textContent).toContain(S.actions + S.none));

    server.answer("GET", ACTIONS, 200, { v: 1, items: [{}] });
    page.click(page.button(A.unsuspend, found()));
    await vi.waitFor(() => expect(found().textContent).toContain(S.actions + S.count(1, false)));
    server.answer("GET", ACTIONS, 200, { v: 1, items: [{}, {}] });
    page.click(page.button(A.removeGuard, found()));
    page.submit(found().querySelector("form"));
    await vi.waitFor(() => expect(found().textContent).toContain(S.actions + S.count(2, false)));
  });

  it("has no communities once it is deactivated", async () => {
    const server = new FakeServer();
    nothingListed(server);
    answers(server);
    show(server);
    await lookUp(server, account({ state: "deactivated", deactivated_ts: NOW - DAY }));
    await vi.waitFor(() => expect(found().textContent).toContain(S.actions + S.none));
    expect(found().textContent).not.toContain(S.owned);
    expect(server.callsTo("GET", OWNED)).toEqual([]);
  });
});

describe("suspending", () => {
  it("suspends with a note; the answer replaces the entry", async () => {
    const server = new FakeServer();
    nothingListed(server);
    server.answer("PUT", `${ALICE_PATH}/suspension`, 200, {
      v: 1,
      account: suspended({ suspended_ts: NOW, appeal_until_ts: NOW + 30 * DAY }),
    });
    show(server);
    await lookUp(server, account());

    page.click(page.button(A.suspend, found()));
    for (const hint of A.suspendHints) expect(found().textContent).toContain(hint);
    page.type(found().querySelector("textarea[name=note]"), "  群发广告 ");
    page.submit(found().querySelector("form"));

    expect(await called(server, "PUT", `${ALICE_PATH}/suspension`)).toEqual({
      v: 1,
      note: "群发广告",
    });
    await becomes("suspended");
    expect(page.buttons(found())).toEqual([A.unsuspend, A.editNote, A.deactivate, A.removeGuard]);
    expect(found().textContent).toContain(A.inAppeal(formatTime(NOW + 30 * DAY)));
  });

  it("changes the note, and an empty note sends none", async () => {
    const server = new FakeServer();
    nothingListed(server);
    server.answer("PUT", `${ALICE_PATH}/suspension`, 200, {
      v: 1,
      account: suspended({ note: undefined }),
    });
    show(server);
    await lookUp(server, suspended());

    page.click(page.button(A.editNote, found()));
    const note = found().querySelector("textarea[name=note]") as HTMLTextAreaElement;
    expect(note.value).toBe("群发广告");
    page.type(note, "   ");
    page.submit(found().querySelector("form"));

    expect(await called(server, "PUT", `${ALICE_PATH}/suspension`)).toEqual({ v: 1 });
    await vi.waitFor(() => expect(found().textContent).not.toContain(C.note("群发广告")));
  });

  it("is restored once, however often the button is pressed, and says when that failed", async () => {
    const server = new FakeServer();
    nothingListed(server);
    const path = `${ALICE_PATH}/suspension`;
    server.answer("DELETE", path, 500, { errcode: "M_UNKNOWN" });
    show(server);
    await lookUp(server, suspended());
    const restore = () => page.button(A.unsuspend, found());
    const failure = () => found().querySelector("[role=alert]")?.textContent;
    page.click(restore());
    page.click(restore());
    await vi.waitFor(() => expect(failure()).toBe(NOTICES.unknown));
    expect(server.callsTo("DELETE", path)).toHaveLength(1);

    server.answer("DELETE", path, 200, { v: 1, account: account() });
    page.click(restore());
    await becomes("active");
    expect(failure()).toBeUndefined();
    expect(server.callsTo("DELETE", path)).toHaveLength(2);
  });

  it("is looked up once the one before has been", async () => {
    const server = new FakeServer();
    server.answer("GET", `${API}/accounts?state=suspended`, 200, { v: 1, items: [] });
    server.answer("GET", ALICE_PATH, 200, { v: 1, account: account() });
    const answer = server.hold("GET", ALICE_PATH);
    show(server);
    await page.shows(C.empty);
    page.type(root.querySelector("form.add input"), ALICE);
    page.click(page.button(A.find));
    expect(page.button(A.find).disabled).toBe(true);
    answer();
    await becomes("active");
    expect(page.button(A.find).disabled).toBe(false);

    server.answer("GET", ALICE_PATH, 500);
    page.click(page.button(A.find));
    await page.shows(NOTICES.unknown);
    expect(page.button(A.find).disabled).toBe(false);
  });

  it("changes the account it is about, not the one looked up or the others listed", async () => {
    const server = new FakeServer();
    const carol = "@carol:hs1.usir.test";
    const items = [suspended({ user_id: BOB }), suspended({ user_id: carol, note: "骗钱" })];
    server.answer("GET", `${API}/accounts?state=suspended`, 200, { v: 1, items });
    server.answer("GET", ALICE_PATH, 200, { v: 1, account: account() });
    const path = `${API}/accounts/%40bob%3Ahs1.usir.test/suspension`;
    const changed = suspended({ user_id: BOB, note: "还在发" });
    server.answer("PUT", path, 200, { v: 1, account: changed });
    show(server);
    await page.shows(carol);
    page.type(root.querySelector("form.add input"), ALICE);
    page.submit(root.querySelector("form.add"));
    await becomes("active");

    const shown = () =>
      page
        .entries()
        .map((entry) => [
          entry.querySelector("h3")?.textContent,
          [...entry.querySelectorAll(".note")].at(-1)?.textContent,
        ]);
    const [, bob] = page.entries();
    page.click(page.button(A.editNote, bob));
    page.type(bob?.querySelector("textarea[name=note]"), "还在发");
    page.submit(bob?.querySelector("form"));
    await called(server, "PUT", path);
    await page.shows(C.note("还在发"));
    expect(shown()).toEqual([
      [ALICE, undefined],
      [BOB, C.note("还在发")],
      [carol, C.note("骗钱")],
    ]);
  });

  it("tells the owner which rule it was and what the operator writes, not the note", async () => {
    const server = new FakeServer();
    nothingListed(server);
    const told = { reason: "spam", message: "在三个社群里发广告。\n申诉请写信到 ops@example.org" };
    const answer = suspended({ told, note: "三个人举报" });
    server.answer("PUT", `${ALICE_PATH}/suspension`, 200, { v: 1, account: answer });
    show(server);
    await lookUp(server, account());

    page.click(page.button(A.suspend, found()));
    expect(found().textContent).toContain(TOLD_TEXT.account.hint);
    const reasons = found().querySelector("select[name=reason]") as HTMLSelectElement;
    expect([...reasons.options].map((option) => option.value)).toEqual(["", ...REPORT_REASONS]);
    expect(reasons.value).toBe("");
    page.choose(reasons, told.reason);
    page.type(found().querySelector("textarea[name=message]"), ` ${told.message}\n`);
    page.type(found().querySelector("textarea[name=note]"), "三个人举报");
    page.submit(found().querySelector("form"));

    expect(await called(server, "PUT", `${ALICE_PATH}/suspension`)).toEqual({
      v: 1,
      note: "三个人举报",
      told,
    });
    await becomes("suspended");
    expect(notes()).toEqual([
      TOLD_TEXT.account.why(reasonLabel("spam")),
      TOLD_TEXT.account.words(told.message),
      C.note("三个人举报"),
    ]);
  });

  it("changes what the owner is told, down to nothing", async () => {
    const server = new FakeServer();
    nothingListed(server);
    server.answer("PUT", `${ALICE_PATH}/suspension`, 200, { v: 1, account: suspended() });
    show(server);
    const before = { reason: "minors", message: "见使用规则。" };
    await lookUp(server, suspended({ told: before }));

    page.click(page.button(A.editNote, found()));
    const reason = found().querySelector("select[name=reason]") as HTMLSelectElement;
    const message = found().querySelector("textarea[name=message]") as HTMLTextAreaElement;
    expect({ reason: reason.value, message: message.value }).toEqual(before);
    page.choose(reason, "");
    page.type(message, " ");
    page.submit(found().querySelector("form"));

    // The note is as it was.
    expect(await called(server, "PUT", `${ALICE_PATH}/suspension`)).toEqual({
      v: 1,
      note: "群发广告",
    });
    await vi.waitFor(() => expect(found().textContent).toContain(TOLD_TEXT.account.nothing));
    expect(notes()).toEqual([C.note("群发广告")]);
  });

  it("says so when the owner is not told why, but not of an account in good standing", async () => {
    const server = new FakeServer();
    nothingListed(server);
    show(server);
    await lookUp(server, suspended());
    expect(found().textContent).toContain(TOLD_TEXT.account.nothing);
    await lookUp(server, account());
    expect(found().textContent).not.toContain(TOLD_TEXT.account.nothing);
    await lookUp(server, account({ state: "deactivated", deactivated_ts: NOW }));
    expect(found().textContent).not.toContain(TOLD_TEXT.account.nothing);
  });

  it("lifts a suspension", async () => {
    const server = new FakeServer();
    nothingListed(server);
    server.answer("DELETE", `${ALICE_PATH}/suspension`, 200, { v: 1, account: account() });
    show(server);
    await lookUp(server, suspended());

    page.click(page.button(A.unsuspend, found()));

    await called(server, "DELETE", `${ALICE_PATH}/suspension`);
    expect(server.callsTo("DELETE", `${ALICE_PATH}/suspension`)[0]?.init.body).toBeUndefined();
    await becomes("active");
    expect(page.buttons(found())).toEqual([A.suspend, A.removeGuard]);
  });

  it("also changes the account where the list shows it", async () => {
    const server = new FakeServer();
    server.answer("GET", `${API}/accounts?state=suspended`, 200, { v: 1, items: [suspended()] });
    server.answer("DELETE", `${ALICE_PATH}/suspension`, 200, { v: 1, account: account() });
    show(server);
    await page.shows(ALICE);

    page.click(page.button(A.unsuspend, page.entries()[0]));

    await vi.waitFor(() =>
      expect(page.entries()[0]?.querySelector(".meta strong")?.textContent).toBe(
        ACCOUNT_STATES.active,
      ),
    );
  });
});

describe("removing a forgotten login passphrase", () => {
  const GUARD = `${ALICE_PATH}/login_guard`;

  it("says what to make sure of first, then removes it with a note on how", async () => {
    const server = new FakeServer();
    nothingListed(server);
    server.answer("DELETE", GUARD, 200, { v: 1 });
    show(server);
    await lookUp(server, account());

    page.click(page.button(A.removeGuard, found()));
    for (const hint of A.guardHints) {
      expect(found().textContent).toContain(hint);
    }
    expect(server.callsTo("DELETE", GUARD)).toEqual([]);
    page.type(found().querySelector("textarea"), " 当面核实 ");
    page.submit(found().querySelector("form"));

    expect(await called(server, "DELETE", GUARD)).toEqual({ v: 1, note: "当面核实" });
    await vi.waitFor(() => expect(found().textContent).toContain(A.guardRemoved));
    // The entry is as it was, and what is done next takes the message away.
    expect(page.buttons(found())).toEqual([A.suspend, A.removeGuard]);
    page.click(page.button(A.suspend, found()));
    expect(found().textContent).not.toContain(A.guardRemoved);
  });

  it("is there for a suspended account too, and nothing happens when the operator cancels", async () => {
    const server = new FakeServer();
    nothingListed(server);
    show(server);
    await lookUp(server, suspended());

    page.click(page.button(A.removeGuard, found()));
    page.click(page.button(C.cancel, found()));
    expect(page.buttons(found())).toContain(A.removeGuard);
    expect(server.callsTo("DELETE", GUARD)).toEqual([]);
  });

  it("says when the account has none", async () => {
    const server = new FakeServer();
    nothingListed(server);
    server.answer("DELETE", GUARD, 404, { errcode: "M_NOT_FOUND" });
    show(server);
    await lookUp(server, account());

    page.click(page.button(A.removeGuard, found()));
    page.submit(found().querySelector("form"));

    expect(await called(server, "DELETE", GUARD)).toEqual({ v: 1 });
    await vi.waitFor(() => expect(found().textContent).toContain(A.noGuard));
    expect(found().textContent).not.toContain(A.guardRemoved);
    page.click(page.button(C.cancel, found()));
    page.click(page.button(A.suspend, found()));
    expect(found().textContent).not.toContain(A.noGuard);
  });

  it("takes the message away when the suspension is lifted next", async () => {
    const server = new FakeServer();
    nothingListed(server);
    server.answer("DELETE", GUARD, 200, { v: 1 });
    show(server);
    await lookUp(server, suspended());

    page.click(page.button(A.removeGuard, found()));
    page.submit(found().querySelector("form"));
    await vi.waitFor(() => expect(found().textContent).toContain(A.guardRemoved));
    server.answer("DELETE", `${ALICE_PATH}/suspension`, 200, { v: 1, account: account() });
    page.click(page.button(A.unsuspend, found()));
    await becomes("active");
    expect(found().textContent).not.toContain(A.guardRemoved);
  });

  it("is not there for a deactivated account", async () => {
    const server = new FakeServer();
    nothingListed(server);
    show(server);
    await lookUp(server, account({ state: "deactivated", deactivated_ts: NOW - DAY }));
    expect(page.buttons(found())).toEqual([]);
  });
});

describe("deactivating", () => {
  it("waits for the end of the appeal period", async () => {
    const server = new FakeServer();
    nothingListed(server);
    show(server);
    await lookUp(server, suspended({ appeal_until_ts: NOW + DAY }));

    expect(page.button(A.deactivate, found()).disabled).toBe(true);
    expect(found().textContent).toContain(A.inAppeal(formatTime(NOW + DAY)));
  });

  it("needs the account ID typed again, and cannot be undone", async () => {
    const server = new FakeServer();
    nothingListed(server);
    server.answer("POST", `${ALICE_PATH}/deactivation`, 200, {
      v: 1,
      account: suspended({
        state: "deactivated",
        deactivated_ts: NOW,
        suspended_ts: undefined,
        appeal_until_ts: undefined,
      }),
    });
    show(server);
    await lookUp(server, suspended());

    page.click(page.button(A.deactivate, found()));
    expect(found().querySelector(".confirm")?.textContent).toBe(A.deactivateHint);
    const confirm = page.button(A.deactivate, found());
    expect(confirm.disabled).toBe(true);
    page.type(found().querySelector("input.confirm-input"), "@alice:hs1");
    expect(confirm.disabled).toBe(true);
    page.submit(found().querySelector("form"));
    expect(server.callsTo("POST", `${ALICE_PATH}/deactivation`)).toEqual([]);

    page.type(found().querySelector("input.confirm-input"), ALICE);
    expect(confirm.disabled).toBe(false);
    page.type(found().querySelector("textarea"), "申诉期内没有申诉");
    page.submit(found().querySelector("form"));

    expect(await called(server, "POST", `${ALICE_PATH}/deactivation`)).toEqual({
      v: 1,
      note: "申诉期内没有申诉",
      confirm_user_id: ALICE,
    });
    await becomes("deactivated");
    expect(found().textContent).toContain(A.final);
    expect(page.buttons(found())).toEqual([]);
  });

  it("says why the module refused", async () => {
    const server = new FakeServer();
    nothingListed(server);
    server.queue(
      "POST",
      `${ALICE_PATH}/deactivation`,
      { status: 409, body: { errcode: "USIR_AUTH_OWNS_COMMUNITIES", count: 2 } },
      {
        status: 409,
        body: { errcode: "USIR_GOVERNANCE_APPEAL_PERIOD", appeal_until_ts: NOW + DAY },
      },
      { status: 409, body: { errcode: "USIR_GOVERNANCE_NOT_SUSPENDED" } },
    );
    show(server);
    await lookUp(server, suspended());
    page.click(page.button(A.deactivate, found()));
    page.type(found().querySelector("input.confirm-input"), ALICE);

    for (const text of [A.ownsCommunities(2), A.inAppeal(formatTime(NOW + DAY)), A.notSuspended]) {
      page.submit(found().querySelector("form"));
      await page.shows(text);
    }
    expect(server.callsTo("POST", `${ALICE_PATH}/deactivation`)).toHaveLength(3);
    expect(found().querySelector("input.confirm-input")).not.toBeNull();
  });
});
