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
// pages: the communities, the review queue, the reports, refused servers, keywords and
// categories. A keyword made for this run is added in the page and removed again, so
// nothing else changes. Checks that the browser calls the directory itself, with the
// assertion as a bearer token and without cookies or a referrer, that nothing lands in
// web storage, and that the content security policy allows the directory and is never
// violated. hs1 has a key too, but the directory answers hs2's backend only: the
// browser stops hs1's calls, its backend says it cannot reach the directory, and
// the directory's log shows that none of hs1's assertions arrived.
// Neither links nor assertions are printed. USIR_E2E_CHROMIUM names a Chromium to use
// instead of Playwright's own. Prints PASS or FAIL per check and ALL PASS at the end.

import { execFileSync } from "node:child_process";
import { randomBytes } from "node:crypto";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright";

const ROOT = fileURLToPath(new URL("../../../../", import.meta.url));
const SERVERS = { hs1: "http://127.0.0.1:8008", hs2: "http://127.0.0.1:8009" };
const DIRECTORY = "http://127.0.0.1:8092";
const ASSERTION = "/_usir/admin/v1/directory_assertion";
/** What the overview, the first page, reads each time it is shown (below /_usir/admin/v1/). */
const OVERVIEW_READS = ["reports", "accounts", "blocked_servers", "blocked_communities", "config"];
const WAIT_MS = 15_000;

const results = [];
function check(name, ok) {
  results.push(Boolean(ok));
  console.log(`${ok ? "PASS" : "FAIL"} ${name}`);
}

/** A fresh one-time login link; kept in memory only. */
function newLink(server) {
  const out = execFileSync(`${ROOT}tools/dev/env.sh`, ["admin", server, "link", "--name", "e2e"], {
    cwd: ROOT,
    encoding: "utf8",
    stdio: ["ignore", "pipe", "ignore"],
  });
  const found = out.match(/https?:\/\/\S+#link=\S+/);
  if (!found) {
    throw new Error(`set-up step failed: no admin login link from ${server}`);
  }
  return found[0];
}

/** Letters only, so the directory takes it as one word that no community has. */
function uniqueWord() {
  return `zq${[...randomBytes(8)].map((b) => String.fromCharCode(97 + (b % 26))).join("")}`;
}

/**
 * What the page sends: method, URL without query, the headers that matter here, and
 * whether the browser stopped the request. The headers stay undefined until Playwright
 * has them, so a check that expects null fails rather than passes early.
 */
function recordRequests(page) {
  const seen = [];
  const entries = new WeakMap();
  page.on("request", async (r) => {
    const url = new URL(r.url());
    const entry = { method: r.method(), origin: url.origin, path: url.pathname, failed: false };
    entries.set(r, entry);
    seen.push(entry);
    const headers = await r.allHeaders();
    entry.authorization = headers.authorization ?? null;
    entry.cookie = headers.cookie ?? null;
    entry.referer = headers.referer ?? null;
  });
  page.on("requestfailed", (r) => {
    const entry = entries.get(r);
    if (entry) entry.failed = true;
  });
  return seen;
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
  const answer = await page.goto(newLink(server));
  await page.getByText("e2e 已登录").waitFor({ timeout: WAIT_MS });
  return { page, errors, requests, answer };
}

async function open(page, name) {
  await page.getByRole("link", { name, exact: true }).click();
  await page.locator("main h2", { hasText: name }).waitFor({ timeout: WAIT_MS });
}

/** No notice on the page (role=alert) after the page has read what it reads. */
async function quiet(page) {
  await page.waitForLoadState("networkidle");
  return (await page.locator("main [role=alert]").count()) === 0;
}

const browser = await chromium.launch(
  process.env.USIR_E2E_CHROMIUM ? { executablePath: process.env.USIR_E2E_CHROMIUM } : {},
);
try {
  const context = await browser.newContext();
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

  await open(page, "待审核");
  check("the review queue is read", await quiet(page));

  await open(page, "目录的举报");
  check("the directory's reports are read", await quiet(page));

  await open(page, "拒收的服务器");
  check("the refused servers are read", await quiet(page));

  await open(page, "分类");
  await page.getByText(/^当前版本 \d+$/).waitFor({ timeout: WAIT_MS });
  check("the categories are read, with their version", await quiet(page));

  // A keyword of this run: added in the page, then removed again.
  const word = uniqueWord();
  await open(page, "关键词");
  await page.locator("form.add input").waitFor({ timeout: WAIT_MS });
  await page.locator("form.add input").fill(word);
  await page.getByRole("button", { name: "加入", exact: true }).click();
  await page.getByText("已保存。").waitFor({ timeout: WAIT_MS });
  await page.getByRole("button", { name: "刷新", exact: true }).click();
  await page.locator("ul.items li", { hasText: word }).waitFor({ timeout: WAIT_MS });
  check("a keyword added in the page is in the directory's list", await quiet(page));
  await page
    .locator("ul.items li", { hasText: word })
    .getByRole("button", { name: "删除" })
    .click();
  await page.getByText("已保存。").waitFor({ timeout: WAIT_MS });
  await page.getByRole("button", { name: "刷新", exact: true }).click();
  await page.waitForLoadState("networkidle");
  check(
    "and is gone again once removed",
    (await page.locator("ul.items li", { hasText: word }).count()) === 0 && (await quiet(page)),
  );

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
  // Besides, the overview (the first page) reads four lists and the tunables once.
  const overview = OVERVIEW_READS.map((path) => `/_usir/admin/v1/${path}`);
  check(
    "from hs2 the page asks for the session, the overview's reads and one assertion, which lasts the whole run",
    own.every(
      (r) =>
        r.path.endsWith("/session") ||
        r.path === ASSERTION ||
        (r.method === "GET" && overview.includes(r.path)),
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
  await other.page.waitForLoadState("networkidle");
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
