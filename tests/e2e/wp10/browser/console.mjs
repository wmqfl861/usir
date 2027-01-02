// SPDX-License-Identifier: AGPL-3.0-only
// The admin console in a real browser, against hs1 of the dev environment (AC11).
//
//   tools/dev/env.sh up
//   cd tests/e2e/wp10/browser && npm ci && npx playwright install chromium
//   node console.mjs
//
// Signs in with a one-time login link that `tools/dev/env.sh admin hs1 link` issues
// for this run; neither the link nor the session cookie is ever printed. Checks that
// the link leaves the address bar and the history before anything else, that the page
// keeps no credentials (the cookie is HttpOnly, web storage stays empty, no request to hs1
// carries a token) and talks only to /_usir/admin/v1, besides asking the directory, which
// does not answer hs1's backend, what waits there; that the login lasts as long as on the
// server, whatever the computer's clock says; that a used or malformed link is refused (the
// malformed one without a request), that logging out ends the session, that the page cannot
// be framed, that a page under a sibling name cannot use the session, that the first page
// names who else is logged in and its button ends every login, with the links made before, as
// `usir-admin logout-operators` does, that the governance log has each of these logins and
// logouts, that a browser that asks for English gets English, that the content security
// policy is never violated and that it keeps a script from turning text into markup, and how
// the files are served. Whoever else is in the backend of hs1 meanwhile is logged out.
// USIR_E2E_CHROMIUM names a Chromium to use instead of Playwright's own.
// Prints PASS or FAIL per check and ALL PASS at the end; exits 1 on any failure.

import { createServer } from "node:http";
import { chromium } from "playwright";
import firstPage from "./first-page.json" with { type: "json" };
import { devServer, newLink, openLink, saysStopped, WAITING } from "./server.mjs";

const server = devServer("hs1");
const HS1 = server.origin;
const CONSOLE = `${HS1}/admin/`;
const API = "/_usir/admin/v1/";
const SESSION_COOKIE = "usir_admin_session";
const WAIT_MS = 15_000;
const belowApi = (calls) => calls.map((call) => call.replace(" ", ` ${API}`));
/** What the overview, the first page, reads each time it is shown. */
const OVERVIEW_READS = belowApi(firstPage.overview);
/** What the page asks for each time it loads, once it knows that somebody is signed in. */
const EVERY_LOAD = belowApi(firstPage.each_load);

const results = [];
function check(name, ok) {
  results.push(ok);
  console.log(`${ok ? "PASS" : "FAIL"} ${name}`);
}

/** The paths of a page's requests, whole addresses beyond hs1, never the query or fragment. */
function recordRequests(page) {
  const seen = [];
  page.on("request", (r) => {
    const { origin, pathname } = new URL(r.url());
    seen.push(`${r.method()} ${origin === HS1 ? "" : origin}${pathname}`);
  });
  return seen;
}

/**
 * The next load of the page, done when it has asked for all of EVERY_LOAD: it says who is
 * signed in before that, and going to another page then would stop what it has not sent yet.
 */
function nextLoad(page) {
  return Promise.all(
    EVERY_LOAD.map((call) =>
      page.waitForRequest((r) => call === `${r.method()} ${new URL(r.url()).pathname}`, {
        timeout: WAIT_MS,
      }),
    ),
  );
}

/**
 * Whether any request of the page carried an Authorization header (a Matrix token). The one
 * to the directory has an assertion there; directory.mjs looks at those.
 */
function watchTokens(page) {
  const carried = { any: false };
  page.on("request", (r) => {
    if (r.headers().authorization !== undefined && r.url() !== WAITING) carried.any = true;
  });
  return carried;
}

/**
 * An empty page of another origin; the browser counts every port of one host as one site.
 * It names an empty icon, or the browser asks for one while the page's requests are counted.
 */
const siblingSite = createServer((_, response) => {
  response.writeHead(200, { "Content-Type": "text/html" });
  response.end('<!doctype html><link rel="icon" href="data:,"><title>sibling</title>');
});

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
  const page = await context.newPage();
  const errors = [];
  page.on("console", (m) => {
    if (m.type() === "error" && !saysStopped(m)) errors.push(m.text());
  });
  page.on("pageerror", (e) => errors.push(`pageerror ${e.message}`));
  const requests = recordRequests(page);
  const tokens = watchTokens(page);

  // Signing in.
  const link = newLink(server);
  const signedIn = nextLoad(page);
  const main = await openLink(page, link);
  await page.getByText("e2e 已登录").waitFor({ timeout: WAIT_MS });
  check("signs in with the one-time link and shows the operator", true);
  check("the link is gone from the address bar", !page.url().includes("#"));
  await signedIn;
  await page.goBack();
  const loadedAgain = nextLoad(page);
  await page.goForward();
  await page.getByText("e2e 已登录").waitFor({ timeout: WAIT_MS });
  check("going back and forth finds no link in the history", !page.url().includes("#"));
  const csp = main.headers()["content-security-policy"] ?? "";
  check(
    "the page has its content security policy",
    csp.includes("default-src 'none'") && csp.includes("frame-ancestors 'none'"),
  );
  check(
    "the page itself is not cached",
    (main.headers()["cache-control"] ?? "").includes("no-store"),
  );
  check(
    "scripts cannot read the session cookie",
    (await page.evaluate(() => document.cookie)) === "",
  );
  const cookies = await context.cookies();
  const session = cookies.find((c) => c.name === SESSION_COOKIE);
  check(
    "the session cookie is HttpOnly, SameSite Strict, for /_usir/admin/ only",
    Boolean(session) &&
      session.httpOnly &&
      session.sameSite === "Strict" &&
      session.path === "/_usir/admin/",
  );
  check("there is no other cookie", cookies.length === 1);
  check(
    "nothing is kept in web storage",
    (await page.evaluate(() => localStorage.length + sessionStorage.length)) === 0,
  );
  await loadedAgain;
  const calls = requests.filter((r) => !r.includes(" /admin/"));
  const loads = requests.filter((r) => r === "GET /admin/").length;
  // hs1 has a directory assertion key, so each time the page loads it asks once
  // whether its backend manages the directory (going forward above loads it again), and
  // once whether a security update is missing. The first page is the overview, which reads
  // the lists above, that of the logins among them, and the tunables, and asks the
  // directory what waits there.
  const expected = [...EVERY_LOAD, ...OVERVIEW_READS, `GET ${WAITING}`];
  const besides = calls.filter((c) => !c.endsWith(`${API}session`) && !expected.includes(c));
  if (besides.length > 0) console.log(`not expected: ${besides.join(", ")}`);
  check(
    "the page calls nothing but the admin API: its session, one directory assertion and the server's version a load, the overview's reads; and the directory once for each overview",
    calls.length > 0 &&
      besides.length === 0 &&
      EVERY_LOAD.every((call) => calls.filter((c) => c === call).length === loads),
  );
  check("no request to hs1 carries a token (no Matrix access token in the browser)", !tokens.any);

  // Moving around.
  await page.getByRole("link", { name: "账号" }).click();
  await page.waitForURL("**/admin/accounts", { timeout: WAIT_MS });
  check(
    "the navigation moves to /admin/accounts",
    (await page.locator("main h2").textContent()) === "账号",
  );
  await page.reload();
  await page.getByText("e2e 已登录").waitFor({ timeout: WAIT_MS });
  check(
    "a reload keeps the session and the page",
    page.url() === `${CONSOLE}accounts` && (await page.locator("main h2").textContent()) === "账号",
  );

  // On a computer whose clock is ahead of the server's by more than a login lasts.
  const ahead = await context.newPage();
  await ahead.addInitScript(() => {
    const now = Date.now;
    Date.now = () => now() + 9 * 60 * 60 * 1000;
  });
  await ahead.goto(CONSOLE);
  await ahead.getByText("服务器的时间和这台电脑的对不上").waitFor({ timeout: WAIT_MS });
  check(
    "a computer whose clock is hours ahead stays signed in, and the first page says so",
    (await ahead.getByText("e2e 已登录").count()) === 1,
  );
  await ahead.close();

  // The same link again, in another tab: used already.
  const second = await context.newPage();
  await openLink(second, link);
  await second.getByText("这个登录链接无效").waitFor({ timeout: WAIT_MS });
  check("a link that was used is refused", !second.url().includes("#"));
  await second.close();

  // A malformed link: refused without a request to the API.
  const third = await context.newPage();
  const thirdRequests = recordRequests(third);
  await third.goto(`${CONSOLE}#link=not%20a%20token`);
  await third.getByText("这个登录链接无效").waitFor({ timeout: WAIT_MS });
  check(
    "a malformed link sends nothing to the API",
    thirdRequests.every((r) => !r.includes(API)),
  );
  check("a malformed link is taken out of the address too", !third.url().includes("#"));
  await third.close();

  // Another page cannot frame the console.
  const framing = await context.newPage();
  await framing.setContent(`<iframe src="${CONSOLE}" width="400" height="300"></iframe>`);
  await framing.waitForTimeout(1500);
  const framed = framing.frames().find((f) => f !== framing.mainFrame());
  const framedText = framed
    ? await framed.evaluate(() => document.body?.textContent ?? "").catch(() => "")
    : "";
  check(
    "another page cannot frame the console",
    !framedText.includes("请用登录链接进入") && !framedText.includes("已登录"),
  );
  await framing.close();

  // Nor can a page under a sibling name (another origin of the same site, here another port)
  // use the session: the browser sends the SameSite cookie along, so the answers must stay
  // unreadable and the server must refuse the changes.
  const sibling = await context.newPage();
  await new Promise((done) => siblingSite.listen(0, "127.0.0.1", done));
  await sibling.goto(`http://127.0.0.1:${siblingSite.address().port}/`);
  // From the browser itself: Playwright leaves the cookie out of requests like these.
  const wire = await context.newCDPSession(sibling);
  await wire.send("Network.enable");
  const cookiesSent = [];
  const answers = [];
  wire.on("Network.requestWillBeSentExtraInfo", (e) => cookiesSent.push(e.headers.Cookie ?? ""));
  wire.on("Network.responseReceivedExtraInfo", (e) => answers.push(e.statusCode));
  const read = await sibling.evaluate(
    (url) =>
      fetch(url, { credentials: "include" }).then(
        (answer) => answer.text(),
        () => "",
      ),
    `${HS1}${API}session`,
  );
  await sibling.evaluate(
    (url) =>
      fetch(url, { method: "POST", mode: "no-cors", credentials: "include", body: '{"v":1}' }),
    `${HS1}${API}directory_assertion`,
  );
  for (let i = 0; i < 50 && answers.length < 2; i++) await sibling.waitForTimeout(100);
  check(
    "a page under a sibling name cannot read the API or change anything, though the cookie goes along",
    cookiesSent.length === 2 &&
      cookiesSent.every((cookie) => cookie.includes(`${SESSION_COOKIE}=`)) &&
      answers.join() === "200,403" &&
      read === "",
  );
  await sibling.close();

  // Logging out.
  await page.getByRole("button", { name: "退出登录" }).click();
  await page.getByText("已经退出登录。").waitFor({ timeout: WAIT_MS });
  check(
    "logging out ends the session",
    (await context.cookies()).every((c) => c.name !== SESSION_COOKIE || !c.value),
  );
  await page.reload();
  await page.getByText("请用登录链接进入").waitFor({ timeout: WAIT_MS });
  check(
    "after a reload the console asks for a link again",
    !(await page.getByText("e2e 已登录").count()),
  );

  // Somebody else is in, too, in another browser, one that asks for English. The first page
  // shows it; its button ends that login as well as the operator's own, and voids a link that
  // nobody has opened yet.
  const unopened = newLink(server);
  const elsewhere = await browser.newContext({ locale: "en-GB" });
  const theirs = await elsewhere.newPage();
  await openLink(theirs, newLink(server));
  await theirs.getByText("Signed in as e2e until").waitFor({ timeout: WAIT_MS });
  check(
    "a browser that asks for English gets English",
    (await theirs.title()) === "U社 console" &&
      (await theirs.evaluate(() => document.documentElement.lang)) === "en",
  );
  await openLink(page, newLink(server));
  const logins = page.locator(".logins li");
  const own = logins.filter({ hasText: "（你现在用的）" });
  await own.waitFor({ timeout: WAIT_MS });
  check(
    "the first page names who is logged in, and which of them this one is",
    (await own.count()) === 1 &&
      (await logins.count()) >= 2 &&
      (await logins.allTextContents()).every((line) => /：.+ 登录，.+ 到期/.test(line)),
  );
  await page.getByRole("button", { name: "结束所有人的登录" }).click();
  await page.getByText("你自己的也是").waitFor({ timeout: WAIT_MS });
  await page.getByRole("button", { name: "全部结束" }).click();
  await page.getByText("所有人的后台登录都已经结束").waitFor({ timeout: WAIT_MS });
  check(
    "ending every login ends the operator's own",
    (await context.cookies()).every((c) => c.name !== SESSION_COOKIE || !c.value),
  );
  await theirs.getByRole("link", { name: "Accounts" }).click();
  await theirs.getByText("Open a sign-in link").waitFor({ timeout: WAIT_MS });
  check("and that of the other browser", !(await theirs.getByText("Signed in as e2e").count()));
  await openLink(theirs, unopened);
  await theirs.getByText("This sign-in link does not work").waitFor({ timeout: WAIT_MS });
  check("a link made before that no longer opens the console", true);
  // Then one comes in with a new link. The address differs only after the "#", so the browser
  // does not load the page again.
  await openLink(theirs, newLink(server));
  await theirs.getByText("Signed in as e2e until").waitFor({ timeout: WAIT_MS });
  check("a new one does, in the same tab", !theirs.url().includes("#"));
  await theirs.getByRole("link", { name: "Governance log" }).click();
  await theirs.getByLabel("Kind").selectOption({ label: "Sign-ins to the console" });
  // Everything since this script began, the newest first.
  const made = [
    "Signed in to the console",
    "Ended every sign-in to the console",
    "Signed in to the console",
    "Signed in to the console",
    "Signed out of the console",
    "Signed in to the console",
  ];
  const newest = async () =>
    (await theirs.locator("article.entry h3").allTextContents()).slice(0, made.length).join();
  for (let i = 0; i < 100 && (await newest()) !== made.join(); i++) {
    await theirs.waitForTimeout(100);
  }
  const log = (await theirs.locator("article.entry").allTextContents()).slice(0, made.length);
  check(
    "the governance log has who ended them all",
    (await newest()) === made.join() &&
      log.every((entry) => entry.includes(" · e2e")) &&
      /\d+ other sign-ins?/.test(log[1]),
  );
  // Each login has a number of its own, and its logout the same.
  const numbers = log.map((entry) => /Sign-in ([0-9a-f]{16})/.exec(entry)?.[1]);
  check(
    "and each login and logout, which one ended by its number",
    numbers[4] !== undefined &&
      numbers[4] === numbers[5] &&
      new Set([0, 2, 3, 5].map((at) => numbers[at])).size === 4 &&
      ![0, 2, 3, 5].some((at) => numbers[at] === undefined),
  );
  // The same from the server's command line, for when the console cannot be reached.
  const said = server.admin("logout-operators", "--name", "e2e");
  await theirs.getByRole("link", { name: "Accounts" }).click();
  await theirs.getByText("Open a sign-in link").waitFor({ timeout: WAIT_MS });
  check("usir-admin logout-operators does the same", said.includes("已经结束 1 个后台登录"));
  await elsewhere.close();

  const violations = await page.evaluate(() => window.__csp);
  check(`no content security policy violations (${violations.length})`, violations.length === 0);
  // Answers of 401 are expected: the session is asked for once it has ended.
  const unexpected = errors.filter((e) => !e.includes("401"));
  check(`no errors in the console (${unexpected.length})`, unexpected.length === 0);

  // After the two checks above, because the browser reports this one as a violation.
  const refused = await page.evaluate(() => {
    const element = document.createElement("div");
    try {
      element.innerHTML = "<b>markup</b>";
    } catch {
      return element.childNodes.length === 0;
    }
    return false;
  });
  check("the browser refuses to turn text into markup in the console", refused);

  // How the files are served.
  const asset = requests
    .map((r) => r.split(" ")[1])
    .find((p) => /^\/admin\/assets\/.+\.js$/.test(p));
  const assetAnswer = asset ? await page.request.get(`${HS1}${asset}`) : null;
  check(
    "files with a hash in their name are cached for good",
    Boolean(assetAnswer) && (assetAnswer.headers()["cache-control"] ?? "").includes("immutable"),
  );
  const missing = await page.request.get(`${CONSOLE}assets/missing.js`);
  check("a missing file under assets/ answers 404", missing.status() === 404);
  const redirect = await page.request.get(`${HS1}/admin`, { maxRedirects: 0 });
  check(
    "/admin answers 308 to /admin/",
    redirect.status() === 308 && redirect.headers().location === "/admin/",
  );
} finally {
  await browser.close();
  siblingSite.close();
}

const ok = results.length > 0 && results.every(Boolean);
console.log(ok ? "ALL PASS" : "SOME FAILED");
process.exitCode = ok ? 0 : 1;
