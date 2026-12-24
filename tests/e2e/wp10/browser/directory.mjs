// SPDX-License-Identifier: AGPL-3.0-only
// The directory's pages of the backend in a real browser, against the dev environment
// (AC11: the directory takes only the official server's assertions; R10-08, R03-15).
//
//   tools/dev/env.sh up
//   cd tests/e2e/wp10/browser && npm ci && npx playwright install chromium
//   node directory.mjs
//
// hs2 plays the official server: the directory trusts its assertions only, and its
// backend reaches the directory at directory_console_url (http://127.0.0.1:8092). An
// operator of hs2 signs in with a one-time link and works through the directory's
// pages: the communities, the review queue, the reports, refused servers, keywords,
// categories and the log. A keyword and a refused server made for this run are added in the
// page and removed again, so nothing else changes. The log then has these four changes with
// the operator's name, which the page finds in hs2's own log, and leads from there to all
// that came from this login. Checks that the browser calls the directory
// itself, with the assertion as a bearer token and without cookies or a referrer, that
// nothing lands in web storage, and that the content security policy allows the
// directory and is never violated. hs1 has a key too, but the directory answers hs2's
// backend only: the browser stops hs1's calls, its backend says it cannot reach the
// directory, and the directory's log shows that none of hs1's assertions arrived. Each
// page of the backend, the directory's and the others, fits the screen of a phone, in
// Chinese and, after a press on the button for it, in English. Neither links nor assertions
// are printed. USIR_E2E_CHROMIUM names a Chromium to use instead of Playwright's own.
// Prints PASS or FAIL per check and ALL PASS at the end.

import { execFileSync } from "node:child_process";
import { randomBytes } from "node:crypto";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright";
import { idle, recordRequests } from "./requests.mjs";
import { devServer, newLink, openLink } from "./server.mjs";

const ROOT = fileURLToPath(new URL("../../../../", import.meta.url));
const SERVERS = { hs1: "http://127.0.0.1:8008", hs2: "http://127.0.0.1:8009" };
const DIRECTORY = "http://127.0.0.1:8092";
const ASSERTION = "/_usir/admin/v1/directory_assertion";
const UPDATES = "/_usir/admin/v1/updates";
/** What the overview, the first page, reads each time it is shown (below /_usir/admin/v1/). */
const OVERVIEW_READS = [
  "reports",
  "accounts",
  "listed_communities",
  "blocked_servers",
  "blocked_communities",
  "closing_communities",
  "config",
  "sessions",
];
const WAIT_MS = 15_000;
/** The narrowest screen in use, and the width that WCAG 1.4.10 asks every page to fit. */
const PHONE = { width: 320, height: 640 };

const results = [];
function check(name, ok) {
  results.push(Boolean(ok));
  console.log(`${ok ? "PASS" : "FAIL"} ${name}`);
}

/** Letters only, so the directory takes it as one word that no community has. */
function uniqueWord() {
  return `zq${[...randomBytes(8)].map((b) => String.fromCharCode(97 + (b % 26))).join("")}`;
}

/** The directory's log lines since an RFC 3339 time that tell of a refused assertion. */
function refusedSince(since) {
  const out = execFileSync(
    "docker",
    [
      "compose",
      "-f",
      `${ROOT}server/deploy/dev/compose.yaml`,
      "logs",
      "--no-color",
      "--since",
      since,
      "directory",
    ],
    { cwd: ROOT, encoding: "utf8", stdio: ["ignore", "pipe", "ignore"], maxBuffer: 1 << 26 },
  );
  return out.split("\n").filter((line) => line.includes("admin request refused"));
}

async function signIn(context, server) {
  const page = await context.newPage();
  const errors = [];
  page.on("console", (m) => {
    if (m.type() === "error") errors.push(m.text());
  });
  page.on("pageerror", (e) => errors.push(`pageerror ${e.message}`));
  const requests = recordRequests(page);
  const answer = await openLink(page, newLink(devServer(server)));
  await page.getByText("e2e 已登录").waitFor({ timeout: WAIT_MS });
  return { page, errors, requests, answer };
}

async function open(page, name) {
  await page.getByRole("link", { name, exact: true }).click();
  await page.locator("main h2", { hasText: name }).waitFor({ timeout: WAIT_MS });
}

/** No notice on the page (role=alert) after the page has read what it reads. */
async function quiet(page) {
  await idle(page);
  return (await page.locator("main [role=alert]").count()) === 0;
}

const browser = await chromium.launch(
  process.env.USIR_E2E_CHROMIUM ? { executablePath: process.env.USIR_E2E_CHROMIUM } : {},
);
try {
  const context = await browser.newContext({ locale: "zh-CN" });
  await context.addInitScript(() => {
    window.__csp = [];
    document.addEventListener("securitypolicyviolation", (e) =>
      window.__csp.push(e.violatedDirective),
    );
  });

  // hs2, the official server.
  const { page, errors, requests, answer } = await signIn(context, "hs2");
  const csp = answer.headers()["content-security-policy"] ?? "";
  check(
    "hs2's backend may call the directory, and nothing else besides itself",
    csp.includes(`connect-src 'self' ${DIRECTORY};`),
  );
  await page.locator("nav section h2", { hasText: "目录" }).waitFor({ timeout: WAIT_MS });
  check("the backend of the official server has the directory's pages", true);

  await open(page, "目录里的社群");
  await page.locator("main .state").waitFor({ state: "detached", timeout: WAIT_MS });
  check("the communities the directory knows are read", await quiet(page));
  await page.locator("main select").selectOption("removed");
  check("and can be filtered by state", await quiet(page));
  const word = uniqueWord();
  await page.locator("form.add input").fill(word);
  await page.getByRole("button", { name: "查找", exact: true }).click();
  await page.getByText("目录里没有这样的社群。").waitFor({ timeout: WAIT_MS });
  check("and looked up, by a word that none of them has", await quiet(page));

  // What waits for an operator, on its own page and, counted, on the first one.
  const entries = page.locator("article.entry");
  await open(page, "待审核");
  check("the review queue is read", await quiet(page));
  const waits = { directory_review: await entries.count() };

  await open(page, "目录的举报");
  check("the directory's reports are read", await quiet(page));
  waits.directory_reports = await entries.count();

  await open(page, "概况");
  await idle(page);
  const counted = {};
  for (const name of Object.keys(waits)) {
    counted[name] = await page.locator(`main li[data-count="${name}"] strong`).textContent();
  }
  check(
    `the first page counts both (${JSON.stringify(counted)})`,
    // A page has 50 of them; the count is of all.
    Object.entries(waits).every(([name, first]) =>
      first < 50 ? counted[name] === String(first) : Number(counted[name]) >= first,
    ),
  );

  await open(page, "分类");
  await page.getByText(/^当前版本 \d+$/).waitFor({ timeout: WAIT_MS });
  check("the categories are read, with their version", await quiet(page));

  // Entries of this run: added in the page, then removed again.
  for (const [title, entry, what] of [
    ["关键词", word, "a keyword"],
    ["拒收的服务器", `*.${word}.example`, "a refused server"],
  ]) {
    const row = page.locator("ul.items li", { hasText: entry });
    await open(page, title);
    await page.locator("form.add textarea").waitFor({ timeout: WAIT_MS });
    await page.locator("form.add textarea").fill(entry);
    await page.getByRole("button", { name: "加入", exact: true }).click();
    await page.getByText("已保存。").waitFor({ timeout: WAIT_MS });
    await page.getByRole("button", { name: "刷新", exact: true }).click();
    await row.waitFor({ timeout: WAIT_MS });
    check(`${what} added in the page is in the directory's list`, await quiet(page));
    await row.getByRole("button", { name: "删除" }).click();
    await page.getByText("已保存。").waitFor({ timeout: WAIT_MS });
    const listed = page.waitForResponse(
      (r) => r.request().method() === "GET" && r.url().startsWith(`${DIRECTORY}/admin/v1/`),
      { timeout: WAIT_MS },
    );
    await page.getByRole("button", { name: "刷新", exact: true }).click();
    await listed;
    check("and is gone again once removed", (await quiet(page)) && (await row.count()) === 0);
  }

  // The directory's log has the four changes, the newest first.
  const made = ["不再拒收服务器", "拒收服务器", "改关键词", "改关键词"];
  /** What the first entries of the log say was done, those that say e2e did it. */
  const byUs = async (title) => {
    await page.locator("main h2", { hasText: title }).waitFor({ timeout: WAIT_MS });
    await entries.first().waitFor({ timeout: WAIT_MS });
    await idle(page);
    const first = await entries.evaluateAll((all) =>
      all.slice(0, 4).map((e) => [".meta", "h3"].map((part) => e.querySelector(part).textContent)),
    );
    return first.filter(([meta]) => meta.endsWith(" · e2e")).map(([, what]) => what);
  };
  await open(page, "目录的操作记录");
  check(
    "the directory's log has these changes, and hs2's log the name of who made them",
    JSON.stringify(await byUs("目录的操作记录")) === JSON.stringify(made),
  );
  await entries.first().getByRole("button", { name: "这次登录做的全部", exact: true }).click();
  await page.getByText(/^只列出编号 [\w-]{22} 的那次登录做的。$/).waitFor({ timeout: WAIT_MS });
  check(
    "it shows all that came from this login",
    JSON.stringify(await byUs("目录的操作记录")) === JSON.stringify(made) &&
      (await entries.count()) === 4,
  );
  await open(page, "治理日志");
  await entries
    .filter({ hasText: "取得目录的管理凭据" })
    .first()
    .getByRole("button", { name: "去看", exact: true })
    .click();
  check(
    "and so does the login in hs2's own log",
    JSON.stringify(await byUs("目录的操作记录")) === JSON.stringify(made) &&
      (await entries.count()) === 4,
  );
  check(
    "neither the address nor the browser's history has the number of the login",
    page.url() === `${SERVERS.hs2}/admin/directory/log` &&
      (await page.evaluate(() => Object.keys(history.state ?? {}).join())) === "entry",
  );

  await idle(page);
  const toDirectory = requests.filter((r) => r.origin === DIRECTORY && r.method !== "OPTIONS");
  check(
    `the browser calls the directory itself (${toDirectory.length} calls)`,
    toDirectory.length >= 8 && toDirectory.every((r) => r.path.startsWith("/admin/v1/")),
  );
  check(
    "with the assertion as a bearer token",
    toDirectory.every((r) => /^Bearer [A-Za-z0-9_-]+$/.test(r.authorization ?? "")),
  );
  check(
    "and without cookies or a referrer",
    toDirectory.every((r) => r.cookie === null && r.referer === null),
  );
  const own = requests.filter((r) => r.origin === SERVERS.hs2 && !r.path.startsWith("/admin/"));
  // Besides, the overview (the first page) reads its lists and the tunables once, and the
  // logs read who logged in.
  const reads = [...OVERVIEW_READS, "actions"].map((path) => `/_usir/admin/v1/${path}`);
  check(
    "from hs2 the page asks for the session, the server's version, the overview's reads, its log and one assertion, which lasts the whole run",
    own.every(
      (r) =>
        r.path.endsWith("/session") ||
        r.path === ASSERTION ||
        (r.method === "GET" && [UPDATES, ...reads].includes(r.path)),
    ) && own.filter((r) => r.path === ASSERTION).length === 1,
  );
  check(
    "no request to hs2 carries a bearer token",
    own.every((r) => r.authorization === null),
  );
  check(
    "nothing is kept in web storage",
    (await page.evaluate(() => localStorage.length + sessionStorage.length)) === 0,
  );
  check(
    "the only cookie is the backend session's",
    (await context.cookies()).every((c) => c.name === "usir_admin_session"),
  );
  const violations = await page.evaluate(() => window.__csp);
  check(`no content security policy violations (${violations.length})`, violations.length === 0);
  check(`no errors in the console (${errors.length})`, errors.length === 0);

  // On a phone: the list of pages hides behind a button, and no page is wider than the
  // screen, or the browser would show all of it too small to read.
  await page.setViewportSize(PHONE);
  const fitsPhone = async (language, menu) => {
    const names = await page.locator("nav a").allTextContents();
    const wider = [];
    for (const name of names) {
      await page.getByRole("button", { name: menu }).click();
      await open(page, name);
      await idle(page);
      const width = await page.evaluate(() => document.scrollingElement.scrollWidth);
      if (width > PHONE.width || (await page.locator("nav").isVisible())) {
        wider.push(`${name} ${width}`);
      }
    }
    check(
      `each of the ${names.length} pages fits a phone's screen in ${language}${wider.length ? `, but not ${wider.join(", ")}` : ""}`,
      names.length === 19 && wider.length === 0,
    );
  };
  await fitsPhone("Chinese", "菜单");

  // The other language: the button loads the page again, which stays where it is.
  const before = page.url();
  await page.getByRole("button", { name: "English" }).click();
  await page.getByText("Signed in as e2e until").waitFor({ timeout: WAIT_MS });
  await page.locator("main h2", { hasText: "The directory's log" }).waitFor({ timeout: WAIT_MS });
  await page
    .locator("nav section h2", { hasText: "Directory" })
    .waitFor({ state: "attached", timeout: WAIT_MS });
  check(
    "a button changes the page to English, and it stays where it is",
    page.url() === before && (await page.evaluate(() => document.documentElement.lang)) === "en",
  );
  const kept = await page.evaluate(() => [Object.entries(localStorage), sessionStorage.length]);
  check(
    "the browser keeps that choice and nothing else",
    JSON.stringify(kept) === '[[["usir_admin_language","en"]],0]',
  );
  await fitsPhone("English", "Menu");
  const late = [...errors, ...(await page.evaluate(() => window.__csp))];
  check(`without errors or violations in either language (${late.length})`, late.length === 0);

  // hs1 has an assertion key too, but the directory answers hs2's backend only: the
  // preflight from hs1's origin gets no permission, so the browser stops the call and
  // hs1's assertion never leaves it. The directory logs each assertion it refuses; a
  // made-up one sent from here afterwards shows that the log is read, and it must be
  // the only one. (That the directory refuses hs1's assertions themselves is checked
  // without a browser by tests/e2e/wp10/directory_admin.py.)
  const since = new Date().toISOString();
  const other = await signIn(context, "hs1");
  await other.page.locator("nav section h2", { hasText: "目录" }).waitFor({ timeout: WAIT_MS });
  await open(other.page, "关键词");
  await other.page.getByText("连不上目录").waitFor({ timeout: WAIT_MS });
  await idle(other.page);
  const stopped = other.requests.filter((r) => r.origin === DIRECTORY && r.method !== "OPTIONS");
  check(
    `hs1's backend cannot use the directory: the browser stops its calls (${stopped.length})`,
    stopped.length > 0 && stopped.every((r) => r.failed),
  );
  // "AAAA" decodes to three zero bytes, which the directory refuses as not_json; once
  // that line is in the log, so is any line that came before it.
  const control = await fetch(`${DIRECTORY}/admin/v1/session`, {
    headers: { authorization: "Bearer AAAA" },
  });
  let refused = [];
  for (let i = 0; i < 40 && !refused.some((line) => line.includes("not_json")); i += 1) {
    await new Promise((done) => setTimeout(done, 250));
    refused = refusedSince(since);
  }
  check(
    `and none of hs1's assertions reached the directory (${refused.length} refused: the made-up one)`,
    control.status === 401 && refused.length === 1 && refused[0].includes("not_json"),
  );
} finally {
  await browser.close();
}

const ok = results.length > 0 && results.every(Boolean);
console.log(ok ? "ALL PASS" : "SOME FAILED");
process.exitCode = ok ? 0 : 1;
