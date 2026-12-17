// SPDX-License-Identifier: AGPL-3.0-only
// The website in a real browser (AC: 官网的跳转页不加载第三方资源，页面里的脚本不把井号后面的内容发出去，
// 由自动化测试检查页面发出的请求; 第三方登录的回调页只在浏览器本地取出身份令牌并交还给 App).
//
//   cd web/site && npm ci && npm run build
//   cd tests/e2e/wp10/browser && npm ci && npx playwright install chromium
//   node site.mjs
//
// Serves web/site/dist with web/site/tools/serve.ts (the rules a production server must
// follow too) on a free local port; needs no dev environment. Opens every page and
// checks that the only request a page makes is the page itself (and, on /oidc, the
// hand-back to usir://oidc), that no request carries what was after "#", that nothing
// breaks the pages' content security policy, sets a cookie or fills web storage, that
// no page can be framed, and that /u and /c read all 46 web vectors of
// contracts/testvectors/links/links.json the way the core library does. USIR_SITE_DIST
// names another build to check; USIR_E2E_CHROMIUM a Chromium to use instead of
// Playwright's own. Prints PASS or FAIL per check and ALL PASS at the end; exits 1 on
// any failure.

import { existsSync, readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright";
import { createSiteServer } from "../../../../web/site/tools/serve.ts";

const ROOT = fileURLToPath(new URL("../../../../", import.meta.url));
const DIST = process.env.USIR_SITE_DIST ?? `${ROOT}web/site/dist`;
const VECTORS = JSON.parse(readFileSync(`${ROOT}contracts/testvectors/links/links.json`, "utf8"));
const WEB = VECTORS.parse.filter((v) => v.web === true);

const USER = "@k7i74pbfe7w2cfamlxltam6cp77nysjkf:hs1.usir.test";
const KEY = "yoiJflzW2eVz8uMK4Bkpaqqq5utoWxHd-68UGU8sKkY";
const SPACE = "!t7QH-LvpYdY6kr-pfP1VIL21NUAbREtZSq-WM3eiiFY";
// Test values in the shape of a real answer, not real credentials.
const STATE = "oF5mE4tiJ9Ni8fSJwZq1Hk2bW3cXu7yRvL0sTgAeDpQ";
const TOKEN = "eyJhbGciOiJSUzI1NiJ9.eyJzdWIiOiJ0ZXN0In0.dGVzdC1zaWduYXR1cmU";
const ANSWER = `state=${STATE}&id_token=${TOKEN}&authuser=0`;
const SECRETS = [USER, KEY, SPACE.slice(1), STATE, TOKEN];

const results = [];
function check(name, ok) {
  results.push(ok);
  console.log(`${ok ? "PASS" : "FAIL"} ${name}`);
}

if (!existsSync(`${DIST}/u.html`)) {
  console.error(`no build at ${DIST}: run npm run build in web/site first`);
  process.exit(1);
}

const server = createSiteServer(DIST);
await new Promise((done) => server.listen(0, "127.0.0.1", done));
const BASE = `http://127.0.0.1:${server.address().port}`;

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
  // The requests of the current visit, and of the whole run.
  const requests = [];
  const everything = [];
  page.on("request", (r) => {
    const request = { url: r.url(), body: r.postData() ?? "" };
    requests.push(request);
    everything.push(request);
  });
  const errors = [];
  page.on("pageerror", (e) => errors.push(e.message));

  /**
   * Opens an address afresh (from a blank page, so that a change after "#" alone is a
   * new load too) and returns the requests it made and the page's answer.
   */
  async function visit(address, { handsBack = false } = {}) {
    await page.goto("about:blank");
    requests.length = 0;
    errors.length = 0;
    // The hand-back to usir:// never finishes loading in a browser without the app.
    const response = await page.goto(`${BASE}${address}`, {
      waitUntil: handsBack ? "commit" : "load",
    });
    await page.waitForFunction(() => document.readyState === "complete");
    return { response, made: requests.map((r) => r.url) };
  }

  /** Whether the page broke no part of its content security policy and threw nothing. */
  async function quiet(address) {
    const violated = await page.evaluate(() => window.__csp);
    if (violated.length === 0 && errors.length === 0) {
      return true;
    }
    console.log(`  on ${address}: ${[...violated, ...errors].join("; ")}`);
    return false;
  }

  // Every page: one request, its own headers, no cookie, nothing stored.
  const pages = [
    ["/", "U社"],
    ["/en/", "U社"],
    ["/download", "下载 U社"],
    ["/en/download", "Get U社"],
    [`/u#${USER}/${KEY}`, "U社 联系人链接"],
    [`/c#hs1.usir.test/${SPACE}`, "U社 社群链接"],
    ["/u#nothing", "链接不完整"],
  ];
  for (const [address, title] of pages) {
    const { response, made } = await visit(address);
    const path = address.split("#")[0];
    check(
      `${path}: the only request is the page itself`,
      made.length === 1 && made[0] === `${BASE}${path}`,
    );
    check(`${path}: shows "${title}"`, (await page.title()) === title);
    const csp = response.headers()["content-security-policy"] ?? "";
    check(`${path}: cannot be framed`, csp.includes("frame-ancestors 'none'"));
    check(`${path}: sends no referrer`, response.headers()["referrer-policy"] === "no-referrer");
    check(`${path}: nothing breaks its content security policy`, await quiet(address));
  }

  // /u and /c.
  await visit(`/u#${USER}/${KEY}`);
  check("/u: shows the account of a user link", (await page.textContent("#subject")) === USER);
  check(
    "/u: offers to open the same link in the app",
    (await page.getAttribute("#open", "href")) === `usir://u#${USER}/${KEY}`,
  );
  await page.evaluate(() => {
    location.hash = "#nothing";
  });
  await page.waitForFunction(() => document.body.dataset.result === "malformed");
  check(
    "/u: reads the link again when only the part after # changes",
    await page.isHidden("#open"),
  );
  await visit(`/c#hs1.usir.test/${SPACE}`);
  check(
    "/c: shows the server of a community link",
    (await page.textContent("#subject")) === "hs1.usir.test",
  );

  let agree = 0;
  for (const v of WEB) {
    const address = new URL(v.link);
    await visit(`${address.pathname}${address.search}${address.hash}`);
    const result = await page.getAttribute("body", "data-result");
    const shown = v.fields?.user_id ?? v.fields?.server_name ?? "";
    if (result === v.result && (await page.textContent("#subject")) === shown) {
      agree += 1;
    } else {
      console.log(`  ${v.id}: ${result}, expected ${v.result}`);
    }
  }
  check(`/u and /c read all ${WEB.length} web vectors like the core library`, agree === WEB.length);

  const english = await browser.newContext({ locale: "en-US" });
  const en = await english.newPage();
  await en.goto(`${BASE}/u#${USER}/${KEY}`);
  check(
    "/u: speaks English to an English browser",
    (await en.title()) === "U社 contact link" &&
      (await en.getAttribute("#download", "href")) === "/en/download",
  );
  await english.close();

  // /oidc.
  const { made } = await visit(`/oidc#${ANSWER}`, { handsBack: true });
  check("/oidc: the answer is gone from the address bar", page.url() === `${BASE}/oidc`);
  check(
    "/oidc: the only requests are the page and the hand-back to the app",
    made.length === 2 && made[0] === `${BASE}/oidc` && made[1] === "usir://oidc",
  );
  check(
    "/oidc: the button hands all of the answer back",
    (await page.getAttribute("#open", "href")) === `usir://oidc#${ANSWER}`,
  );
  check(
    "/oidc: the answer is not in the page's text",
    !(await page.textContent("body")).includes(TOKEN),
  );
  check("/oidc: nothing breaks its content security policy", await quiet("/oidc"));
  await visit("/oidc");
  check("/oidc without an answer: says there is none", (await page.title()) === "没有登录结果");

  // Across all of the above.
  check(
    "no request ever carried what was after #",
    everything.length > WEB.length &&
      everything.every((r) => SECRETS.every((s) => !r.url.includes(s) && !r.body.includes(s))),
  );
  check("no page set a cookie", (await context.cookies()).length === 0);
  check(
    "nothing is kept in web storage",
    (await page.evaluate(() => localStorage.length + sessionStorage.length)) === 0,
  );

  // Framing, from a page on another origin.
  const framer = await context.newPage();
  await framer.setContent(`<iframe src="${BASE}/u#${USER}/${KEY}"></iframe>`);
  await framer.waitForTimeout(1000);
  const frame = framer.frames().find((f) => f !== framer.mainFrame());
  const framed = frame
    ? await frame.evaluate(() => document.body?.dataset.result ?? null).catch(() => null)
    : null;
  check("another site cannot show /u in a frame", framed === null);
  await framer.close();

  // How the files are served.
  for (const [path, status] of [
    ["/u/", 404],
    ["/u.html", 404],
    ["/nothing", 404],
  ]) {
    const response = await page.request.get(`${BASE}${path}`, { maxRedirects: 0 });
    check(`${path} is not found, without a redirect`, response.status() === status);
  }
} finally {
  await browser.close();
  server.close();
}

const failed = results.filter((ok) => !ok).length;
console.log(failed === 0 ? "ALL PASS" : `${failed} FAILED`);
process.exitCode = failed === 0 ? 0 : 1;
