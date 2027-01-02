// SPDX-License-Identifier: AGPL-3.0-only
// The website in a real browser (AC: 官网的跳转页不加载第三方资源，页面里的脚本不把井号后面的内容发出去，
// 由自动化测试检查页面发出的请求; 第三方登录的回调页只在浏览器本地取出身份令牌并交还给 App; R10-09:
// 使用规则、封号理由和申诉途径的页面可以打开、中英文齐全; AC14 in part: 注销入口的页面本身，在开发环境里
// 走完四种方式的是 delete-account.mjs).
//
//   cd web/site && npm ci && npm run build
//   cd tests/e2e/wp10/browser && npm ci && npx playwright install chromium
//   node site.mjs
//
// Serves web/site/dist with web/site/tools/serve.ts (the rules a production server must
// follow too) on a free local port; needs no dev environment. Opens every page and
// checks that the only request a page makes is the page itself (and, on /oidc, the
// hand-back to the app: usir://oidc, or on Android a link that names the app's package),
// that every text page is there in both languages with the
// same sections, linked from every page with the account deletion page, that the
// deletion page takes Google's or Apple's answer out of the address bar and sends the
// identity token only to the server's API, in the body (the API answered by a stand-in
// in the browser), that no request carries what was after "#", that nothing
// breaks the pages' content security policy, sets a cookie or fills web storage, that
// no page can be framed, and that /u and /c read all 65 web vectors of
// contracts/testvectors/links/links.json the way the core library does, copy the link,
// and say what to do inside WeChat and where no app opens, and that a computer, and no
// phone, gets a QR code of the link of a community and of the download page.
// USIR_SITE_DIST names another build to check; USIR_E2E_CHROMIUM a Chromium to use
// instead of Playwright's own. Prints PASS or FAIL per check and ALL PASS at the end;
// exits 1 on any failure.

import { existsSync, readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { chromium, devices } from "playwright";
import { APP_ID, OFFICIAL_SERVER_NAME, WEBSITE_DOMAIN } from "../../../../web/shared/constants.ts";
import { OPENS_WITHIN_MS } from "../../../../web/site/src/landing.ts";
import { LANDING } from "../../../../web/site/src/strings.ts";
import { WECHAT } from "../../../../web/site/test/agents.ts";
import { readCode, squaresOf } from "../../../../web/site/test/qr-reader.ts";
import { renderPage, SOURCE, sitePages, TEXT_PAGES } from "../../../../web/site/tools/pages.ts";
import { createSiteServer } from "../../../../web/site/tools/serve.ts";

const ROOT = fileURLToPath(new URL("../../../../", import.meta.url));
const DIST = process.env.USIR_SITE_DIST ?? `${ROOT}web/site/dist`;
const VECTORS = JSON.parse(readFileSync(`${ROOT}contracts/testvectors/links/links.json`, "utf8"));
const WEB = VECTORS.parse.filter((v) => v.web === true);

const USER = "@k7i74pbfe7w2cfamlxltam6cp77nysjkf:hs1.usir.test";
const KEY = "yoiJflzW2eVz8uMK4Bkpaqqq5utoWxHd-68UGU8sKkY";
// A key identity's user link ends with its current key (contracts/formats/links.md).
const CURRENT = "3OQ1MKwmbXiEN7d9C8Zezapw6KcH-W4g1UZQ_QcdmSc";
const USER_LINK = `${USER}/${KEY}/${CURRENT}`;
const SPACE = "!t7QH-LvpYdY6kr-pfP1VIL21NUAbREtZSq-WM3eiiFY";
// Test values in the shape of a real answer, not real credentials.
const STATE = "oF5mE4tiJ9Ni8fSJwZq1Hk2bW3cXu7yRvL0sTgAeDpQ";
const TOKEN = "eyJhbGciOiJSUzI1NiJ9.eyJzdWIiOiJ0ZXN0In0.dGVzdC1zaWduYXR1cmU";
const ANSWER = `state=${STATE}&id_token=${TOKEN}&authuser=0`;
const SECRETS = [USER, KEY, CURRENT, SPACE.slice(1), STATE, TOKEN];
// What the deletion page gets back from Google or Apple, in the same shape.
const REAUTH_ID = "EHaRVVhQM477fnq4d5PZIkidD_0fzoQ0v-mDa0Y-YqA";
const ID_TOKEN = "eyJhbGciOiJSUzI1NiJ9.eyJzdWIiOiJkZWxldGUifQ.ZGVsZXRlLXNpZ25hdHVyZQ";
const LONG_ID = `@u7piaemik4wvnvybm:${"longname".repeat(7)}.usir.test`;
/** The official server of the default build (web/site/tools/config.ts). */
const API = `https://${OFFICIAL_SERVER_NAME}`;

const results = [];
function check(name, ok) {
  results.push(ok);
  console.log(`${ok ? "PASS" : "FAIL"} ${name}`);
}

/** What the page's QR code says to a phone that is held in front of it, null without one. */
async function scan(page) {
  const code = page.locator(".code svg");
  if (!(await code.isVisible())) {
    return null;
  }
  const path = await code.locator("path").getAttribute("d");
  return readCode(squaresOf(path, await code.getAttribute("viewBox")));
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
    ["/help", "帮助和联系 · U社"],
    ["/en/help", "Help and contact · U社"],
    ["/announcements", "公告 · U社"],
    ["/en/announcements", "Announcements · U社"],
    ["/rules", "使用规则 · U社"],
    ["/en/rules", "Rules of use · U社"],
    ["/privacy", "隐私说明 · U社"],
    ["/en/privacy", "Privacy policy · U社"],
    ["/appeals", "封号的理由和申诉 · U社"],
    ["/en/appeals", "Suspensions and appeals · U社"],
    ["/child-safety", "儿童安全标准 · U社"],
    ["/en/child-safety", "Child safety standards · U社"],
    ["/self-host", "自建 U社 服务器 · U社"],
    ["/en/self-host", "Run your own U社 server · U社"],
    ["/delete-account", "注销账号 · U社"],
    ["/en/delete-account", "Delete your account · U社"],
    [`/u#${USER_LINK}`, "U社 联系人链接"],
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

  // The text pages: linked from every ordinary page, in both languages with the same
  // sections, each a click away from the other; a draft says so and stays out of search.
  for (const prefix of ["", "/en"]) {
    const own = [...TEXT_PAGES.map((name) => `${prefix}/${name}`), `${prefix}/delete-account`];
    const expected = [...own, SOURCE];
    const linked = [];
    for (const from of [`${prefix}/`, `${prefix}/download`, ...own]) {
      await visit(from);
      const hrefs = await page.$$eval("footer a", (links) =>
        links.map((a) => a.getAttribute("href")),
      );
      linked.push(JSON.stringify(hrefs) === JSON.stringify(expected));
    }
    check(
      `every page under ${prefix || "/"} links to all text pages and the deletion page in its language, and to the source code`,
      linked.every(Boolean),
    );
  }
  const sections = () =>
    page.evaluate(() =>
      [...document.querySelectorAll("main [id]")].map((e) => `${e.tagName} ${e.id}`),
    );
  for (const name of TEXT_PAGES) {
    const shown = {};
    for (const [prefix, lang, other] of [
      ["", "zh-CN", "/en"],
      ["/en", "en", ""],
    ]) {
      const path = `${prefix}/${name}`;
      await visit(path);
      shown[lang] = {
        sections: await sections(),
        draft: await page.isVisible("p.draft"),
        noindex: (await page.locator('meta[name="robots"][content="noindex"]').count()) === 1,
        html: await page.getAttribute("html", "lang"),
      };
      await Promise.all([
        page.waitForURL(`${BASE}${other}/${name}`),
        page.click("header a[hreflang]"),
      ]);
      check(
        `${path}: its language link opens the same page in the other language`,
        (await page.getAttribute("html", "lang")) !== lang,
      );
    }
    check(
      `/${name}: Chinese and English have the same sections`,
      shown["zh-CN"].html === "zh-CN" &&
        shown.en.html === "en" &&
        JSON.stringify(shown["zh-CN"].sections) === JSON.stringify(shown.en.sections),
    );
    check(
      `/${name}: a draft in both or neither, and a draft is kept out of search engines`,
      shown["zh-CN"].draft === shown.en.draft &&
        shown["zh-CN"].noindex === shown["zh-CN"].draft &&
        shown.en.noindex === shown.en.draft,
    );
  }

  // /u and /c.
  await visit(`/u#${USER_LINK}`);
  check("/u: shows the account of a user link", (await page.textContent("#subject")) === USER);
  check("/u on a computer: no QR code of an account", (await scan(page)) === null);
  check(
    "/u: offers to open the same link in the app",
    (await page.getAttribute("#open", "href")) === `usir://u#${USER_LINK}`,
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
  check(
    "/c on a computer: the link as a QR code for the phone",
    (await scan(page)) === `https://${WEBSITE_DOMAIN}/c#hs1.usir.test/${SPACE}`,
  );
  // The download page once there is an app to get, which the default build says nothing of.
  const offered = sitePages({
    serverName: OFFICIAL_SERVER_NAME,
    api: API,
    downloads: { appStore: "https://apps.apple.com/app/id6451234567" },
  }).find(({ path }) => path === "/download");
  const css = readFileSync(`${ROOT}web/site/src/styles.css`, "utf8");
  const body = renderPage(offered, { css, icon: "", scripts: {} });
  const openDownload = async (tab) => {
    const address = `${BASE}/download`;
    await tab.route(address, (r) => r.fulfill({ contentType: "text/html; charset=utf-8", body }));
    await tab.goto(address);
    await tab.unroute(address);
  };
  await openDownload(page);
  check(
    "/download on a computer: its own address as a QR code for the phone",
    (await scan(page)) === `https://${WEBSITE_DOMAIN}/download`,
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
  await en.goto(`${BASE}/u#${USER_LINK}`);
  check(
    "/u: speaks English to an English browser",
    (await en.title()) === "U社 contact link" &&
      (await en.getAttribute("#download", "href")) === "/en/download",
  );
  await english.close();

  // /u and /c on a phone without the app, and inside WeChat, going by what its browser
  // says. Both copy the link: with the clipboard, or the old way where pages have none.
  const phones = [
    { name: "on a phone", device: devices["Pixel 7"] },
    { name: "inside WeChat", device: { ...devices["Pixel 7"], userAgent: WECHAT.userAgent } },
  ];
  for (const { name, device } of phones) {
    const handset = await browser.newContext({
      ...device,
      locale: "zh-CN",
      permissions: ["clipboard-read", "clipboard-write"],
    });
    const tab = await handset.newPage();
    const broken = [];
    tab.on("pageerror", (e) => broken.push(e.message));
    await tab.addInitScript(() =>
      document.addEventListener("securitypolicyviolation", (e) => {
        throw new Error(e.violatedDirective);
      }),
    );
    const words = LANDING.zh;
    await tab.goto(`${BASE}/c?from=chat#hs1.usir.test/${SPACE}`);
    const inWechat = device.userAgent === WECHAT.userAgent;
    if (inWechat) {
      check(
        `/c ${name}: says how to get to the browser, and has no button that does nothing`,
        (await tab.isVisible("#first")) &&
          (await tab.textContent("#first")) === words.first.wechat &&
          (await tab.isHidden("#open")),
      );
      await tab.evaluate(() => Object.defineProperty(navigator, "clipboard", { value: null }));
    } else {
      check(
        `/c ${name}: offers the app first`,
        (await tab.isHidden("#first")) && (await tab.isVisible("#open")),
      );
    }
    check(`/c ${name}: no QR code`, (await scan(tab)) === null);
    await tab.click("#copy");
    await tab.getByText(words.copied, { exact: true }).waitFor();
    const other = await handset.newPage();
    await other.goto(`${BASE}/help`);
    check(
      `/c ${name}: copies the link, without what a chat put into its query`,
      (await other.evaluate(() => navigator.clipboard.readText())) ===
        `https://${WEBSITE_DOMAIN}/c#hs1.usir.test/${SPACE}`,
    );
    if (!inWechat) {
      // Last: Chromium on a computer asks about the link, over the page, and waits.
      await tab.click("#open");
      await tab.waitForTimeout(OPENS_WITHIN_MS + 300);
      check(
        `/c ${name}: says what to do when no app opens`,
        (await tab.textContent("#note")) === words.stuck,
      );
    }
    check(`/c ${name}: breaks no part of its policy and throws nothing`, broken.length === 0);
    await openDownload(other);
    check(
      `/download ${name}: no QR code of the page that is there already`,
      (await other.isVisible("#iphone")) && (await scan(other)) === null,
    );
    await handset.close();
  }

  // /oidc.
  const { response: callback, made } = await visit(`/oidc#${ANSWER}`, { handsBack: true });
  const sent = callback.headers();
  check(
    "/oidc: its headers keep no copy of it, and let it connect to nothing, send no form and not be framed",
    sent["cache-control"] === "no-store" &&
      ["default-src 'none'", "form-action 'none'", "frame-ancestors 'none'"].every((d) =>
        (sent["content-security-policy"] ?? "").split("; ").includes(d),
      ),
  );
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

  const phone = await browser.newContext({ ...devices["Pixel 7"], locale: "zh-CN" });
  const onPhone = await phone.newPage();
  const fromPhone = [];
  onPhone.on("request", (r) => {
    fromPhone.push(r.url());
    everything.push({ url: r.url(), body: r.postData() ?? "" });
  });
  await onPhone.goto(`${BASE}/oidc#${ANSWER}`, { waitUntil: "commit" });
  await onPhone.waitForFunction(() => document.readyState === "complete");
  check(
    "/oidc on Android: hands all of the answer to the app by its package name, and to no other",
    (await onPhone.getAttribute("#open", "href")) ===
      `intent://oidc#Intent;scheme=usir;package=${APP_ID};S.fragment=${encodeURIComponent(ANSWER)};end` &&
      fromPhone.length === 2 &&
      fromPhone[0] === `${BASE}/oidc` &&
      fromPhone[1] === "intent://oidc",
  );
  check(
    "/oidc on Android: the answer is gone from the address bar",
    onPhone.url() === `${BASE}/oidc`,
  );
  await phone.close();

  // The deletion page, with the server's API answered here: Google's or Apple's answer
  // leaves the address bar, and the token goes to the API alone, in the body.
  const toApi = [];
  await page.route(`${API}/**`, async (route) => {
    toApi.push({ url: route.request().url(), body: route.request().postData() ?? "" });
    await route.fulfill({
      status: 401,
      contentType: "application/json",
      headers: { "Access-Control-Allow-Origin": "*" },
      body: JSON.stringify({ errcode: "USIR_AUTH_OIDC_NONCE_MISMATCH" }),
    });
  });
  const deletion = await visit(`/delete-account#state=${REAUTH_ID}&id_token=${ID_TOKEN}`);
  await page.waitForSelector("#problem", { state: "visible" });
  check(
    "/delete-account: Google's or Apple's answer is gone from the address bar",
    page.url() === `${BASE}/delete-account`,
  );
  check(
    "/delete-account: the identity token went to the API only, in the body of reauth/verify",
    deletion.made.length === 2 &&
      toApi.length === 1 &&
      toApi[0].url === `${API}/_usir/client/v1/auth/reauth/verify` &&
      JSON.parse(toApi[0].body).id_token === ID_TOKEN &&
      requests.every((r) => !r.url.includes(ID_TOKEN)) &&
      requests.filter((r) => r.body.includes(ID_TOKEN)).length === 1,
  );
  check(
    "/delete-account: says the verification did not pass, and offers the methods again",
    (await page.textContent("#problem")) === "Google 或 Apple 的验证没有通过，请重新验证。" &&
      (await page.isVisible("#choose")),
  );
  check(
    "/delete-account: nothing breaks its content security policy",
    await quiet("/delete-account"),
  );
  await page.click("#method-key");
  check(
    "/delete-account: a key identity gets the way to delete in the app, and nowhere to type",
    (await page.isVisible("#key")) &&
      (await page.$$eval("input", (all) => all.filter((f) => f.offsetParent !== null).length)) ===
        0 &&
      toApi.length === 1,
  );
  await page.unroute(`${API}/**`);

  // To the end, on a small phone and with a long account ID.
  const small = await browser.newContext({
    locale: "zh-CN",
    viewport: { width: 320, height: 640 },
  });
  const onSmall = await small.newPage();
  await onSmall.route(`${API}/**`, async (route) => {
    const verified = { credential: REAUTH_ID, user_id: LONG_ID, expires_ts: Date.now() + 300_000 };
    await route.fulfill({
      contentType: "application/json",
      headers: { "Access-Control-Allow-Origin": "*", "Access-Control-Allow-Headers": "*" },
      body: JSON.stringify(route.request().url().endsWith("/verify") ? { v: 1, ...verified } : {}),
    });
  });
  await onSmall.goto(`${BASE}/delete-account#state=${REAUTH_ID}&id_token=${ID_TOKEN}`);
  const fits = () => onSmall.evaluate(() => document.documentElement.scrollWidth <= innerWidth);
  await onSmall.waitForSelector("#confirm-go", { state: "visible" });
  const asked = (await onSmall.textContent("#account")) === LONG_ID && (await fits());
  await onSmall.click("#confirm-go");
  await onSmall.waitForSelector("#done", { state: "visible" });
  check(
    "/delete-account: names a long account ID before and after, and still fits a small phone",
    asked && (await onSmall.textContent("#done-text")).includes(LONG_ID) && (await fits()),
  );
  await small.close();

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
  await framer.setContent(`<iframe src="${BASE}/u#${USER_LINK}"></iframe>`);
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
