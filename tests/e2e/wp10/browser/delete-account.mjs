// SPDX-License-Identifier: AGPL-3.0-only
// The website's account deletion page in a real browser, against hs1 of the dev
// environment (AC14: 注销入口对四种常规方式可用，注销的过程不产生新的设备。密钥身份的账号在网页上只看到回到 App
// 的指引，页面不提供输入助记词的地方).
//
//   tools/dev/env.sh up
//   cd web/site && npm ci
//   cd tests/e2e/wp10/browser && npm ci && npx playwright install chromium
//   node delete-account.mjs
//
// Builds the website for hs1 into a temporary directory (web/site/tools/config.ts: hs1's
// client API, and the stand-ins' sign-in pages of server/deploy/dev/fakes with the dev
// environment's web client IDs) and serves it on a free local port with
// web/site/tools/serve.ts. Registers five accounts of this run on hs1 the way the app
// does: by email (Mailpit), by phone (the SMS stand-in, a number set aside for fiction),
// with Google and with Apple (the stand-ins), and one more by email that owns a
// community. Then, in the page only: the email account asks for a code too soon after
// its registration and is told how long to wait; each of the four is verified again
// and deleted, and the owner is refused until the community is dissolved, with the
// same verification. For each one the account the page names is the one registered,
// the account still has exactly its one device when the page has verified it, and
// afterwards its token no longer works and the back end shows it deactivated. The key
// identity gets only the way to delete in the app, and the page has nowhere to type a
// recovery phrase.
// Across the run: the browser talks only to the site, to hs1's four auth endpoints and
// to the stand-ins' sign-in pages; no address, code, token or credential is in any URL;
// the site never sees what comes after "#"; the page breaks no part of its content
// security policy, sets no cookie and fills no web storage.
// Sends four email codes and two SMS from this machine's address (hs1 sends ten an hour
// of each). About 90 seconds, most of it the minute hs1 asks between two codes to one
// address. Never prints addresses, numbers, codes, tokens, links or cookies.
// USIR_E2E_CHROMIUM names a Chromium to use instead of Playwright's own. Prints PASS or
// FAIL per check and ALL PASS at the end; exits 1 on any failure.

import { execFileSync } from "node:child_process";
import { createHash, randomBytes, randomInt } from "node:crypto";
import { mkdtempSync, rmSync } from "node:fs";
import { get } from "node:http";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright";
import { createSiteServer } from "../../../../web/site/tools/serve.ts";

const ROOT = fileURLToPath(new URL("../../../../", import.meta.url));
const HS1 = "http://127.0.0.1:8008";
const SERVER_NAME = "hs1.usir.test";
const FAKES = "http://127.0.0.1:8090";
const MAILPIT = "http://127.0.0.1:8025";
const AUTH = "/_usir/client/v1/auth";
const ADMIN = "/_usir/admin/v1";
const COOKIE = "usir_admin_session";
/** server/deploy/dev/synapse/common.yaml: the system components' and the web clients' IDs. */
const CLIENT_IDS = {
  google: ["dev-android.apps.googleusercontent.com", "dev-web.apps.googleusercontent.com"],
  apple: ["org.usir.dev", "org.usir.dev.web"],
};
/** Australian mobile numbers set aside for fiction (ACMA); hs1 checks them like real ones. */
const FICTION = [
  "+61491570006",
  "+61491570156",
  "+61491570157",
  "+61491570158",
  "+61491570159",
  "+61491570110",
  "+61491570313",
  "+61491570737",
  "+61491571266",
  "+61491571491",
  "+61491571804",
  "+61491572549",
  "+61491572665",
  "+61491572983",
  "+61491573770",
  "+61491573087",
  "+61491574118",
  "+61491574632",
  "+61491575254",
  "+61491575789",
];
const WAIT_MS = 20_000;
/** hs1 sends one code a minute to one address or number. */
const RESEND_MS = 61_000;

const results = [];
function check(name, ok) {
  results.push(Boolean(ok));
  console.log(`${ok ? "PASS" : "FAIL"} ${name}`);
}

const q = encodeURIComponent;
const stamp = randomBytes(4).toString("hex");
/** Everything of this run that must never be in a URL. */
const secrets = new Set();
const keep = (value) => {
  secrets.add(value);
  return value;
};
const b64url = (bytes) => Buffer.from(bytes).toString("base64url");
const sleep = (ms) => new Promise((done) => setTimeout(done, ms));

/** A call to hs1, the stand-ins or Mailpit; answers are never printed. */
async function call(method, url, { body, token, cookie } = {}) {
  const headers = { Accept: "application/json" };
  if (body !== undefined) headers["Content-Type"] = "application/json";
  if (token) headers.Authorization = `Bearer ${token}`;
  if (cookie) headers.Cookie = `${COOKIE}=${cookie}`;
  const answer = await fetch(url, {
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

/** A solved challenge for `method`, by the stand-ins' helper. */
async function solved(method) {
  const puzzle = need(
    "challenge",
    await call("POST", `${HS1}${AUTH}/challenge`, { body: { v: 1, method } }),
  );
  const answer = need("solve", await call("POST", `${FAKES}/_fake/pow`, { body: puzzle.params }));
  return { challenge_id: puzzle.challenge_id, solution: answer.solution };
}

/** Polls until `find` gives something, for codes on their way. */
async function arrive(what, find) {
  const until = Date.now() + WAIT_MS;
  while (Date.now() < until) {
    const found = await find();
    if (found !== null) return found;
    await sleep(300);
  }
  throw new Error(`no ${what} within ${WAIT_MS / 1000} s`);
}

function codeOf(text) {
  const codes = new Set(text.match(/\b[0-9]{6}\b/g) ?? []);
  if (codes.size !== 1) throw new Error(`a message with ${codes.size} different codes`);
  return keep([...codes][0]);
}

/** The newest email to `address` after `since`, and it is deleted from Mailpit. */
async function emailCode(address, since) {
  return arrive("email", async () => {
    const found = need(
      "mailpit search",
      await call("GET", `${MAILPIT}/api/v1/search?query=${q(`to:"${address}"`)}`),
    );
    const fresh = (found.messages ?? []).filter((m) => Date.parse(m.Created) >= since - 1000);
    if (fresh.length === 0) return null;
    const message = need(
      "mailpit message",
      await call("GET", `${MAILPIT}/api/v1/message/${fresh[0].ID}`),
    );
    await call("DELETE", `${MAILPIT}/api/v1/messages`, { body: { IDs: [fresh[0].ID] } });
    return codeOf(message.Text ?? "");
  });
}

/** The newest SMS to `number` after `since`. */
async function smsCode(number, since) {
  return arrive("SMS", async () => {
    const found = need("sms list", await call("GET", `${FAKES}/_fake/sms?to=${q(number)}`));
    const fresh = (found.messages ?? []).filter((m) => m.received_ts >= since - 1000);
    return fresh.length === 0 ? null : codeOf(fresh[fresh.length - 1].text);
  });
}

/** m.login.token with the granted device: the account's token, ID and devices. */
async function session(result) {
  const login = need(
    "token login",
    await call("POST", `${HS1}/_matrix/client/v3/login`, {
      body: { type: "m.login.token", token: result.login_token, device_id: result.device_id },
    }),
  );
  return { userId: login.user_id, token: keep(login.access_token), deviceId: login.device_id };
}

async function registerByCode(kind, address) {
  const since = Date.now();
  const started = need(
    `${kind} start`,
    await call("POST", `${HS1}${AUTH}/${kind}/start`, {
      body: { v: 1, address, challenge: await solved(kind) },
    }),
  );
  const code = kind === "email" ? await emailCode(address, since) : await smsCode(address, since);
  const result = need(
    `${kind} verify`,
    await call("POST", `${HS1}${AUTH}/${kind}/verify`, {
      body: { v: 1, session_id: started.session_id, code },
    }),
  );
  return { ...(await session(result)), newAccount: result.new_account, sentAt: since };
}

/** C7: base64url(SHA-256(label ‖ the 32 bytes ‖ server name)). */
function nonce(label, b64, serverName) {
  const hash = createHash("sha256");
  hash.update(label);
  hash.update(Buffer.from(b64, "base64url"));
  hash.update(serverName, "utf8");
  return hash.digest("base64url");
}

async function registerWith(provider, sub) {
  const issued = need(
    "server nonce",
    await call("POST", `${HS1}${AUTH}/oidc/nonce`, { body: { v: 1, provider } }),
  );
  const token = need(
    "stand-in token",
    await call("POST", `${FAKES}/_fake/oidc/${provider}/id_token`, {
      body: {
        sub,
        aud: CLIENT_IDS[provider][0],
        nonce: nonce("usir:oidc-nonce:v1", issued.server_nonce, SERVER_NAME),
        email: keep(`e2e-wp10-${stamp}-${provider}@usir.test`),
      },
    }),
  ).id_token;
  keep(token);
  const result = need(
    `${provider} login`,
    await call("POST", `${HS1}${AUTH}/oidc/${provider}`, {
      body: {
        v: 1,
        id_token: token,
        server_nonce: issued.server_nonce,
        challenge: await solved(provider),
      },
    }),
  );
  return { ...(await session(result)), newAccount: result.new_account };
}

async function devices(account) {
  const answer = await call("GET", `${HS1}/_matrix/client/v3/devices`, { token: account.token });
  return answer.status === 200 ? answer.json.devices.map((d) => d.device_id).sort() : [];
}

/**
 * Where the stand-in's sign-in page sends the browser. A connection of its own: the
 * stand-in answers in HTTP/1.0 and the connection is not used again.
 */
function redirectOf(url) {
  return new Promise((done, fail) => {
    get(url, { agent: false }, (answer) => {
      answer.resume();
      if (answer.statusCode !== 302 || answer.headers.location === undefined) {
        fail(
          new Error(
            `set-up step failed: the stand-in's sign-in page answered ${answer.statusCode}`,
          ),
        );
      } else {
        done(answer.headers.location);
      }
    }).on("error", fail);
  });
}

/** A one-time login link for hs1's back end, then its session cookie; kept in memory. */
async function adminCookie() {
  const out = execFileSync(`${ROOT}tools/dev/env.sh`, ["admin", "hs1", "link", "--name", "e2e"], {
    cwd: ROOT,
    encoding: "utf8",
    stdio: ["ignore", "pipe", "ignore"],
  });
  const link = out.match(/https?:\/\/\S+#link=(\S+)/);
  if (!link) throw new Error("set-up step failed: no admin login link from hs1");
  const answer = await fetch(`${HS1}${ADMIN}/session`, {
    method: "POST",
    headers: { "Content-Type": "application/json", Accept: "application/json" },
    body: JSON.stringify({ v: 1, link_token: link[1] }),
  });
  for (const cookie of answer.headers.getSetCookie()) {
    const pair = cookie.split(";", 1)[0];
    if (pair.slice(0, pair.indexOf("=")).trim() === COOKIE) {
      return pair.slice(pair.indexOf("=") + 1);
    }
  }
  throw new Error("set-up step failed: no admin session");
}

// -- the website, built for hs1 ------------------------------------------------------------

const dist = mkdtempSync(join(tmpdir(), "usir-site-hs1-"));
execFileSync(process.execPath, [`${ROOT}web/site/tools/build.ts`, dist], {
  cwd: `${ROOT}web/site`,
  stdio: ["ignore", "ignore", "inherit"],
  env: {
    ...process.env,
    USIR_SITE_SERVER_NAME: SERVER_NAME,
    USIR_SITE_API: HS1,
    USIR_SITE_GOOGLE_CLIENT_ID: CLIENT_IDS.google[1],
    USIR_SITE_GOOGLE_AUTHORIZE: `${FAKES}/oidc/google/authorize`,
    USIR_SITE_APPLE_CLIENT_ID: CLIENT_IDS.apple[1],
    USIR_SITE_APPLE_AUTHORIZE: `${FAKES}/oidc/apple/authorize`,
  },
});
const seenBySite = [];
const server = createSiteServer(dist);
server.on("request", (request) => seenBySite.push(request.url ?? ""));
await new Promise((done) => server.listen(0, "127.0.0.1", done));
const BASE = `http://127.0.0.1:${server.address().port}`;

const browser = await chromium.launch(
  process.env.USIR_E2E_CHROMIUM ? { executablePath: process.env.USIR_E2E_CHROMIUM } : {},
);
try {
  const info = need("server info", await call("GET", `${HS1}/_usir/client/v1/server_info`));
  for (const method of ["email", "phone", "google", "apple"]) {
    if (!info.registration.login_methods.includes(method)) {
      throw new Error(`set-up step failed: hs1 does not offer ${method}`);
    }
  }

  // The accounts of this run.
  const email = keep(`e2e-wp10-${stamp}-delete@usir.test`);
  const ownerEmail = keep(`e2e-wp10-${stamp}-owner@usir.test`);
  // A number an earlier run left with an account is passed over for another one.
  let phone = "";
  let byPhone = null;
  for (let i = 0; i < 3 && byPhone?.newAccount !== true; i += 1) {
    phone = keep(FICTION[randomInt(FICTION.length)]);
    byPhone = await registerByCode("phone", phone);
  }
  const subs = { google: keep(`e2e-wp10-${stamp}-google`), apple: keep(`e2e-wp10-${stamp}-apple`) };
  const accounts = {
    email: await registerByCode("email", email),
    phone: byPhone,
    google: await registerWith("google", subs.google),
    apple: await registerWith("apple", subs.apple),
    owner: await registerByCode("email", ownerEmail),
  };
  for (const [what, account] of Object.entries(accounts)) {
    if (!account.newAccount) {
      throw new Error(`set-up step failed: the ${what} account of this run is not new`);
    }
  }
  const community = need(
    "community",
    await call("POST", `${HS1}/_usir/client/v1/communities`, {
      token: accounts.owner.token,
      body: { v: 1, name: "注销检查", join_mode: "open" },
    }),
  );
  const before = {};
  for (const [what, account] of Object.entries(accounts)) {
    before[what] = await devices(account);
  }
  check(
    "each account of the run has the one device it logged in with",
    Object.entries(accounts).every(
      ([what, a]) => JSON.stringify(before[what]) === JSON.stringify([a.deviceId]),
    ),
  );
  const cookie = await adminCookie();
  const state = async (account) =>
    (await call("GET", `${HS1}${ADMIN}/accounts/${q(account.userId)}`, { cookie })).json.account
      ?.state;

  const context = await browser.newContext({ locale: "zh-CN" });
  await context.addInitScript(() => {
    window.__csp = [];
    document.addEventListener("securitypolicyviolation", (e) =>
      window.__csp.push(e.violatedDirective),
    );
  });
  const page = await context.newPage();
  const requests = [];
  page.on("request", (r) =>
    requests.push({ url: r.url(), method: r.method(), body: r.postData() ?? "" }),
  );
  // The credentials the page gets, to look for in what it sends.
  page.on("response", async (r) => {
    if (r.url() === `${HS1}${AUTH}/reauth/verify` && r.ok()) {
      keep((await r.json()).credential);
    }
  });
  const errors = [];
  page.on("pageerror", (e) => errors.push(e.message));
  // The stand-ins sign in whoever login_hint names; the page never sends one.
  const asked = [];
  await context.route(
    /^http:\/\/127\.0\.0\.1:8090\/oidc\/(google|apple)\/authorize\?/,
    async (route) => {
      const url = new URL(route.request().url());
      asked.push(new URL(url));
      const provider = url.pathname.split("/")[2];
      url.searchParams.set("login_hint", subs[provider]);
      const location = await redirectOf(url);
      const back = new URLSearchParams(new URL(location).hash.slice(1));
      for (const name of ["id_token", "code"]) {
        if (back.has(name)) keep(back.get(name));
      }
      await route.fulfill({ status: 302, headers: { Location: location } });
    },
  );

  const visible = (selector) => page.isVisible(selector);
  const shown = (selector) =>
    page.waitForSelector(selector, { state: "visible", timeout: WAIT_MS });
  const problem = async () =>
    (await visible("#problem")) ? await page.textContent("#problem") : "";
  async function open() {
    await page.goto(`${BASE}/delete-account`);
    await shown("#choose");
  }
  async function sendCode(method, address) {
    await page.click(`#method-${method}`);
    await page.fill(method === "email" ? "#email-address" : "#phone-number", address);
    const since = Date.now();
    await page.click(`#${method}-send`);
    await page.waitForFunction(
      () => !document.querySelector("#code").hidden || !document.querySelector("#problem").hidden,
      null,
      { timeout: WAIT_MS },
    );
    return since;
  }
  async function verifyCode(code) {
    await page.fill("#code-input", code);
    await page.click("#code-verify");
    await shown("#confirm");
  }
  /** Deletes the account the page has verified; true when it says so. */
  async function confirm() {
    await page.click("#confirm-go");
    await page.waitForFunction(
      () => !document.querySelector("#done").hidden || !document.querySelector("#problem").hidden,
      null,
      { timeout: WAIT_MS },
    );
    return visible("#done");
  }
  async function deleted(what, account) {
    const whoami = await call("GET", `${HS1}/_matrix/client/v3/account/whoami`, {
      token: account.token,
    });
    check(
      `${what}: afterwards its token no longer works and the back end shows it deactivated`,
      whoami.status === 401 && (await state(account)) === "deactivated",
    );
  }
  async function verifiedWithoutDevice(what, account) {
    check(
      `${what}: the page names the account registered`,
      (await page.textContent("#account")) === account.userId,
    );
    check(
      `${what}: once verified, the account still has only its own device`,
      JSON.stringify(await devices(account)) === JSON.stringify(before[what]),
    );
  }

  // A key identity: only the way to delete in the app.
  await open();
  const sent = requests.length;
  await page.click("#method-key");
  await shown("#key");
  const fields = await page.$$eval("input, textarea, select, [contenteditable]", (all) =>
    all.map((f) => f.id),
  );
  check(
    "key identity: only the way to delete in the app, and nowhere to type a recovery phrase",
    (await page.textContent("#key")).includes("只能在 App 里注销") &&
      JSON.stringify(fields) === JSON.stringify(["email-address", "phone-number", "code-input"]) &&
      (await page.$$eval("input", (all) => all.filter((f) => f.offsetParent !== null).length)) ===
        0 &&
      requests.length === sent,
  );

  // Google and Apple: there and back, then confirmed.
  for (const provider of ["google", "apple"]) {
    await open();
    await page.click(`#method-${provider}`);
    await page.click(`#${provider}-go`);
    await shown("#confirm");
    const url = asked.at(-1);
    const params = Object.fromEntries(url.searchParams);
    check(
      `${provider}: the page asked for an identity token after # for this verification`,
      params.client_id === CLIENT_IDS[provider][1] &&
        params.redirect_uri === `${BASE}/delete-account` &&
        params.nonce === nonce("usir:oidc-reauth:v1", params.state, SERVER_NAME) &&
        params.response_type === (provider === "google" ? "id_token" : "code id_token"),
    );
    check(
      `${provider}: the answer is gone from the address bar`,
      page.url() === `${BASE}/delete-account`,
    );
    await verifiedWithoutDevice(provider, accounts[provider]);
    check(`${provider}: confirmed, the page says the account is deleted`, await confirm());
    await deleted(provider, accounts[provider]);
  }

  // Email: too soon after the registration's code, then a minute later.
  await open();
  await sendCode("email", email);
  check(
    "email: asking again within the minute, the page says how long to wait",
    /^发送验证码的次数太多了，请 [0-9]+ 秒后再试。$/.test(await problem()),
  );
  await sleep(Math.max(0, accounts.email.sentAt + RESEND_MS - Date.now()));
  let since = await sendCode("email", email);
  check("email: the page sent a code", await visible("#code"));
  await verifyCode(await emailCode(email, since));
  await verifiedWithoutDevice("email", accounts.email);
  check("email: confirmed, the page says the account is deleted", await confirm());
  await deleted("email", accounts.email);

  // A community owner: refused, then the same verification once the community is gone.
  await sleep(Math.max(0, accounts.owner.sentAt + RESEND_MS - Date.now()));
  await open();
  since = await sendCode("email", ownerEmail);
  await verifyCode(await emailCode(ownerEmail, since));
  await verifiedWithoutDevice("owner", accounts.owner);
  check(
    "owner: refused while the account owns a community, which the page says, and the account stays",
    !(await confirm()) &&
      (await problem()).includes("名下还有 1 个社群") &&
      (await visible("#confirm")) &&
      (await state(accounts.owner)) === "active",
  );
  need(
    "dissolve",
    await call(
      "PUT",
      `${HS1}/_matrix/client/v3/rooms/${q(community.space_id)}/state/org.usir.community.dissolved/`,
      { token: accounts.owner.token, body: { v: 1, dissolved_ts: Date.now() } },
    ),
  );
  let done = false;
  for (let i = 0; i < 10 && !done; i += 1) {
    await sleep(1000);
    done = await confirm();
  }
  check("owner: once the community is dissolved, the same verification deletes it", done);
  await deleted("owner", accounts.owner);

  // Phone.
  await sleep(Math.max(0, accounts.phone.sentAt + RESEND_MS - Date.now()));
  await open();
  since = await sendCode("phone", phone);
  check("phone: the page sent a code", await visible("#code"));
  await verifyCode(await smsCode(phone, since));
  await verifiedWithoutDevice("phone", accounts.phone);
  check("phone: confirmed, the page says the account is deleted", await confirm());
  await deleted("phone", accounts.phone);

  // Across all of the above.
  const origins = new Set(requests.map((r) => new URL(r.url).origin));
  const api = requests.filter((r) => r.url.startsWith(HS1));
  check(
    "the browser talked only to the site, hs1 and the stand-ins' sign-in pages",
    [...origins].every((o) => o === BASE || o === HS1 || o === FAKES) &&
      requests
        .filter((r) => r.url.startsWith(FAKES))
        .every((r) => /^\/oidc\/(google|apple)\/authorize$/.test(new URL(r.url).pathname)),
  );
  check(
    "to hs1, only POSTs to challenge, reauth/start, reauth/verify and deactivate",
    api.length > 0 &&
      api.every(
        (r) =>
          r.method === "POST" &&
          /^\/_usir\/client\/v1\/auth\/(challenge|reauth\/start|reauth\/verify|deactivate)$/.test(
            new URL(r.url).pathname,
          ),
      ),
  );
  check(
    "no address, number, code, token or credential in any URL",
    secrets.size > 10 && requests.every((r) => [...secrets].every((s) => !r.url.includes(s))),
  );
  check(
    "the site saw only its pages, never what came after #",
    seenBySite.length > 0 &&
      seenBySite.every((path) => path === "/delete-account" || path === "/en/delete-account"),
  );
  const violated = await page.evaluate(() => window.__csp);
  check(
    "nothing broke the page's content security policy, and the page threw nothing",
    violated.length === 0 && errors.length === 0,
  );
  check("no cookie was set", (await context.cookies()).length === 0);
  check(
    "nothing is kept in web storage",
    (await page.evaluate(() => localStorage.length + sessionStorage.length)) === 0,
  );
  await context.close();
} finally {
  await browser.close();
  server.close();
  rmSync(dist, { recursive: true, force: true });
}

const failed = results.filter((ok) => !ok).length;
console.log(failed === 0 ? "ALL PASS" : `${failed} FAILED`);
process.exitCode = failed === 0 ? 0 : 1;
