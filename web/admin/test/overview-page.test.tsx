// SPDX-License-Identifier: AGPL-3.0-only
// The first page against a stand-in admin API and directory: the counts of the lists' first
// pages, the registration settings, how users reach the operator, the links to the other pages,
// who is logged in and the end of every login, how the codes, the reminders, the disk, the
// backups and the certificates are, and what a failure leaves. What it says about other servers,
// the relay and the directory is in connections.test.tsx.
import { render } from "preact";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { AdminApi } from "../src/api.ts";
import type { Tunable } from "../src/config.ts";
import { DirectoryApi } from "../src/directory.ts";
import type { Push, ServerCondition } from "../src/governance.ts";
import { OverviewPage } from "../src/overview-page.tsx";
import {
  COMMON_TEXT as C,
  CLOSING_TEXT,
  CODES_TEXT,
  CONDITION_TEXT,
  CONNECTIONS_TEXT,
  CONTACT_TEXT,
  formatTime,
  LOGINS_TEXT as L,
  NOTICES,
  OVERVIEW_TEXT as O,
  OIDC_TEXT,
  PUSH_TEXT,
  TUNABLE_LABELS,
} from "../src/strings.ts";
import { dom } from "./dom.ts";
import { FakeServer } from "./fake.ts";

const API = "/_usir/admin/v1";
const REPORTS = `${API}/reports?state=open`;
const MINORS = `${API}/reports?state=open&reason=minors`;
const SUSPENDED = `${API}/accounts?state=suspended`;
const SERVERS = `${API}/blocked_servers`;
const COMMUNITIES = `${API}/blocked_communities`;
const UNLISTED = `${API}/listed_communities?problems=true`;
const CLOSING = `${API}/closing_communities`;
const CONDITION = `${API}/condition`;
const RETRY = `${API}/waiting_servers/retry`;
const CONFIG = `${API}/config`;
const CONTACT = `${API}/contact`;
const SESSIONS = `${API}/sessions`;
const ASSERTION = `${API}/directory_assertion`;
const DIRECTORY = "https://directory.usir.test";
const WAITING = `${DIRECTORY}/admin/v1/waiting`;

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
  vi.useRealTimers();
});

function toggle(value: boolean): Tunable {
  return { value, default: true, type: "boolean", description: "" };
}

function days(value: number, next?: { value: number; from: number }): Tunable {
  return {
    value,
    default: value,
    type: "integer",
    description: "kept",
    lower_after_days: 7,
    ...(next === undefined ? {} : { next_value: next.value, next_from_ts: next.from }),
  };
}

function items(n: number): unknown[] {
  return Array.from({ length: n }, (_, i) => ({ id: i }));
}

function answerAll(server: FakeServer, methods: Record<string, boolean>, invite = false): void {
  server.answer("GET", REPORTS, 200, { v: 1, items: items(100), next_cursor: "c" });
  server.answer("GET", MINORS, 200, { v: 1, items: [] });
  server.answer("GET", SUSPENDED, 200, { v: 1, items: items(2) });
  server.answer("GET", SERVERS, 200, { v: 1, items: items(1) });
  server.answer("GET", COMMUNITIES, 200, { v: 1, items: [] });
  server.answer("GET", UNLISTED, 200, { v: 1, items: [] });
  server.answer("GET", CLOSING, 200, { v: 1, items: [] });
  server.answer("GET", SESSIONS, 200, { v: 1, items: [] });
  server.answer("GET", CONTACT, 200, { v: 1 });
  // What a server says that nobody told to watch itself.
  server.answer("GET", CONDITION, 200, { v: 1, needs: [] });
  server.answer("GET", CONFIG, 200, {
    v: 1,
    values: {
      "auth.invite_code_required": toggle(invite),
      ...Object.fromEntries(
        Object.entries(methods).map(([method, on]) => [`auth.registration_${method}`, toggle(on)]),
      ),
    },
  });
}

function show(
  server: FakeServer,
  onNavigate: (to: string, about?: string) => void = () => {},
  onSessionEnded: () => void = () => {},
  readUpdates: () => void = () => {},
  onAllEnded: () => void = () => {},
  hasDirectory: boolean | null = false,
  api = new AdminApi(server.fetch),
  directory = new DirectoryApi(api, server.fetch),
) {
  render(
    <OverviewPage
      api={api}
      directory={directory}
      hasDirectory={hasDirectory}
      updates={null}
      readUpdates={readUpdates}
      onSessionEnded={onSessionEnded}
      onAllEnded={onAllEnded}
      onNavigate={onNavigate}
    />,
    root,
  );
}

const count = (name: string) => root.querySelector(`li[data-count="${name}"] strong`)?.textContent;

describe("the overview", () => {
  it("counts the first page of each list, and says when there are more", async () => {
    const server = new FakeServer();
    answerAll(server, { email: true });
    show(server);

    await vi.waitFor(() => expect(count("reports")).toBe(O.count(100, true)));
    expect(count("reports")).toBe("100 以上");
    expect(count("accounts")).toBe("2");
    expect(count("servers")).toBe("1");
    expect(count("communities")).toBe("0");
    expect(root.textContent).toContain(O.intro);
  });

  it("counts the open reports about harm to minors by themselves, if there are any", async () => {
    const server = new FakeServer();
    answerAll(server, { email: true });
    show(server);
    await vi.waitFor(() => expect(count("communities")).toBe("0"));
    expect(server.callsTo("GET", MINORS)).toHaveLength(1);
    expect(count("reports_minors")).toBeUndefined();

    render(null, root);
    server.answer("GET", MINORS, 200, { v: 1, items: items(2) });
    const navigate = vi.fn();
    show(server, navigate);
    await vi.waitFor(() => expect(count("reports_minors")).toBe("2"));
    const names = [...root.querySelectorAll("li[data-count]")].map((li) =>
      li.getAttribute("data-count"),
    );
    expect(names.slice(0, 3)).toEqual(["reports", "reports_minors", "accounts"]);
    page.click(root.querySelector('li[data-count="reports_minors"] a'));
    expect(navigate).toHaveBeenLastCalledWith("reports", "minors");

    // That it cannot be read must not look as if there were none.
    render(null, root);
    server.answer("GET", MINORS, 500, { errcode: "M_UNKNOWN" });
    show(server);
    await vi.waitFor(() => expect(count("reports_minors")).toBe(O.unavailable));
  });

  it("counts the communities that the directory has not got, on a server that has one", async () => {
    const server = new FakeServer();
    answerAll(server, { email: true });
    show(server);
    await vi.waitFor(() => expect(count("communities")).toBe("0"));
    expect(count("unlisted")).toBeUndefined();

    render(null, root);
    server.answer("GET", UNLISTED, 200, {
      v: 1,
      directory: "directory.usir.test",
      items: items(3),
    });
    const navigate = vi.fn();
    show(server, navigate);
    await vi.waitFor(() => expect(count("unlisted")).toBe("3"));
    page.click(root.querySelector('li[data-count="unlisted"] a'));
    expect(navigate).toHaveBeenLastCalledWith("communities");
  });

  describe("on the server that manages the directory", () => {
    const go = vi.fn<(to: string, about?: string) => void>();

    /** The page as the frame shows it: first it asks whether there is a directory. */
    function showDirectory(server: FakeServer) {
      const api = new AdminApi(server.fetch);
      const directory = new DirectoryApi(api, server.fetch);
      const shown = (has: boolean | null) =>
        show(server, go, undefined, undefined, undefined, has, api, directory);
      shown(null);
      return () => shown(true);
    }

    function answerDirectory(server: FakeServer): void {
      server.answer("POST", ASSERTION, 200, {
        v: 1,
        assertion: "tok",
        expires_ts: Date.now() + 5 * 60_000,
        directory_url: DIRECTORY,
      });
      server.answer("GET", WAITING, 200, {
        v: 1,
        review: { count: 3, newest_ts: 1_766_534_400_000 },
        reports: { count: 120, newest_ts: 1_766_534_400_000 },
        reports_minors: { count: 7, newest_ts: 1_766_534_400_000 },
      });
    }

    it("counts what waits in there too, next to this server's reports", async () => {
      const server = new FakeServer();
      answerAll(server, { email: true });
      answerDirectory(server);
      const found = showDirectory(server);
      await vi.waitFor(() => expect(count("reports")).toBe("100 以上"));
      expect(count("directory_review")).toBeUndefined();

      found();
      await vi.waitFor(() => expect(count("directory_reports")).toBe("120"));
      expect(count("directory_review")).toBe("3");
      const names = [...root.querySelectorAll("li[data-count]")].map((li) =>
        li.getAttribute("data-count"),
      );
      expect(names.slice(0, 5)).toEqual([
        "reports",
        "directory_review",
        "directory_reports",
        "directory_reports_minors",
        "accounts",
      ]);
      expect(count("directory_reports_minors")).toBe("7");
      // What this server has was not read again for it.
      expect(server.callsTo("GET", REPORTS)).toHaveLength(1);
      expect(server.callsTo("POST", ASSERTION)).toHaveLength(1);

      for (const [name, to] of [
        ["directory_review", "directory/review"],
        ["directory_reports", "directory/reports"],
      ]) {
        page.click(root.querySelector(`li[data-count="${name}"] a`));
        expect(go).toHaveBeenLastCalledWith(to);
      }
      page.click(root.querySelector('li[data-count="directory_reports_minors"] a'));
      expect(go).toHaveBeenLastCalledWith("directory/reports", "minors");

      const none = { count: 0 };
      server.answer("GET", WAITING, 200, {
        v: 1,
        review: none,
        reports: none,
        reports_minors: none,
      });
      page.click(page.button(C.reload));
      await vi.waitFor(() => expect(count("directory_review")).toBe("0"));
      expect(count("directory_reports_minors")).toBeUndefined();
    });

    it("says that it cannot be read when the directory does not answer", async () => {
      const server = new FakeServer();
      answerAll(server, { email: true });
      answerDirectory(server);
      server.failNetwork("GET", WAITING);
      showDirectory(server)();

      await vi.waitFor(() => expect(count("directory_review")).toBe(O.unavailable));
      expect(count("directory_reports")).toBe(O.unavailable);
      await vi.waitFor(() => expect(count("reports")).toBe("100 以上"));
    });
  });

  it("asks no directory on any other server", async () => {
    const server = new FakeServer();
    answerAll(server, { email: true });
    show(server);
    await vi.waitFor(() => expect(count("reports")).toBe("100 以上"));
    expect(count("directory_review")).toBeUndefined();
    expect(count("directory_reports")).toBeUndefined();
    expect(server.callsTo("POST", ASSERTION)).toHaveLength(0);
  });

  it("names the registration methods that are on, and whether a code is needed", async () => {
    const server = new FakeServer();
    answerAll(server, { email: true, phone: false, google: true, apple: false, key: true }, true);
    show(server);

    await page.shows(O.methodsOn("邮箱、Google、密钥身份"));
    expect(root.textContent).toContain(O.inviteRequired);
    expect(root.querySelector(".registration")?.textContent).not.toContain(O.unavailable);
  });

  it("says when no method is on, a switch it lacks counting as off", async () => {
    const server = new FakeServer();
    answerAll(server, { email: false, google: false });
    show(server);

    await page.shows(O.noMethods);
    expect(root.textContent).toContain(O.inviteNotRequired);
  });

  it("links each count and the registration settings to their pages", async () => {
    const server = new FakeServer();
    answerAll(server, { email: true });
    const navigate = vi.fn();
    show(server, navigate);
    await vi.waitFor(() => expect(count("servers")).toBe("1"));

    const link = (href: string) => root.querySelector<HTMLAnchorElement>(`a[href="${href}"]`);
    for (const [href, to] of [
      ["/admin/reports", "reports"],
      ["/admin/accounts", "accounts"],
      ["/admin/servers", "servers"],
      ["/admin/communities", "communities"],
      ["/admin/settings", "settings"],
      ["/admin/invites", "invites"],
      ["/admin/contact", "contact"],
    ]) {
      page.click(link(href ?? ""));
      expect(navigate).toHaveBeenLastCalledWith(to);
    }
    expect(navigate).toHaveBeenCalledTimes(7);
  });

  it("shows how users reach the operator now, so that a wrong address is seen", async () => {
    const server = new FakeServer();
    answerAll(server, { email: true });
    show(server);
    const contact = () => root.querySelector(".contact")?.textContent;
    await vi.waitFor(() => expect(contact()).toContain(CONTACT_TEXT.none));

    server.answer("GET", CONTACT, 200, { v: 1, email: "help@example.org" });
    page.click(page.button(C.reload));
    await vi.waitFor(() => expect(contact()).toContain(CONTACT_TEXT.atEmail("help@example.org")));
    expect(contact()).not.toContain(CONTACT_TEXT.none);

    server.answer("GET", CONTACT, 500, { errcode: "M_UNKNOWN" });
    page.click(page.button(C.reload));
    await vi.waitFor(() => expect(contact()).toContain(O.unavailable));
  });

  it("names what will soon be kept for less time, while it can still be taken back", async () => {
    const server = new FakeServer();
    answerAll(server, { email: true });
    show(server);
    await page.shows(O.methodsOn("邮箱"));
    expect(root.querySelector(".waiting")).toBeNull();

    render(null, root);
    const from = Date.UTC(2026, 11, 30, 12);
    server.answer("GET", CONFIG, 200, {
      v: 1,
      values: {
        "retention.other_days": days(3),
        "retention.dm_days": days(30, { value: 3, from }),
        "x.kept_days": days(5, { value: 1, from }),
      },
    });
    const navigate = vi.fn();
    show(server, navigate);
    await page.shows(O.waiting);
    const lines = [...root.querySelectorAll(".waiting li")].map((li) => li.textContent);
    const time = formatTime(from);
    expect(lines).toEqual([
      O.waitingLine(TUNABLE_LABELS["retention.dm_days"] ?? "", "30 天", "3 天", time),
      O.waitingLine("kept", "5 天", "1 天", time),
    ]);
    page.click(root.querySelector<HTMLElement>(".waiting a"));
    expect(navigate).toHaveBeenLastCalledWith("retention");
  });

  it("names the communities that are being closed, while they can still be given back", async () => {
    const server = new FakeServer();
    answerAll(server, { email: true });
    show(server);
    await page.shows(O.methodsOn("邮箱"));
    expect(root.querySelector(".closing-notice")).toBeNull();

    render(null, root);
    const dissolves_ts = Date.UTC(2026, 11, 30, 12);
    const unnamed = `!${"u".repeat(43)}`;
    server.answer("GET", CLOSING, 200, {
      v: 1,
      items: [
        { space_id: `!${"s".repeat(43)}`, name: "读书会", closed_ts: 1, dissolves_ts },
        { space_id: unnamed, closed_ts: 1, dissolves_ts },
      ],
      next_cursor: "c",
    });
    const navigate = vi.fn();
    show(server, navigate);
    await page.shows(CLOSING_TEXT.title);
    const line = CLOSING_TEXT.line(formatTime(dissolves_ts));
    expect([...root.querySelectorAll(".closing-notice li")].map((li) => li.textContent)).toEqual([
      `读书会${line}`,
      `${unnamed}${line}`,
    ]);
    expect(root.textContent).toContain(CLOSING_TEXT.more);
    expect(root.textContent).toContain(CLOSING_TEXT.notYours);
    page.click(root.querySelector<HTMLElement>(".closing-notice a"));
    expect(navigate).toHaveBeenLastCalledWith("communities");
  });

  it("says which list it cannot read and shows the others", async () => {
    const server = new FakeServer();
    answerAll(server, { email: true });
    server.answer("GET", SUSPENDED, 500, { errcode: "M_UNKNOWN" });
    server.failNetwork("GET", CONFIG);
    server.failNetwork("GET", CLOSING);
    show(server);

    await vi.waitFor(() => expect(count("accounts")).toBe(O.unavailable));
    await page.shows(CLOSING_TEXT.unavailable);
    expect(count("reports")).toBe("100 以上");
    await vi.waitFor(() =>
      expect(root.querySelector(".registration")?.textContent).toContain(O.unavailable),
    );
  });

  it("reads everything again", async () => {
    const server = new FakeServer();
    answerAll(server, { email: true });
    const readUpdates = vi.fn();
    show(server, undefined, undefined, readUpdates);
    await vi.waitFor(() => expect(count("servers")).toBe("1"));
    expect(readUpdates).not.toHaveBeenCalled();

    server.answer("GET", SERVERS, 200, { v: 1, items: items(3) });
    page.click(page.button(C.reload));

    await vi.waitFor(() => expect(count("servers")).toBe("3"));
    const read = [REPORTS, SUSPENDED, SERVERS, COMMUNITIES, CLOSING, CONDITION, CONFIG, SESSIONS];
    for (const url of read) {
      expect(server.callsTo("GET", url)).toHaveLength(2);
    }
    expect(readUpdates).toHaveBeenCalledOnce();
  });

  it("leaves the page when the session ended", async () => {
    const server = new FakeServer();
    answerAll(server, {});
    server.answer("GET", REPORTS, 401, { errcode: "USIR_ADMIN_SESSION_INVALID" });
    const ended = vi.fn();
    show(server, () => {}, ended);

    await vi.waitFor(() => expect(ended).toHaveBeenCalled());
  });
});

describe("the clocks of the server and of this computer", () => {
  const T = CONDITION_TEXT;
  const NOW = Date.UTC(2027, 0, 2, 10, 30);
  const MINUTE = 60_000;
  const notice = () => root.querySelector(`[aria-label="${T.clocks}"]`);

  /** The overview where the server's clock is so far ahead. */
  async function shown(ahead: number): Promise<void> {
    vi.useFakeTimers({ toFake: ["Date"], now: NOW });
    const server = new FakeServer();
    server.now = () => NOW + ahead;
    answerAll(server, { email: true });
    render(null, root);
    show(server);
    await page.shows(O.methodsOn("邮箱"));
  }

  it("are no matter as long as they agree, more or less", async () => {
    for (const ahead of [0, 4 * MINUTE, -4 * MINUTE]) {
      await shown(ahead);
      expect(notice()).toBeNull();
    }
  });

  it("are both shown when they do not, with what to do on the server", async () => {
    for (const ahead of [6 * MINUTE, -9 * 60 * MINUTE, 400 * 24 * 60 * MINUTE]) {
      await shown(ahead);
      expect(notice()?.textContent).toContain(
        T.clocksSay(formatTime(NOW + ahead), formatTime(NOW)),
      );
      expect(notice()?.textContent).toContain(T.clocksWhy);
      expect(notice()?.querySelector("details pre")?.textContent).toBe(T.clockCommand);
    }
  });
});

describe("the disk, the backups and the certificates", () => {
  const GB = 1024 ** 3;
  const T = CONDITION_TEXT;
  const day = Date.UTC(2026, 11, 24, 2);
  const HERE = "usir.example";
  const WELL = {
    v: 1,
    needs: [],
    disk: { free_bytes: 60 * GB, total_bytes: 100 * GB },
    backup: { made_ts: day, days: 3 },
    certificates: [
      { name: HERE, expires_ts: day + 1, late: false },
      { name: "directory.usir.example", expires_ts: day + 60_000, late: false },
    ],
  };
  const notice = () => root.querySelector(".notice.condition");
  const facts = () => [...root.querySelectorAll("section.condition:not(.notice) li")];

  async function shown(answer: unknown): Promise<void> {
    const server = new FakeServer();
    answerAll(server, { email: true });
    server.answer("GET", CONDITION, 200, answer);
    show(server);
    await page.shows(O.methodsOn("邮箱"));
  }

  it("says how each of them is while all is well", async () => {
    await shown(WELL);
    await vi.waitFor(() => expect(facts()).toHaveLength(4));
    expect(facts().map((li) => li.textContent)).toEqual([
      "磁盘还剩 60 GB，一共 100 GB。",
      T.backup(formatTime(day)),
      T.certificate(HERE, formatTime(day + 1)),
      T.certificate("directory.usir.example", formatTime(day + 60_000)),
    ]);
    expect(notice()).toBeNull();
  });

  it("shows nothing where the server does not watch them", async () => {
    await shown({ v: 1, needs: [] });
    expect(root.querySelector(".condition")).toBeNull();
    expect(root.textContent).not.toContain(T.title);
  });

  it("leaves out what the server could not read", async () => {
    await shown({ v: 1, needs: [], backup: { days: 0 }, certificates: [] });
    await vi.waitFor(() => expect(facts()).toHaveLength(1));
    expect(facts()[0]?.textContent).toBe(`${T.backupNever} ${T.backupUnwatched}`);
  });

  it("puts what needs the operator first on the page, with what to do about it", async () => {
    await shown({
      ...WELL,
      needs: ["disk_full", "certificate_late", "backup_late"],
      disk: { free_bytes: 4 * GB, total_bytes: 100 * GB },
      certificates: [
        { name: HERE, expires_ts: day + 1, late: false },
        { name: "directory.usir.example", expires_ts: day + 60_000, late: true },
      ],
    });
    await vi.waitFor(() => expect(notice()).not.toBeNull());
    expect(root.firstElementChild).toBe(notice());
    const parts = [...root.querySelectorAll("[data-need]")];
    expect(parts.map((part) => part.getAttribute("data-need"))).toEqual([
      "disk_full",
      "certificate_late",
      "backup_late",
    ]);
    const [disk, certificate, backup] = parts.map((part) => part.textContent);
    expect(disk).toContain(`${T.diskFull} ${T.disk("4.0 GB", "100 GB")}`);
    expect(disk).toContain(T.diskFullWhy);
    expect(disk).toContain(T.diskCommand);
    // Only the one that is late.
    expect(certificate).toContain(T.expires("directory.usir.example", formatTime(day + 60_000)));
    expect(certificate).not.toContain(T.expires(HERE, formatTime(day + 1)));
    expect(certificate).toContain(T.certificateCommand);
    expect(backup).toContain(`${T.backupLate} ${T.backup(formatTime(day))}`);
    for (const text of [T.backupCommand, T.backupDailyCommand, T.backupHint]) {
      expect(backup).toContain(text);
    }
    // And the list further down does not say that this one will renew itself.
    expect(facts().map((li) => li.textContent)).toEqual([
      T.disk("4.0 GB", "100 GB"),
      T.backup(formatTime(day)),
      T.certificate(HERE, formatTime(day + 1)),
      T.notRenewed("directory.usir.example", formatTime(day + 60_000)),
    ]);
  });

  it("tells a disk that is filling up from one that is almost full", async () => {
    await shown({ ...WELL, needs: ["disk_low"] });
    await vi.waitFor(() => expect(notice()?.textContent).toContain(T.diskLow));
    expect(notice()?.textContent).toContain(T.diskLowWhy);
    expect(notice()?.textContent).not.toContain(T.diskFull);
  });

  it("says that there never was a backup, and names a need that it does not know", async () => {
    await shown({ ...WELL, needs: ["backup_late", "something_new"], backup: { days: 3 } });
    await vi.waitFor(() => expect(notice()?.textContent).toContain(T.backupNever));
    expect(notice()?.textContent).toContain("something_new");
  });

  it("says from when the newest backup in the cloud storage is", async () => {
    const backup = { made_ts: day, days: 3 };
    await shown({ ...WELL, backup: { ...backup, copy: { made_ts: day - 60_000 } } });
    await vi.waitFor(() => expect(facts()).toHaveLength(4));
    const made = T.backup(formatTime(day));
    expect(facts()[1]?.textContent).toBe(`${made} ${T.copy(formatTime(day - 60_000))}`);

    await shown({ ...WELL, needs: ["copy_late"], backup: { ...backup, copy: {} } });
    await vi.waitFor(() => expect(notice()?.textContent).toContain(`${T.copyLate} ${T.copyNever}`));
    for (const text of [T.copyWhy, T.copyCommand, T.copyChangeCommand, T.copyAgainCommand]) {
      expect(notice()?.textContent).toContain(text);
    }
    expect(facts()[1]?.textContent).toBe(`${made} ${T.copyNever}`);
  });

  it("says when it cannot be read", async () => {
    const server = new FakeServer();
    answerAll(server, { email: true });
    server.failNetwork("GET", CONDITION);
    show(server);
    await vi.waitFor(() =>
      expect(root.querySelector("section.condition")?.textContent).toBe(
        `${T.title}${O.unavailable}`,
      ),
    );
  });
});

describe("the codes by email and SMS", () => {
  const T = CODES_TEXT;
  const day = Date.UTC(2026, 11, 24, 2);
  const HOUR = 60 * 60 * 1000;
  const WORKS = {
    mail: { worked_ts: day, refused: 0 },
    sms: { worked_ts: day + 1, refused: 0, used_today: 12, daily_budget: 200 },
  };
  const failure = (step: string, detail: string, count = 3) => ({
    failure: { step, detail, since_ts: day - count * HOUR, last_ts: day, count },
    refused: 0,
  });
  const since = (count: number) => T.failure(formatTime(day - count * HOUR), count);
  const rows = () => [...root.querySelectorAll("section.codes li")].map((li) => li.textContent);
  const needs = () => [...root.querySelectorAll("[data-need]")];

  async function shown(answer: Omit<ServerCondition, "v">): Promise<void> {
    const server = new FakeServer();
    answerAll(server, { email: true });
    server.answer("GET", CONDITION, 200, { v: 1, ...answer });
    show(server);
    await page.shows(O.methodsOn("邮箱"));
  }

  it("says when each last worked, on a server that watches nothing else", async () => {
    await shown({ needs: [], ...WORKS });
    await vi.waitFor(() => expect(rows()).toHaveLength(2));
    expect(rows()).toEqual([
      T.mail(T.mailWorks(formatTime(day))),
      `短信：${T.smsWorks(formatTime(day + 1))}今天（UTC）已经用掉 12 条，每天最多 200 条。`,
    ]);
    expect(needs()).toEqual([]);
    expect(root.querySelector(".condition")).toBeNull();
  });

  it("says so before the first one", async () => {
    await shown({
      needs: [],
      mail: { refused: 0 },
      sms: { refused: 0, used_today: 0, daily_budget: 200 },
    });
    await vi.waitFor(() => expect(rows()).toHaveLength(2));
    expect(rows()).toEqual([T.mail(T.mailUntried), T.sms(`${T.smsUntried}${T.smsDay(0, 200)}`)]);
  });

  it("has a line only for what the server sends", async () => {
    await shown({ needs: [], mail: WORKS.mail });
    await vi.waitFor(() => expect(rows()).toEqual([T.mail(T.mailWorks(formatTime(day)))]));
  });

  it("puts first that no email goes out, which no letter can tell", async () => {
    await shown({ needs: ["mail_failing"], ...WORKS, mail: failure("login", "SMTP 535") });
    await vi.waitFor(() => expect(needs()).toHaveLength(1));
    const [need] = needs();
    expect(root.firstElementChild?.contains(need ?? null)).toBe(true);
    const how = `${since(3)}${T.mailSteps.login("SMTP 535")}`;
    expect(how).toContain("连着 3 次都没有成。邮件服务器不让这台服务器登录（SMTP 535）");
    for (const text of [`${T.mailFailing} ${how}`, T.mailFailingWhy, T.mailRun, T.mailTry]) {
      expect(need?.textContent).toContain(text);
    }
    const commands = [...(need?.querySelectorAll("pre") ?? [])].map((pre) => pre.textContent);
    expect(commands).toEqual([T.mailCommand, T.mailChangeCommand, T.mailTryCommand]);
    expect(rows()[0]).toBe(T.mail(how));
  });

  it("puts first that no code goes out by SMS", async () => {
    await shown({
      needs: ["sms_failing"],
      ...WORKS,
      sms: { ...WORKS.sms, ...failure("message", "HTTP 402", 7) },
    });
    await vi.waitFor(() => expect(needs()).toHaveLength(1));
    const text = needs()[0]?.textContent;
    expect(text).toContain(`${T.smsFailing} ${since(7)}短信网关没有收下，回答的是 HTTP 402。`);
    expect(text).toContain(T.smsCommand);
  });

  it("says that the codes by SMS are used up, and what may be the matter", async () => {
    await shown({
      needs: ["sms_spent"],
      ...WORKS,
      sms: { ...WORKS.sms, used_today: 200 },
    });
    await vi.waitFor(() => expect(needs()).toHaveLength(1));
    expect(needs()[0]?.textContent).toBe(`${T.smsSpent} ${T.smsSpentWhy(200)}${T.smsSpentHow}`);
    expect(rows()[1]).toContain(T.smsDay(200, 200));
  });

  it("only mentions further down what may have been an accident", async () => {
    await shown({
      needs: [],
      mail: failure("connect", "TimeoutError", 1),
      sms: { ...WORKS.sms, refused: 3 },
    });
    await vi.waitFor(() => expect(rows()).toHaveLength(2));
    expect(rows()).toEqual([
      T.mail(`${formatTime(day - HOUR)} 有一次没有成。连不上邮件服务器（TimeoutError）。`),
      T.sms(`${T.smsWorks(formatTime(day + 1))}${T.refused(3)}${T.smsDay(12, 200)}`),
    ]);
    expect(needs()).toEqual([]);
  });

  it("says nothing of two wrong addresses, and names a step that it does not know", async () => {
    await shown({ needs: [], mail: { ...failure("new_step", "SMTP 554", 2), refused: 2 } });
    await vi.waitFor(() => expect(rows()).toEqual([T.mail(`${since(2)}new_step (SMTP 554)`)]));
  });

  it("says that none are sent by SMS where the operator has turned them off", async () => {
    await shown({
      needs: [],
      sms: { ...WORKS.sms, used_today: 0, daily_budget: 0 },
    });
    await vi.waitFor(() => expect(rows()).toEqual([T.sms(T.smsOff)]));
  });
});

describe("the keys of Google and Apple", () => {
  const T = OIDC_TEXT;
  const day = Date.UTC(2026, 11, 30, 2);
  const HOUR = 60 * 60 * 1000;
  const GOOGLE = { provider: "google", host: "www.googleapis.com" };
  const APPLE = { provider: "apple", host: "appleid.apple.com" };
  const failure = (step: string, detail: string, count: number) => ({
    failure: { step, detail, since_ts: day - count * HOUR, last_ts: day, count },
  });
  const texts = (found?: Element | null) =>
    [...(found?.querySelectorAll("li") ?? [])].map((li) => li.textContent);
  const section = () => root.querySelector("section.keys");
  const needs = () => [...root.querySelectorAll("[data-need]")];

  async function shown(answer: Omit<ServerCondition, "v">): Promise<void> {
    const server = new FakeServer();
    answerAll(server, { email: true });
    server.answer("GET", CONDITION, 200, { v: 1, ...answer });
    show(server);
    await page.shows(O.methodsOn("邮箱"));
  }

  it("says when they last came, on a server that watches nothing else", async () => {
    await shown({
      needs: [],
      oidc: [
        { ...GOOGLE, fetched_ts: day, serve_until_ts: day + 24 * HOUR, failing: false },
        { ...APPLE, failing: false },
        { provider: "new_one", host: "keys.example.org", failing: false },
      ],
    });
    await vi.waitFor(() =>
      expect(texts(section())).toEqual([
        T.line("Google", T.works(formatTime(day))),
        T.line("Apple", T.untried),
        T.line("new_one", T.untried),
      ]),
    );
    expect(needs()).toEqual([]);
    expect(root.querySelector("section.codes")).toBeNull();
    expect(root.querySelector("section.condition")).toBeNull();
  });

  it("puts first that they do not come, and what to do about it", async () => {
    await shown({
      needs: ["oidc_failing"],
      oidc: [
        { ...GOOGLE, ...failure("connect", "HttpTimeout", 30), failing: true },
        {
          ...APPLE,
          fetched_ts: day - HOUR,
          serve_until_ts: day + 23 * HOUR,
          ...failure("message", "HTTP 503", 1),
          failing: false,
        },
      ],
    });
    await vi.waitFor(() => expect(needs()).toHaveLength(1));
    const [need] = needs();
    expect(root.firstElementChild?.contains(need ?? null)).toBe(true);
    expect(need?.textContent).toContain(`${T.failing} ${T.failingWhy}`);
    const google =
      `Google：从 ${formatTime(day - 30 * HOUR)} 起，连着 30 次都没有成。` +
      "连不上 www.googleapis.com（HttpTimeout）。用 Google 账号的人现在登录不了，也注册不了。";
    expect(texts(need)).toEqual([google]);
    const commands = [...(need?.querySelectorAll("pre") ?? [])].map((pre) => pre.textContent);
    expect(commands).toEqual([T.command, T.offCommand]);
    // Further down stand both, also what may have been an accident.
    expect(texts(section())).toEqual([
      google,
      `Apple：${formatTime(day - HOUR)} 有一次没有成。appleid.apple.com 回答的不是公钥（HTTP 503）。` +
        `以前取到的最晚用到 ${formatTime(day + 23 * HOUR)}，那以后，用 Apple 账号的人登录不了，也注册不了。`,
    ]);
  });

  it("is not there where nobody logs in with one of the two", async () => {
    await shown({ needs: [], mail: { refused: 0 } });
    await vi.waitFor(() => expect(root.querySelector("section.codes")).not.toBeNull());
    expect(section()).toBeNull();
  });
});

describe("the reminders on the phones", () => {
  const T = PUSH_TEXT;
  const day = Date.UTC(2026, 11, 30, 2);
  const HOUR = 60 * 60 * 1000;
  const GATEWAY = "push.example.org";
  const IPHONES = { kind: "ios", people: 1, waiting: 0, failing: false };
  const ANDROID = { kind: "android", people: 212, waiting: 0, failing: false };
  const texts = (found?: Element | null) =>
    [...(found?.querySelectorAll("li") ?? [])].map((li) => li.textContent);
  const section = () => root.querySelector("section.reminders");
  const needs = () => [...root.querySelectorAll("[data-need]")];
  const commands = (found?: Element) =>
    [...(found?.querySelectorAll("pre") ?? [])].map((pre) => pre.textContent);

  async function shown(push?: Push): Promise<void> {
    const server = new FakeServer();
    answerAll(server, { email: true });
    const failing = push?.phones.some((phones) => phones.failing);
    server.answer("GET", CONDITION, 200, {
      v: 1,
      needs: failing ? ["push_failing"] : [],
      mail: { refused: 0 },
      ...(push && { push }),
    });
    show(server);
    await page.shows(O.methodsOn("邮箱"));
  }

  it("says when something last woke each kind of phone", async () => {
    await shown({
      gateway: GATEWAY,
      ours: false,
      phones: [
        { ...IPHONES, worked_ts: day },
        ANDROID,
        { ...ANDROID, kind: "new_one", people: 2, worked_ts: day - HOUR },
      ],
    });
    await vi.waitFor(() =>
      expect(texts(section())).toEqual([
        `iPhone（1 个人）：最近一次送出去是 ${formatTime(day)}。`,
        "用 Google 推送的安卓手机（212 个人）：还没有送过。",
        `new_one（2 个人）：最近一次送出去是 ${formatTime(day - HOUR)}。`,
      ]),
    );
    expect(section()?.querySelector(".hint")?.textContent).toBe(T.hint(GATEWAY, false));
    expect(needs()).toEqual([]);
  });

  it("only mentions further down what may be over soon", async () => {
    await shown({
      gateway: GATEWAY,
      ours: false,
      phones: [{ ...ANDROID, worked_ts: day - HOUR, since_ts: day, waiting: 7 }],
    });
    await vi.waitFor(() =>
      expect(texts(section())).toEqual([
        "用 Google 推送的安卓手机（212 个人）：" +
          `从 ${formatTime(day)} 起一条也没有送出去，有 7 个人在等。`,
      ]),
    );
    expect(needs()).toEqual([]);
  });

  it("puts first which phones nothing wakes, and what to wait for", async () => {
    const since_ts = day - 30 * HOUR;
    await shown({
      gateway: GATEWAY,
      ours: false,
      phones: [
        { ...IPHONES, worked_ts: day },
        {
          ...ANDROID,
          since_ts,
          waiting: 90,
          failing: true,
          answer: { said: "silent", detail: "TimeoutError" },
        },
      ],
    });
    await vi.waitFor(() => expect(needs()).toHaveLength(1));
    const [need] = needs();
    expect(root.firstElementChild?.contains(need ?? null)).toBe(true);
    expect(need?.textContent).toContain(`${T.failing} ${T.failingWhy(GATEWAY)}`);
    expect(texts(need)).toEqual([
      "用 Google 推送的安卓手机（212 个人）：" +
        `从 ${formatTime(since_ts)} 起一条也没有送出去，有 90 个人在等。` +
        "这台服务器连不上推送网关（TimeoutError）。",
    ]);
    expect(need?.textContent).toContain(
      `${CONDITION_TEXT.cutOff(GATEWAY)}${CONDITION_TEXT.again}${T.tell}`,
    );
    expect(commands(need)).toEqual([]);
    expect(texts(section())).toHaveLength(2);
  });

  it.each([
    [
      { said: "not_gateway", detail: "HTTP 403" },
      "那里回答的不是推送网关（HTTP 403）。",
      CONDITION_TEXT.cutOff(GATEWAY),
    ],
    [
      { said: "broken", detail: "HTTP 502" },
      "推送网关自己出了故障（HTTP 502）。",
      CONDITION_TEXT.behind,
    ],
    [{ said: "unknown_app" }, "推送网关不认得这个 App。", CONDITION_TEXT.behind],
    [{ said: "taken" }, "推送网关连得上，是它没有把提醒交出去。", CONDITION_TEXT.behind],
  ] as const)("says what the gateway answers: %o", async (answer, says, advice) => {
    await shown({
      gateway: GATEWAY,
      ours: false,
      phones: [{ ...IPHONES, since_ts: day, waiting: 1, failing: true, answer }],
    });
    await vi.waitFor(() => expect(needs()).toHaveLength(1));
    const [need] = needs();
    expect(texts(need)[0]?.endsWith(`有 1 个人在等。${says}`)).toBe(true);
    expect(need?.textContent).toContain(`${advice}${CONDITION_TEXT.again}${T.tell}`);
  });

  it("has the commands where the gateway is on the server itself", async () => {
    await shown({
      gateway: GATEWAY,
      ours: true,
      phones: [{ ...IPHONES, since_ts: day, waiting: 1, failing: true, answer: { said: "taken" } }],
    });
    await vi.waitFor(() => expect(needs()).toHaveLength(1));
    const [need] = needs();
    expect(need?.textContent).toContain(T.ours);
    expect(need?.textContent).toContain(T.tell);
    expect(commands(need)).toEqual([T.command, T.logCommand]);
    expect(section()?.querySelector(".hint")?.textContent).toContain("满一小时");
  });

  it("is not there where no phone has asked to be woken", async () => {
    await shown();
    await vi.waitFor(() => expect(root.querySelector("section.codes")).not.toBeNull());
    expect(section()).toBeNull();
  });
});

describe("the servers that something waits for", () => {
  const T = CONNECTIONS_TEXT;
  const day = Date.UTC(2026, 11, 30, 2);
  const section = () => root.querySelector("section.connections");

  it("are looked at again after a new try, and nothing else is", async () => {
    const server = new FakeServer();
    answerAll(server, { email: true });
    const waiting = [{ server_name: "chat.example.org", since_ts: day, next_ts: day + 1 }];
    const servers = { arrived_ts: day, waiting, more: 0 };
    server.answer("GET", CONDITION, 200, { v: 1, needs: [], servers });
    server.answer("POST", RETRY, 200, { v: 1, tried: 1 });
    show(server);
    await page.shows(O.methodsOn("邮箱"));
    await vi.waitFor(() => expect(section()?.textContent).toContain(T.waiting(1)));
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });

    // What was read before stays while there is no other answer.
    server.failNetwork("GET", CONDITION);
    page.click(page.button(T.retry));
    await page.shows(T.trying(1));
    vi.advanceTimersByTime(5000);
    await vi.waitFor(() => expect(server.callsTo("GET", CONDITION)).toHaveLength(2));
    expect(section()?.textContent).toContain(T.waiting(1));

    server.answer("GET", CONDITION, 200, { v: 1, needs: [], servers: { ...servers, waiting: [] } });
    page.click(page.button(T.retry));
    await vi.waitFor(() => expect(server.callsTo("POST", RETRY)).toHaveLength(2));
    await vi.waitFor(() => expect(page.button(T.retry).disabled).toBe(false));
    vi.advanceTimersByTime(5000);
    await vi.waitFor(() => expect(section()?.textContent).toContain(T.noneWaiting));
    expect(page.buttons()).not.toContain(T.retry);
    expect(server.callsTo("GET", CONFIG)).toHaveLength(1);
  });
});

describe("the logins to the backend", () => {
  const lines = () => [...root.querySelectorAll(".logins li")].map((li) => li.textContent);
  const from = Date.UTC(2026, 11, 24, 2);
  const until = from + 8 * 3_600_000;

  it("names everybody who is logged in, and marks the operator's own", async () => {
    const server = new FakeServer();
    answerAll(server, { email: true });
    const session = { created_ts: from, expires_ts: until };
    server.answer("GET", SESSIONS, 200, {
      v: 1,
      items: [
        { actor: "ak", ...session, current: true },
        { actor: "install", ...session, created_ts: from - 60_000, current: false },
      ],
    });
    show(server);

    await vi.waitFor(() => expect(lines()).toHaveLength(2));
    expect(lines()).toEqual([
      `${L.line("ak", formatTime(from), formatTime(until))}${L.own}`,
      L.line("install", formatTime(from - 60_000), formatTime(until)),
    ]);
    // Whoever opened an operator's link first is there under the name of that operator.
    expect(root.textContent).toContain(L.hint);
  });

  it("ends all of them, once the operator has read that it is theirs too", async () => {
    const server = new FakeServer();
    answerAll(server, { email: true });
    server.answer("DELETE", SESSIONS, 200, { v: 1, ended: 1 });
    const allEnded = vi.fn();
    show(server, undefined, undefined, undefined, allEnded);

    page.click(page.button(L.end));
    await page.shows(L.warning);
    page.click(page.button(C.cancel));
    expect(root.textContent).not.toContain(L.warning);
    expect(server.callsTo("DELETE", SESSIONS)).toHaveLength(0);

    page.click(page.button(L.end));
    page.click(page.button(L.confirm));
    await vi.waitFor(() => expect(allEnded).toHaveBeenCalledOnce());
    expect(server.callsTo("DELETE", SESSIONS)).toHaveLength(1);
    expect(server.callsTo("DELETE", SESSIONS)[0]?.init.body).toBeUndefined();
  });

  it("can end them when it cannot say who they are, and says when that has failed", async () => {
    const server = new FakeServer();
    answerAll(server, { email: true });
    server.failNetwork("GET", SESSIONS);
    server.failNetwork("DELETE", SESSIONS);
    const ended = vi.fn();
    const allEnded = vi.fn();
    show(server, undefined, ended, undefined, allEnded);
    await vi.waitFor(() =>
      expect(root.querySelector(".logins")?.textContent).toContain(O.unavailable),
    );

    page.click(page.button(L.end));
    page.click(page.button(L.confirm));
    await page.shows(NOTICES.network);
    expect(allEnded).not.toHaveBeenCalled();

    // Somebody else has done it at the same time: this login is over as well.
    server.answer("DELETE", SESSIONS, 401, { errcode: "USIR_ADMIN_SESSION_INVALID" });
    page.click(page.button(L.confirm));
    await vi.waitFor(() => expect(ended).toHaveBeenCalledOnce());
    expect(allEnded).not.toHaveBeenCalled();
  });
});
