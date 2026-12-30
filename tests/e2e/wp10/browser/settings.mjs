// SPDX-License-Identifier: AGPL-3.0-only
// The self-hosted server's pages of the backend in a real browser (AC16: the backend of
// the one-click install sets the retention periods, the storage limits and the invite
// codes), with the overview and the tunables, against hs1 of the dev environment:
//
//   tools/dev/env.sh up
//   cd tests/e2e/wp10/browser && npm ci && npx playwright install chromium
//   node settings.mjs
//
// or against a server that the one-click install set up on this machine, through its
// ingress proxy over HTTPS (server.mjs says how).
//
// The operator signs in with a one-time link and works only in the pages; a second
// admin session reads beside them what each step did. The overview's counts and
// registration line match the server's lists and tunables, and its last section the
// version the server runs. While the server says that it lacks a security update (here
// the browser changes its answer), every page says so and how to upgrade. On the
// retention page a value out of range is refused before anything is sent; a shorter period,
// which would delete what is older, is saved but counts only a week later, which the page
// and the overview say, and is taken back. On the storage page a change is saved and read
// back, and put back to its default in the page; a size is typed in GB and arrives in
// bytes. The settings page lists every tunable, and dropped edits send nothing. On
// the invite codes page the invite requirement is switched (the overview says so) and
// switched back, a code with two uses and an expiry is issued, listed and revoked. On
// the announcements page (R01-09) one without a body is refused before anything is
// sent; one is published with a title and a language, is in server_info at once as
// typed, is changed (it comes back with a later ts and without its title) and taken
// down after a confirmation; the server's log has neither its title nor its body. On the
// contact page an address that is none is refused before anything is sent; an email address
// and a web page saved there are in server_info and at /.well-known/matrix/support at once,
// before login, and on the overview; both fields emptied, they are gone from there. Every
// change sent names only the tunable that changed. The page of the governance log then
// has the code issued and revoked, by its first group only, every change of a tunable with
// its new value, and both changes of the contact without the address. Whatever happens, the
// tunables touched and the contact are put back to the values read at the start, the code
// issued is revoked, the announcement is taken down and the second session ends. The server
// keeps revoked codes, so each run leaves one behind. Not to be run beside checks that
// register accounts there: for a moment the invite requirement is the other way round.
// Checks that the page talks only to its own server's admin API, without tokens (but for
// what the overview of hs1 asks the directory, which does not answer its backend), that its
// session cookie is out of the page's reach, that it keeps nothing in web storage, never
// violates its content security policy and logs no errors. Never prints tokens, links,
// cookies or invite codes. USIR_E2E_CHROMIUM names a Chromium to use instead of
// Playwright's own. Prints PASS or FAIL per check and ALL PASS at the end; exits 1 on any
// failure.

import { randomBytes } from "node:crypto";
import { chromium } from "playwright";
import { idle, recordRequests } from "./requests.mjs";
import { asksDirectory, chosenServer, newLink, openLink, saysStopped } from "./server.mjs";

const server = chosenServer();
const ADMIN = "/_usir/admin/v1";
/** Signs in to the directory where the server manages one; elsewhere it is 404. */
const MANAGES = `${ADMIN}/directory_assertion`;
const COOKIE = "usir_admin_session";
const WAIT_MS = 15_000;
const DAY_MS = 24 * 60 * 60 * 1000;
const GB = 1024 ** 3;
const TIME_ZONE = "Asia/Shanghai";
const CODE = /^[2-9A-HJ-NP-Z]{4}-[2-9A-HJ-NP-Z]{4}-[2-9A-HJ-NP-Z]{4}$/;

const DM_DAYS = "retention.dm_days";
const ACCOUNT_BYTES = "media.account_bytes";
const REQUIRED = "auth.invite_code_required";
const TOUCHED = [DM_DAYS, ACCOUNT_BYTES, REQUIRED];
const RETENTION_KEYS = [
  DM_DAYS,
  "retention.other_days",
  "community.retention_default_days",
  "community.retention_min_days",
  "community.retention_max_days",
  "community.dissolved_days",
  "media.system_days",
  "governance.report_retention_days",
];
const STORAGE_KEYS = [
  ACCOUNT_BYTES,
  "media.community_bytes",
  "media.member_bytes",
  "media.max_file_bytes",
  "media.system_max_file_bytes",
  "media.system_daily_bytes",
  "relay.max_file_mib",
  "governance.report_files_bytes",
];
const METHODS = {
  email: "邮箱",
  phone: "手机号",
  google: "Google",
  apple: "Apple",
  key: "密钥身份",
};

const results = [];
function check(name, ok) {
  results.push(Boolean(ok));
  console.log(`${ok ? "PASS" : "FAIL"} ${name}`);
}

/** A call to the server's admin API with the second session; its body is never printed. */
async function call(method, path, cookie, body) {
  const headers = { Accept: "application/json", Cookie: `${COOKIE}=${cookie}` };
  if (body !== undefined) headers["Content-Type"] = "application/json";
  const answer = await fetch(server.api + ADMIN + path, {
    method,
    headers,
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  const text = await answer.text();
  let json = {};
  try {
    json = text ? JSON.parse(text) : {};
  } catch {
    json = {};
  }
  return { status: answer.status, json };
}

function need(step, answer) {
  if (answer.status !== 200) {
    throw new Error(
      `set-up step failed: ${step}: http ${answer.status} ${answer.json.errcode ?? ""}`,
    );
  }
  return answer.json;
}

/** The second admin session, which reads what the pages did. */
async function adminCookie() {
  const token = newLink(server).split("#link=")[1];
  const answer = await fetch(`${server.api}${ADMIN}/session`, {
    method: "POST",
    headers: { "Content-Type": "application/json", Accept: "application/json" },
    body: JSON.stringify({ v: 1, link_token: token }),
  });
  for (const cookie of answer.headers.getSetCookie()) {
    const pair = cookie.split(";", 1)[0];
    if (pair.slice(0, pair.indexOf("=")).trim() === COOKIE) {
      return pair.slice(pair.indexOf("=") + 1);
    }
  }
  throw new Error(`set-up step failed: admin session: http ${answer.status}`);
}

/** A time as a datetime-local field in TIME_ZONE shows it, to the minute. */
function localInput(ts) {
  const parts = Object.fromEntries(
    new Intl.DateTimeFormat("en-CA", {
      timeZone: TIME_ZONE,
      year: "numeric",
      month: "2-digit",
      day: "2-digit",
      hour: "2-digit",
      minute: "2-digit",
      hourCycle: "h23",
    })
      .formatToParts(new Date(ts))
      .map((part) => [part.type, part.value]),
  );
  return `${parts.year}-${parts.month}-${parts.day}T${parts.hour}:${parts.minute}`;
}

/** Letters only: a word no log or announcement has before this run. */
function uniqueWord() {
  return `zq${[...randomBytes(10)].map((b) => String.fromCharCode(97 + (b % 26))).join("")}`;
}

/** What the server says about itself to every app, before login. */
async function serverInfo() {
  const answer = await fetch(`${server.api}/_usir/client/v1/server_info`, {
    headers: { Accept: "application/json" },
  });
  return need("server_info", { status: answer.status, json: await answer.json() });
}

const announcements = async () => (await serverInfo()).announcements;

/** The contact where the Matrix specification has it, for other servers and other apps. */
async function support() {
  const answer = await fetch(`${server.api}/.well-known/matrix/support`);
  return { status: answer.status, json: await answer.json() };
}

async function open(page, name) {
  await page.locator("nav").getByRole("link", { name, exact: true }).click();
  await page.locator("main h2", { hasText: name }).waitFor({ timeout: WAIT_MS });
}

/** Nothing went wrong on the page (role=alert) once it has read what it reads. */
async function quiet(page) {
  await idle(page);
  return (await page.locator("main [role=alert]:not(.update *)").count()) === 0;
}

const cookie = await adminCookie();
const before = need("config", await call("GET", "/config", cookie)).values;
const entryOf = async (key) =>
  need("config", await call("GET", "/config", cookie)).values[key] ?? {};
const valueOf = async (key) => (await entryOf(key)).value;
const contactBefore = need("contact", await call("GET", "/contact", cookie));
let issuedCode = null;
let announcementId = null;
const since = new Date().toISOString();

const browser = await chromium.launch({
  args: server.browserArgs,
  ...(process.env.USIR_E2E_CHROMIUM ? { executablePath: process.env.USIR_E2E_CHROMIUM } : {}),
});
try {
  const context = await browser.newContext({ locale: "zh-CN", timezoneId: TIME_ZONE });
  await context.addInitScript(() => {
    window.__csp = [];
    document.addEventListener("securitypolicyviolation", (e) =>
      window.__csp.push(e.violatedDirective),
    );
  });
  const page = await context.newPage();
  const errors = [];
  const answers = new Map();
  page.on("response", (r) => answers.set(new URL(r.url()).pathname, r.status()));
  page.on("console", (m) => {
    // The browser reports every answer of 400 and up as an error. Asked once whether it
    // manages the directory, a server that does not answers 404 (looked at below).
    const expected =
      saysStopped(m) ||
      (m.text().includes("a status of 404") && m.location().url === server.origin + MANAGES);
    if (m.type() === "error" && !expected) errors.push(m.text());
  });
  page.on("pageerror", (e) => errors.push(`pageerror ${e.message}`));
  const requests = recordRequests(page);
  const patches = () => requests.filter((r) => r.method === "PATCH");
  await openLink(page, newLink(server));
  await page.getByText("e2e 已登录").waitFor({ timeout: WAIT_MS });

  // -- the overview, the first page ---------------------------------------------------
  const counts = {};
  for (const name of ["reports", "accounts", "servers", "communities"]) {
    const strong = page.locator(`main li[data-count="${name}"] strong`);
    await page
      .locator(`main li[data-count="${name}"] strong`, { hasText: /^(\d+( 以上)?|读不到)$/ })
      .waitFor({ timeout: WAIT_MS });
    counts[name] = await strong.textContent();
  }
  const servers = need("blocked servers", await call("GET", "/blocked_servers", cookie));
  const openReports = need("open reports", await call("GET", "/reports?state=open", cookie));
  check(
    "the overview counts the open reports and the blocked servers as the server lists them",
    counts.servers === String(servers.items.length) &&
      counts.reports === `${openReports.items.length}${openReports.next_cursor ? " 以上" : ""}`,
  );
  check(
    "every count of the overview is read",
    Object.values(counts).every((text) => /^\d+( 以上)?$/.test(text ?? "")),
  );
  const on = Object.entries(METHODS)
    .filter(([method]) => before[`auth.registration_${method}`]?.value === true)
    .map(([, label]) => label);
  const methodsLine = on.length === 0 ? "所有注册方式都关着" : `开着的注册方式：${on.join("、")}`;
  await page.locator("main .registration .methods").waitFor({ timeout: WAIT_MS });
  check(
    "the overview names the registration methods that are on, and whether a code is needed",
    (await page.locator("main .registration .methods").textContent()).startsWith(methodsLine) &&
      (await page.locator("main .registration .invite").textContent()) ===
        (before[REQUIRED].value ? "注册要邀请码。" : "注册不要邀请码。") &&
      (await quiet(page)),
  );

  const updates = need("version", await call("GET", "/updates", cookie));
  const version = page.locator("main .version");
  await version
    .getByText(`装着的是第 ${updates.release} 版（${updates.date}）。`)
    .waitFor({ timeout: WAIT_MS });
  check(
    "the overview names the version the server runs, and what it knows of newer ones",
    (await version.textContent()).includes(
      updates.newer?.security
        ? "缺安全更新"
        : updates.newer
          ? "有更新的版本"
          : !updates.checking
            ? "不查有没有新版本"
            : updates.checked_ts === undefined
              ? "还没有查到"
              : "没有更新的版本",
    ),
  );
  const notice = page.locator("main .update");
  const announced = await notice.count();
  const asked = `**${ADMIN}/updates`;
  await page.route(asked, (route) =>
    route.fulfill({
      json: {
        ...updates,
        checking: true,
        checked_ts: Date.now(),
        newer: { release: updates.release + 1, date: "2027-01-10", security: true },
      },
    }),
  );
  await page.reload();
  await notice
    .getByText(`最新的是第 ${updates.release + 1} 版（2027-01-10）`)
    .waitFor({ timeout: WAIT_MS });
  await notice.getByText("怎样升级").click();
  const steps = notice.getByText("sudo usir-admin upgrade");
  await steps.waitFor({ timeout: WAIT_MS });
  await open(page, "公告");
  check(
    "a missing security update stays announced from page to page, with the steps to upgrade",
    (await notice.isVisible()) && (await steps.isVisible()),
  );
  await page.unroute(asked);
  await open(page, "概况");
  await page.locator("main").getByRole("button", { name: "刷新" }).click();
  await version.getByText(`装着的是第 ${updates.release} 版`).waitFor({ timeout: WAIT_MS });
  if (announced === 0) await notice.waitFor({ state: "detached", timeout: WAIT_MS });
  check(
    "it is gone once the server no longer says so, after the overview's reload",
    (await notice.count()) === announced,
  );

  const directoryPages = page.locator("nav section h2", { hasText: "目录" });
  check(
    "the directory's pages are there only where the server manages the directory",
    [200, 404].includes(answers.get(MANAGES)) &&
      (await directoryPages.count()) === (answers.get(MANAGES) === 200 ? 1 : 0),
  );

  // -- retention ----------------------------------------------------------------------
  await open(page, "保留期");
  const rows = page.locator("main li.tunable");
  await rows.first().waitFor({ timeout: WAIT_MS });
  check(
    "the retention page shows the eight retention periods in its order",
    JSON.stringify(await rows.evaluateAll((li) => li.map((r) => r.dataset.key))) ===
      JSON.stringify(RETENTION_KEYS),
  );
  const row = (key) => page.locator(`main li.tunable[data-key="${key}"]`);
  const save = page.locator("main .save-bar button").first();
  await row(DM_DAYS).locator("input").fill("0");
  await row(DM_DAYS).getByText("不能小于 1 天。").waitFor({ timeout: WAIT_MS });
  check(
    "a retention period of 0 days is refused in the page, before anything is sent",
    (await save.isDisabled()) && patches().length === 0,
  );
  const days = before[DM_DAYS].value;
  await row(DM_DAYS)
    .locator("input")
    .fill(String(days - 1));
  await row(DM_DAYS).getByText("要过 7 天才生效").waitFor({ timeout: WAIT_MS });
  await save.click();
  await page.getByText("已经保存。改短的保存期要等几天才生效").waitFor({ timeout: WAIT_MS });
  const shorter = await entryOf(DM_DAYS);
  const inDays = (shorter.next_from_ts - Date.now()) / DAY_MS;
  check(
    `keeping messages for less time waits a week: ${days} days until then, ${days - 1} after`,
    shorter.value === days && shorter.next_value === days - 1 && inDays > 6.9 && inDays <= 7,
  );
  await open(page, "概况");
  const waiting = page.locator("main section.waiting");
  await waiting.waitFor({ timeout: WAIT_MS });
  check(
    "the overview says so too",
    (await waiting.locator("li").textContent()).includes(`${days} 天改成 ${days - 1} 天`),
  );
  await waiting.getByRole("link").click();
  await row(DM_DAYS)
    .getByRole("button", { name: `收回，仍用 ${days} 天`, exact: true })
    .click();
  await save.click();
  await page.getByText("已经保存，立即生效，不用重启。").waitFor({ timeout: WAIT_MS });
  check(
    "taken back in the page, nothing waits on the server any more",
    (await valueOf(DM_DAYS)) === days &&
      (await entryOf(DM_DAYS)).next_value === undefined &&
      (await quiet(page)),
  );

  // -- storage --------------------------------------------------------------------------
  await open(page, "存储额度");
  await rows.first().waitFor({ timeout: WAIT_MS });
  check(
    "the storage page shows the eight limits in its order",
    JSON.stringify(await rows.evaluateAll((li) => li.map((r) => r.dataset.key))) ===
      JSON.stringify(STORAGE_KEYS),
  );
  const accountBytes = before[ACCOUNT_BYTES].value;
  const unit = row(ACCOUNT_BYTES).locator("select");
  const amount = row(ACCOUNT_BYTES).locator("input");
  check(
    "an account's file space is shown in GB",
    accountBytes % GB !== 0 ||
      ((await amount.inputValue()) === String(accountBytes / GB) &&
        (await unit.inputValue()) === "GB"),
  );
  const gigabytes = accountBytes / GB + 1;
  await amount.fill(String(gigabytes));
  await unit.selectOption("GB");
  await save.click();
  await page.getByText("已经保存，立即生效，不用重启。").waitFor({ timeout: WAIT_MS });
  check(
    `${gigabytes} GB typed in the page are ${gigabytes * GB} bytes on the server`,
    (await valueOf(ACCOUNT_BYTES)) === Math.round(gigabytes * GB) && (await quiet(page)),
  );
  await row(ACCOUNT_BYTES).getByRole("button", { name: "改回默认", exact: true }).click();
  await save.click();
  await page.getByText("已经保存，立即生效，不用重启。").waitFor({ timeout: WAIT_MS });
  check(
    "the account's file space is back to its default on the server",
    (await valueOf(ACCOUNT_BYTES)) === before[ACCOUNT_BYTES].default,
  );

  // -- every tunable ------------------------------------------------------------------
  await open(page, "可调数值");
  await rows.first().waitFor({ timeout: WAIT_MS });
  const keys = await rows.evaluateAll((li) => li.map((r) => r.dataset.key));
  check(
    `the settings page lists every tunable of the server (${keys.length}), in key order`,
    JSON.stringify(keys) === JSON.stringify(Object.keys(before).sort()),
  );
  const groups = await page.locator("main section.tunables h3").allTextContents();
  check(
    `by sub-package (${groups.length} groups)`,
    groups.length === new Set(keys.map((k) => k.split(".")[0])).size &&
      groups.includes("注册和登录（auth）"),
  );
  const sent = patches().length;
  await row("governance.reports_per_day").locator("input").fill("abc");
  await row("auth.pow_difficulty_key").locator("input").fill("9");
  await page.getByRole("button", { name: "撤销改动", exact: true }).click();
  await idle(page);
  check(
    "dropped edits send nothing and leave the fields as the server has them",
    patches().length === sent &&
      (await row("auth.pow_difficulty_key").locator("input").inputValue()) ===
        String(before["auth.pow_difficulty_key"].value) &&
      (await quiet(page)),
  );

  // -- invite codes ---------------------------------------------------------------------
  await open(page, "邀请码");
  const toggle = page.locator(`main li.tunable[data-key="${REQUIRED}"] input[type=checkbox]`);
  await toggle.waitFor({ timeout: WAIT_MS });
  await toggle.click();
  await save.click();
  await page.getByText("已经保存，立即生效，不用重启。").waitFor({ timeout: WAIT_MS });
  const required = await valueOf(REQUIRED);
  await open(page, "概况");
  await page.locator("main .registration .invite").waitFor({ timeout: WAIT_MS });
  const said = await page.locator("main .registration .invite").textContent();
  await open(page, "邀请码");
  await toggle.waitFor({ timeout: WAIT_MS });
  await toggle.click();
  await save.click();
  await page.getByText("已经保存，立即生效，不用重启。").waitFor({ timeout: WAIT_MS });
  check(
    "the invite requirement switched in the page is the server's, and the overview says so",
    required === !before[REQUIRED].value &&
      said === (required ? "注册要邀请码。" : "注册不要邀请码。") &&
      (await valueOf(REQUIRED)) === before[REQUIRED].value,
  );

  const issue = page.locator("main section section", { hasText: "签发一个邀请码" }).locator("form");
  await issue.locator("input").first().fill("0");
  await issue.getByRole("button", { name: "签发", exact: true }).click();
  await page.getByText("次数要是 1 到 1000000 之间的整数。").waitFor({ timeout: WAIT_MS });
  check(
    "0 uses are refused in the page, before anything is sent",
    !requests.some((r) => r.method === "POST" && r.path === `${ADMIN}/invite_codes`),
  );
  const expiry = Math.floor((Date.now() + 86_400_000) / 60_000) * 60_000;
  await issue.locator("input").first().fill("2");
  await issue.locator("input[type=datetime-local]").fill(localInput(expiry));
  await issue.getByRole("button", { name: "签发", exact: true }).click();
  const shown = page.locator("main .issued code.code");
  await shown.waitFor({ timeout: WAIT_MS });
  issuedCode = await shown.textContent();
  const listed = need("invite codes", await call("GET", "/invite_codes", cookie)).items.find(
    (item) => item.code === issuedCode,
  );
  check(
    "the code issued in the page is on the server with two uses and the expiry typed",
    CODE.test(issuedCode ?? "") &&
      listed?.max_uses === 2 &&
      listed?.expires_ts === expiry &&
      listed?.uses === 0 &&
      (await quiet(page)),
  );
  const entry = page.locator("main article.entry", { hasText: issuedCode });
  const more = page.getByRole("button", { name: "再读一页", exact: true });
  while ((await entry.count()) === 0 && (await more.count()) > 0) {
    await more.click();
    await idle(page);
  }
  await entry.locator(".meta strong", { hasText: "可以用" }).waitFor({ timeout: WAIT_MS });
  check(
    "it is listed as usable, used 0 of 2 times",
    (await entry.textContent()).includes("已用 0 次，共 2 次"),
  );
  await entry.getByRole("button", { name: "撤销", exact: true }).click();
  await entry.getByRole("button", { name: "撤销", exact: true }).click();
  await entry.locator(".meta strong", { hasText: "已撤销" }).waitFor({ timeout: WAIT_MS });
  const revoked = need("invite codes", await call("GET", "/invite_codes", cookie)).items.find(
    (item) => item.code === issuedCode,
  );
  check(
    "revoked in the page after a confirmation, it is revoked on the server",
    revoked?.revoked === true && (await entry.getByRole("button").count()) === 0,
  );

  // -- announcements --------------------------------------------------------------------
  await open(page, "公告");
  await page.locator("main .usage").waitFor({ timeout: WAIT_MS });
  const publish = page.locator("main section section", { hasText: "发布公告" }).locator("form");
  await publish.locator("textarea[name=body]").fill("  \n ");
  await publish.getByRole("button", { name: "发布", exact: true }).click();
  await page.getByText("请写公告的内容。").waitFor({ timeout: WAIT_MS });
  check(
    "an announcement without a body is refused in the page, before anything is sent",
    !requests.some((r) => r.method === "POST" && r.path === `${ADMIN}/announcements`),
  );
  const words = { title: uniqueWord(), body: uniqueWord(), changed: uniqueWord() };
  const title = `维护通知 ${words.title}`;
  const body = `今晚停机维护一小时。\n<b>不是网页</b> ${words.body}`;
  await publish.locator("input[name=title]").fill(title);
  await publish.locator("textarea[name=body]").fill(body);
  await publish.locator("select[name=lang]").selectOption("zh");
  await publish.getByRole("button", { name: "发布", exact: true }).click();
  const published = page.locator("main article.announcement", { hasText: words.title });
  await published.waitFor({ timeout: WAIT_MS });
  announcementId = await published.getAttribute("data-id");
  const first = (await announcements()).find((a) => a.id === announcementId);
  check(
    "the announcement published in the page is in server_info at once, as typed",
    first?.title === title &&
      first?.body === body &&
      first?.lang === "zh" &&
      (await published.locator("blockquote").textContent()) === body &&
      (await published.locator("blockquote b").count()) === 0 &&
      (await quiet(page)),
  );
  const mine = page.locator(`main article.announcement[data-id="${announcementId}"]`);
  await mine.getByRole("button", { name: "修改", exact: true }).click();
  await mine.locator("input[name=title]").fill("");
  await mine.locator("textarea[name=body]").fill(`改到明晚维护。${words.changed}`);
  await mine.getByRole("button", { name: "保存", exact: true }).click();
  await mine.locator("h3", { hasText: "（没有标题）" }).waitFor({ timeout: WAIT_MS });
  const changed = await announcements();
  const again = changed.find((a) => a.id === announcementId);
  check(
    "changed in the page, it comes back in server_info first, with a later ts and no title",
    changed[0]?.id === announcementId &&
      again?.body === `改到明晚维护。${words.changed}` &&
      again?.title === undefined &&
      again?.ts > first?.ts &&
      (await page.locator("main article.announcement").first().getAttribute("data-id")) ===
        announcementId &&
      (await quiet(page)),
  );
  await mine.getByRole("button", { name: "撤下", exact: true }).click();
  await mine.getByRole("button", { name: "撤下", exact: true }).click();
  await mine.waitFor({ state: "detached", timeout: WAIT_MS });
  const left = await announcements();
  check(
    "taken down in the page after a confirmation, it is gone from server_info",
    !left.some((a) => a.id === announcementId) && (await quiet(page)),
  );
  if (!left.some((a) => a.id === announcementId)) announcementId = null;
  const log = server.logsSince(since);
  check(
    "the server's log has neither the announcement's title nor its body",
    log.includes("announcement.publish") && Object.values(words).every((w) => !log.includes(w)),
  );

  // -- how users reach the operator ------------------------------------------------------
  await open(page, "联系方式");
  const contactForm = page.locator("main form.contact-form");
  await contactForm.waitFor({ timeout: WAIT_MS });
  const emailField = contactForm.locator("input[name=email]");
  const pageField = contactForm.locator("input[name=page]");
  const saveContact = contactForm.getByRole("button", { name: "保存", exact: true });
  await emailField.fill("help");
  await pageField.fill("");
  await saveContact.click();
  await page.getByText("这不是一个邮箱。").waitFor({ timeout: WAIT_MS });
  check(
    "a contact that is no email address is refused in the page, before anything is sent",
    !requests.some((r) => r.method === "PUT" && r.path === `${ADMIN}/contact`),
  );
  const contactWord = uniqueWord();
  const contact = {
    email: `${contactWord}@example.org`,
    page: `https://example.org/${contactWord}`,
  };
  await emailField.fill(contact.email);
  // As people type it, without the scheme.
  await pageField.fill(`example.org/${contactWord}`);
  await saveContact.click();
  await page.getByText("已经保存，App 几分钟以后就看得到。").waitFor({ timeout: WAIT_MS });
  const told = await serverInfo();
  const matrix = await support();
  check(
    "the contact saved in the page is in server_info at once, before login",
    JSON.stringify(told.contact) === JSON.stringify(contact) &&
      (await pageField.inputValue()) === contact.page &&
      (await quiet(page)),
  );
  check(
    "and where the Matrix specification has it",
    matrix.status === 200 &&
      matrix.json.support_page === contact.page &&
      matrix.json.contacts?.length === 1 &&
      matrix.json.contacts[0].email_address === contact.email &&
      matrix.json.contacts[0].role === "m.role.admin",
  );
  await open(page, "概况");
  const onOverview = page.locator("main section.contact");
  await onOverview.getByText(contact.email).waitFor({ timeout: WAIT_MS });
  check(
    "the overview shows it as text, with a link to the page only",
    (await onOverview.textContent()).includes(contact.page) &&
      (await onOverview.locator("a").count()) === 1,
  );
  await onOverview.getByRole("link", { name: "去改", exact: true }).click();
  await contactForm.waitFor({ timeout: WAIT_MS });
  await emailField.fill("");
  await pageField.fill("");
  await saveContact.click();
  await page.getByText("已经去掉。").waitFor({ timeout: WAIT_MS });
  const gone = await support();
  check(
    "both fields emptied, it is gone from both places",
    JSON.stringify((await serverInfo()).contact) === "{}" &&
      gone.status === 404 &&
      gone.json.errcode === "M_NOT_FOUND",
  );
  const contactLog = server.logsSince(since);
  check(
    "the server's log has the change and not the address",
    contactLog.includes("contact.set") && !contactLog.includes(contactWord),
  );

  // -- the governance log: what the operator did above ---------------------------------
  await open(page, "治理日志");
  const logged = page.locator("main ul.entries article.entry");
  /** The newest entries of one kind, once the first has the title it should have. */
  const newest = async (kind, title, count) => {
    await page.locator("main .filters select").selectOption(kind);
    await logged.first().locator("h3", { hasText: title }).waitFor({ timeout: WAIT_MS });
    return (await logged.allInnerTexts()).slice(0, count);
  };
  const codes = await newest("invite", "撤销邀请码", 2);
  check(
    "the governance log has the code revoked and issued, and shows only its first group",
    codes[1]?.startsWith("签发邀请码") &&
      codes.every(
        (s) => s.includes("· e2e") && s.includes(issuedCode.slice(0, 4)) && !s.includes(issuedCode),
      ),
  );
  const changes = patches()
    .map((r) => Object.entries(r.body.values)[0])
    .reverse();
  const tunables = await newest("config", "改可调数值", changes.length);
  check(
    "and every change of a tunable with its new value, newest first",
    tunables.length === changes.length &&
      changes.every(
        ([key, value], i) =>
          tunables[i].includes("· e2e") &&
          tunables[i].includes(key) &&
          tunables[i].includes(`新值：${value}`),
      ) &&
      (await quiet(page)),
  );

  const contacts = await newest("contact", "改联系方式", 2);
  check(
    "and both changes of the contact, without the address",
    contacts.length === 2 &&
      contacts.every((s) => s.includes("· e2e") && !s.includes(contactWord)) &&
      (await quiet(page)),
  );

  // -- what the page did not do ------------------------------------------------------
  await idle(page);
  check(
    `every change sent names only the tunable that changed (${patches().length} sent)`,
    patches().length === 6 &&
      patches().every((r) => r.body?.v === 1 && Object.keys(r.body?.values ?? {}).length === 1),
  );
  const own = requests.filter((r) => !asksDirectory(r));
  const elsewhere = own.filter(
    (r) =>
      r.origin !== server.origin ||
      !(r.path.startsWith("/admin/") || r.path.startsWith(`${ADMIN}/`)),
  );
  check(
    `the page talks only to ${server.name}'s admin API (${own.length} requests)`,
    elsewhere.length === 0,
  );
  check(
    "no request carries a bearer token",
    own.every((r) => r.authorization === null),
  );
  const [session, ...others] = await context.cookies();
  check(
    "the page's one cookie is out of its reach and of other sites', and never sent in clear",
    others.length === 0 &&
      session?.name === COOKIE &&
      session.httpOnly &&
      session.sameSite === "Strict" &&
      session.secure,
  );
  check(
    "nothing is kept in web storage",
    (await page.evaluate(() => localStorage.length + sessionStorage.length)) === 0,
  );
  const violations = await page.evaluate(() => window.__csp);
  check(`no content security policy violations (${violations.length})`, violations.length === 0);
  check(`no errors in the console (${errors.length})`, errors.length === 0);
} finally {
  await browser.close();
  // Put back what the run changed, whatever happened.
  const values = Object.fromEntries(TOUCHED.map((key) => [key, before[key].value]));
  const restored = await call("PATCH", "/config", cookie, { v: 1, values });
  if (restored.status !== 200) {
    console.log(`FAIL putting the tunables back: http ${restored.status}`);
    results.push(false);
  }
  const contactAfter = await call("PUT", "/contact", cookie, contactBefore);
  if (contactAfter.status !== 200) {
    console.log(`FAIL putting the contact back: http ${contactAfter.status}`);
    results.push(false);
  }
  if (issuedCode !== null) {
    await call("DELETE", `/invite_codes/${encodeURIComponent(issuedCode)}`, cookie);
  }
  if (announcementId !== null) {
    await call("DELETE", `/announcements/${encodeURIComponent(announcementId)}`, cookie);
  }
  await call("DELETE", "/session", cookie);
}

const ok = results.length > 0 && results.every(Boolean);
console.log(ok ? "ALL PASS" : "SOME FAILED");
process.exitCode = ok ? 0 : 1;
