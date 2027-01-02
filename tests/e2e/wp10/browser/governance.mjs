// SPDX-License-Identifier: AGPL-3.0-only
// The governance pages of the backend in a real browser, against hs1 of the dev
// environment (AC12: banning, closing, quarantining and blocking each work once through
// the backend; R10-05, R10-06, R10-07, R03-15).
//
//   tools/dev/env.sh up
//   cd tests/e2e/wp10/browser && npm ci && npx playwright install chromium
//   node governance.mjs
//
// Two new accounts on hs1 for this run (the dev login): one is suspended, restored and
// then deactivated, the other owns a community that is closed, given back and closed again,
// and uploads a file that is quarantined, released and deleted. A third one, registered by email
// (accounts.mjs), has a login passphrase, which the operator removes as for an owner
// who forgot it, and posts three files in the community, which its owner reports: two
// encrypted pictures, and a web page that says it is a picture. It then deletes the
// message with the second picture, and the picture goes with it. The operator signs in
// with a one-time link and works only in the pages; beside them the accounts' own calls
// show what each step did: the suspended account's message is refused, its owner's app
// hears why, and the restored one's goes through, the deactivated account's token no longer
// works, the third account has no passphrase any more, the closed community's owner hears
// why, also once the operator corrects it, and can write in it only once it is given back,
// the quarantined file is not served, the released
// one is and the deleted one is gone. The page decrypts
// the reported picture and shows it, also once it is quarantined; the deleted one too, as
// hs1 kept it with the report, until the operator deletes it as well; the web page it only
// saves, under a name that nothing opens. The report has the name of who sent the files, and
// their picture, which comes when the operator asks. From it the operator goes to the account
// that sent the files, to its reports, to the community and its owner, and with the
// browser's back button to the same report; no ID gets into the address or the browser's
// history. The resolved report is found again by the number
// that its reporter was given. The owner then reports the community for harm to minors: the
// first page counts such reports by themselves, and leads to them alone. A domain made up
// for this run is blocked and
// unblocked, and a space made up for it blocked ahead of time and unblocked, so no real
// server is affected. The community is listed before it is closed: the page shows that the
// directory took it, and no longer shows it once the directory knows that it is closed. The
// first page names it as long as it can be given back; at the end its owner dissolves it. The
// appeal period lasts a week at least, so before the deactivation the run ends it in hs1's
// database. The page of the governance log then shows what the operator did.
// Checks that the page talks only to hs1's admin API, without tokens (but for what the
// overview asks the directory, which does not answer hs1's backend), keeps nothing in web
// storage, never violates its content security policy, and that hs1's log has none of the
// operator's notes. Never prints tokens, links or cookies. USIR_E2E_CHROMIUM names a
// Chromium to use instead of Playwright's own. Prints PASS or FAIL per check and ALL PASS at
// the end; exits 1 on any failure.

import { createCipheriv, createHash, randomBytes } from "node:crypto";
import { readFileSync } from "node:fs";
import { chromium } from "playwright";
import { registrar } from "./accounts.mjs";
import { idle, recordRequests } from "./requests.mjs";
import { asksDirectory, devServer, newLink, openLink, saysStopped } from "./server.mjs";

const server = devServer("hs1");
const HS1 = server.origin;
const ADMIN = "/_usir/admin/v1";
const COOKIE = "usir_admin_session";
const GUARD = "/_usir/client/v1/auth/login_guard";
const WAIT_MS = 15_000;
/** A red picture of 3x2 pixels: a browser that decodes it knows its size. */
const PNG = Buffer.from(
  "89504e470d0a1a0a0000000d494844520000000300000002080200000012" +
    "16f14d000000104944415478da6338212707410c70160041000619d444ee190000000049454e44ae426082",
  "hex",
);
/** What a sender could pass off as a picture; it must never run in the operator's page. */
const PAGE = Buffer.from("<!DOCTYPE html><script>window.top.__ran = true</script>");

const results = [];
function check(name, ok) {
  results.push(Boolean(ok));
  console.log(`${ok ? "PASS" : "FAIL"} ${name}`);
}

const q = encodeURIComponent;

/** Letters only: a word no log, account or entry has before this run. */
function uniqueWord() {
  return `zq${[...randomBytes(10)].map((b) => String.fromCharCode(97 + (b % 26))).join("")}`;
}

/**
 * A call to hs1; the answer's body is never printed, it can hold tokens. ``raw`` is the type
 * of a body that is a file.
 */
async function call(method, path, { body, token, cookie, raw } = {}) {
  const headers = { Accept: "application/json" };
  if (body !== undefined) headers["Content-Type"] = raw ?? "application/json";
  if (token) headers.Authorization = `Bearer ${token}`;
  if (cookie) headers.Cookie = `${COOKIE}=${cookie}`;
  const answer = await fetch(HS1 + path, {
    method,
    headers,
    body: raw ? body : body === undefined ? undefined : JSON.stringify(body),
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

/** A new account of this run through the dev login: its token and ID. */
async function account(localpart) {
  const issued = need(
    "dev login",
    await call("POST", "/_usir/client/v1/auth/dev/login", { body: { v: 1, localpart } }),
  );
  const session = need(
    "token login",
    await call("POST", "/_matrix/client/v3/login", {
      body: { type: "m.login.token", token: issued.login_token },
    }),
  );
  return { token: session.access_token, userId: session.user_id };
}

/** An admin session of hs1 beside the pages, which puts back what the run blocked. */
async function adminCookie() {
  const token = newLink(server).split("#link=")[1];
  const answer = await fetch(`${HS1}${ADMIN}/session`, {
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

let sent = 0;
function message(user, room, content = { msgtype: "m.text", body: "governance check" }) {
  sent += 1;
  const id = `t${Date.now()}.${sent}`;
  return call("PUT", `/_matrix/client/v3/rooms/${q(room)}/send/m.room.message/${id}`, {
    body: content,
    token: user.token,
  });
}

/** Uploads a file, to an address reserved for it if there is one; its address. */
async function upload(user, file, type, reserved) {
  const [method, address] =
    reserved === undefined ? ["POST", ""] : ["PUT", reserved.replace("mxc://", "/")];
  const answer = await call(method, `/_matrix/media/v3/upload${address}`, {
    body: file,
    raw: type,
    token: user.token,
  });
  const { content_uri: uri } = need("upload", answer);
  return reserved ?? uri;
}

/**
 * ``file`` as an app uploads it in an encrypted chat, to an address reserved for it if there
 * is one; returns the `file` of its message.
 */
async function uploadEncrypted(user, file, reserved) {
  const key = randomBytes(32);
  const iv = Buffer.concat([randomBytes(8), Buffer.alloc(8)]);
  const cipher = createCipheriv("aes-256-ctr", key, iv);
  const stored = Buffer.concat([cipher.update(file), cipher.final()]);
  const unpadded = (bytes) => bytes.toString("base64").replace(/=+$/, "");
  return {
    v: "v2",
    url: await upload(user, stored, "application/octet-stream", reserved),
    key: {
      kty: "oct",
      alg: "A256CTR",
      ext: true,
      k: key.toString("base64url"),
      key_ops: ["encrypt", "decrypt"],
    },
    iv: unpadded(iv),
    hashes: { sha256: unpadded(createHash("sha256").update(stored).digest()) },
  };
}

/** Posts what ``contentOf`` makes of a file declared for the channel, which goes with it. */
async function postDeclared(user, { space, channel, size }, contentOf) {
  const { token } = user;
  const post = async (path, body) =>
    need(path, await call("POST", path, { body: { v: 1, ...body }, token }));
  const { content_uri: uri } = await post("/_matrix/media/v1/create", {});
  const { claim_id } = await post("/_usir/client/v1/media/declare", {
    mxc_uri: uri,
    kind: "community",
    community: { space_id: space },
    channel_key: "general",
    size,
  });
  const { event_id } = need("post a file", await message(user, channel, await contentOf(uri)));
  await post("/_usir/client/v1/media/confirm", { claim_id, room_id: channel, event_id });
  return { uri, event_id };
}

/** The status of an account's download, or "other bytes" when they are not the picture's. */
async function download(user, mxc) {
  const [from, mediaId] = mxc.slice("mxc://".length).split("/");
  const answer = await fetch(`${HS1}/_matrix/client/v1/media/download/${from}/${mediaId}`, {
    headers: { Authorization: `Bearer ${user.token}` },
  });
  const bytes = Buffer.from(await answer.arrayBuffer());
  return answer.status === 200 && !bytes.equals(PNG) ? "other bytes" : answer.status;
}

/** Whether a room is among the rooms a user has joined, or the status of the call. */
async function joined(user, room) {
  const answer = await call("GET", "/_matrix/client/v3/joined_rooms", { token: user.token });
  if (answer.status !== 200) {
    return `http ${answer.status}`;
  }
  return answer.json.joined_rooms.includes(room) ? "joined" : "not joined";
}

/** What ``probe`` last gave: ``want``, by default anything but nothing, or it took too long. */
async function eventually(probe, want, tries = 60) {
  let seen;
  for (let i = 0; i < tries; i += 1) {
    seen = await probe();
    if (want === undefined ? seen : seen === want) break;
    await new Promise((done) => setTimeout(done, 500));
  }
  return seen;
}

async function open(page, name) {
  await page.locator("nav").getByRole("link", { name, exact: true }).click();
  await page.locator("main h2", { hasText: name }).waitFor({ timeout: WAIT_MS });
}

/** No notice on the page (role=alert) once it has read what it reads. */
async function quiet(page) {
  await idle(page);
  return (await page.locator("main [role=alert]").count()) === 0;
}

const since = new Date().toISOString();
const run = uniqueWord();
const notes = {
  suspend: uniqueWord(),
  tell: uniqueWord(),
  guard: uniqueWord(),
  evidence: uniqueWord(),
  resolution: uniqueWord(),
  quarantine: uniqueWord(),
  close: uniqueWord(),
  tellOwner: uniqueWord(),
  block: uniqueWord(),
};
const domain = `*.${uniqueWord()}.example`;
const aheadSpace = `!${uniqueWord()}${"x".repeat(20)}`;

const cookie = await adminCookie();

const banned = await account(`gova${run}`);
const owner = await account(`govb${run}`);
const forgetful = await registrar().registerByCode("email", `e2e-wp10-${run}@usir.test`);
/** Whether the account has a login passphrase, or the status of the call. */
const guarded = async () => {
  const answer = await call("GET", GUARD, { token: forgetful.token });
  return answer.status === 200 ? answer.json.enabled : `http ${answer.status}`;
};
need(
  "login passphrase",
  await call("PUT", GUARD, { body: { v: 1, passphrase: uniqueWord() }, token: forgetful.token }),
);
const room = need(
  "create a room",
  await call("POST", "/_matrix/client/v3/createRoom", {
    body: { preset: "private_chat" },
    token: banned.token,
  }),
).room_id;
need("first message", await message(banned, room));
const space = need(
  "create a community",
  await call("POST", "/_usir/client/v1/communities", {
    body: { v: 1, name: "治理后台检查", join_mode: "open" },
    token: owner.token,
  }),
).space_id;
const mxc = await upload(owner, PNG, "image/png");

// The files that forgetful posts in the community, and the owner's report of them.
const channel = await eventually(async () => {
  const path = `/_matrix/client/v3/rooms/${q(space)}/state/org.usir.community.status`;
  return (await call("GET", path, { token: owner.token })).json.channels?.general;
});
need("join", await call("POST", `/_matrix/client/v3/join/${q(space)}`, { token: forgetful.token }));
await eventually(async () => (await joined(forgetful, channel)) === "joined");
// It goes by a name there, with a picture.
const nickname = `小红 ${run}`;
const portrait = await upload(forgetful, PNG, "image/png");
need(
  "take a name in the channel",
  await call(
    "PUT",
    `/_matrix/client/v3/rooms/${q(channel)}/state/m.room.member/${q(forgetful.userId)}`,
    {
      body: {
        membership: "join",
        displayname: nickname,
        avatar_url: portrait,
      },
      token: forgetful.token,
    },
  ),
);
const encrypted = await uploadEncrypted(forgetful, PNG);
const disguised = await upload(forgetful, PAGE, "image/png");
const image = { msgtype: "m.image", body: "dot.png", info: { mimetype: "image/png" } };
const events = [];
for (const content of [
  { ...image, file: encrypted },
  { ...image, body: "cat.png", url: disguised },
]) {
  events.push(need("post a file", await message(forgetful, channel, content)).event_id);
}
const withdrawn = await postDeclared(
  forgetful,
  { space, channel, size: PNG.length },
  async (uri) => ({ ...image, file: await uploadEncrypted(forgetful, PNG, uri) }),
);
events.push(withdrawn.event_id);
const target = {
  kind: "community",
  community: { server_name: "hs1.usir.test", space_id: space },
};
const reportFor = (reason, evidence) =>
  call("POST", "/_usir/client/v1/reports", {
    body: { v: 1, target, reason, evidence },
    token: owner.token,
  });
const cited = [{ type: "room", room_id: channel, event_ids: events }];
const receipt = need("report", await reportFor("harassment", cited));
const wasServed = await download(owner, withdrawn.uri);
need(
  "delete a message",
  await call(
    "PUT",
    `/_matrix/client/v3/rooms/${q(channel)}/redact/${q(withdrawn.event_id)}/r${Date.now()}`,
    { body: {}, token: forgetful.token },
  ),
);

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
    // The browser reports every answer of 400 and up as an error. hs1 answers 404 for the
    // space made up for this run, which it does not know.
    const expected =
      saysStopped(m) ||
      (m.text().includes("a status of 404") &&
        m.location().url === `${HS1}${ADMIN}/communities/${q(aheadSpace)}`);
    if (m.type() === "error" && !expected) errors.push(m.text());
  });
  page.on("pageerror", (e) => errors.push(`pageerror ${e.message}`));
  const requests = recordRequests(page);
  await openLink(page, newLink(server));
  await page.getByText("e2e 已登录").waitFor({ timeout: WAIT_MS });

  // -- the account: suspended, restored, deactivated ---------------------------------
  await open(page, "账号");
  await page.locator("main form.add input").fill(banned.userId);
  await page.getByRole("button", { name: "查找", exact: true }).click();
  const found = page.locator("main .found article.entry");
  const state = (text) =>
    found.locator(".meta strong", { hasText: text }).waitFor({ timeout: WAIT_MS });
  await state("正常");
  await found.getByRole("button", { name: "暂停", exact: true }).click();
  await found.locator("select[name=reason]").selectOption("spam");
  await found.locator("textarea[name=message]").fill(`在三个社群里发广告。\n${notes.tell}`);
  await found.locator("textarea[name=note]").fill(notes.suspend);
  await found.getByRole("button", { name: "暂停", exact: true }).click();
  await state("暂停中");
  check("the operator suspends an account in the accounts page", await quiet(page));
  const standing = () =>
    call("GET", "/_usir/client/v1/account/standing", { token: banned.token }).then(
      ({ status, json }) => status === 200 && (json.suspension ?? null),
    );
  const heard = await standing();
  check(
    "its owner's app hears the reason and the operator's words, but not the note",
    heard.reason === "spam" &&
      heard.message === `在三个社群里发广告。\n${notes.tell}` &&
      heard.appeal_until_ts > Date.now() &&
      !JSON.stringify(heard).includes(notes.suspend),
  );
  let answer = await message(banned, room);
  check(
    "Synapse refuses the suspended account's message: 403 M_USER_SUSPENDED",
    answer.status === 403 && answer.json.errcode === "M_USER_SUSPENDED",
  );
  check(
    "the page offers no deactivation during the appeal period",
    await found.getByRole("button", { name: "停用", exact: true }).isDisabled(),
  );
  await found.getByRole("button", { name: "恢复", exact: true }).click();
  await state("正常");
  answer = await message(banned, room);
  check(
    "restored in the page, the account sends again, and its app hears of no suspension",
    answer.status === 200 && (await standing()) === null && (await quiet(page)),
  );

  await found.getByRole("button", { name: "暂停", exact: true }).click();
  await found.getByRole("button", { name: "暂停", exact: true }).click();
  await state("暂停中");
  server.endAppeal(banned.userId);
  await page.getByRole("button", { name: "查找", exact: true }).click();
  await found.getByRole("button", { name: "停用", exact: true }).click();
  const deactivate = found.getByRole("button", { name: "停用", exact: true });
  check("deactivating waits for the account ID typed again", await deactivate.isDisabled());
  await found.locator("input.confirm-input").fill(banned.userId);
  await deactivate.click();
  await state("已停用");
  answer = await call("GET", "/_matrix/client/v3/account/whoami", { token: banned.token });
  check(
    "deactivated in the page once the appeal period is over, its token no longer works",
    answer.status === 401 && (await quiet(page)),
  );

  // -- an account whose owner forgot the login passphrase ------------------------------
  check("the third account has a login passphrase", (await guarded()) === true);
  await page.locator("main form.add input").fill(forgetful.userId);
  await page.getByRole("button", { name: "查找", exact: true }).click();
  await found.getByText(forgetful.userId).waitFor({ timeout: WAIT_MS });
  const removeGuard = found.getByRole("button", { name: "关掉登录保护口令", exact: true });
  await removeGuard.click();
  check(
    "before removing it, the page says how to make sure who asks",
    (await found.getByText("当面或者视频确认").isVisible()) && (await guarded()) === true,
  );
  await found.locator("textarea").fill(notes.guard);
  await removeGuard.click();
  await found.getByText("已经关掉。").waitFor({ timeout: WAIT_MS });
  check(
    "removed in the accounts page, the account has none any more",
    (await guarded()) === false && (await quiet(page)),
  );

  // -- the file: quarantined, released, deleted; the community's files -----------------
  await open(page, "文件");
  // The page is one section with a section of its own for each part.
  const parts = page.locator("main > section > section");
  const [byAddress, ofCommunity] = [parts.nth(0), parts.nth(1)];
  await ofCommunity.locator("form.add input").fill(space);
  await ofCommunity.getByRole("button", { name: "列出", exact: true }).click();
  await ofCommunity.getByText("没有。").or(ofCommunity.locator("article.entry").first()).waitFor({
    timeout: WAIT_MS,
  });
  check("the files of the community on hs1 are listed", await quiet(page));
  check("the file is served before the operator acts", (await download(owner, mxc)) === 200);
  await byAddress.locator("form.add input").fill(mxc);
  await byAddress.getByRole("button", { name: "确定", exact: true }).click();
  const file = byAddress.locator("article.entry");
  await file.getByRole("button", { name: "隔离", exact: true }).click();
  await file.locator("textarea").fill(notes.quarantine);
  await file.getByRole("button", { name: "隔离", exact: true }).click();
  await file.getByText("已经隔离。").waitFor({ timeout: WAIT_MS });
  check(
    "quarantined in the files page, hs1 no longer serves the file",
    (await download(owner, mxc)) === 404,
  );
  await file.getByRole("button", { name: "解除隔离", exact: true }).click();
  await file.getByText("已经解除隔离。").waitFor({ timeout: WAIT_MS });
  check("released, hs1 serves it again", (await download(owner, mxc)) === 200);
  await file.getByRole("button", { name: "删除", exact: true }).click();
  await file.getByRole("button", { name: "确认删除", exact: true }).click();
  await file.getByText("已经删除。").waitFor({ timeout: WAIT_MS });
  check(
    "deleted after a confirmation, the file is gone",
    (await download(owner, mxc)) === 404 && (await quiet(page)),
  );

  // -- a report: the files in its messages, seen in the page and nowhere else -----------
  await open(page, "举报");
  const report = page.locator("main ul.entries article.entry", { hasText: space });
  await report.getByRole("button", { name: "查看详情", exact: true }).click();
  await report.getByRole("button", { name: "查看证据内容", exact: true }).click();
  await report.getByRole("button", { name: "查看", exact: true }).click();
  const attached = report.locator(".evidence > ol > li .attachments > ul > li");
  const [picture, notPicture, deleted] = [attached.nth(0), attached.nth(1), attached.nth(2)];
  await deleted.waitFor({ timeout: WAIT_MS });
  const looks = () => requests.filter((r) => r.path.endsWith("/view")).length;
  check(
    "the evidence names the three files in the messages, and the page fetches none by itself",
    (await attached.count()) === 3 &&
      (await picture.innerText()).includes(encrypted.url) &&
      (await notPicture.innerText()).includes(disguised) &&
      (await deleted.innerText()).includes(withdrawn.uri) &&
      (await report.locator("img").count()) === 0 &&
      looks() === 0,
  );
  const look = async (within) => {
    await within.getByRole("button", { name: "查看内容", exact: true }).click();
    await within.getByRole("button", { name: "收起", exact: true }).waitFor({ timeout: WAIT_MS });
  };
  /** Width and height of the picture shown, or why the browser shows none. */
  const shown = (within) =>
    within.locator("img").evaluate(async (img) => {
      await img.decode();
      return `${img.naturalWidth}x${img.naturalHeight}`;
    });
  /** The name and the bytes under which a file is saved. */
  const save = async (within) => {
    const [saved] = await Promise.all([
      page.waitForEvent("download", { timeout: WAIT_MS }),
      within.getByRole("link").click(),
    ]);
    return { name: saved.suggestedFilename(), bytes: readFileSync(await saved.path()) };
  };
  const nameOf = (uri, extension) => `${uri.split("/").at(-1)}.${extension}`;
  await look(picture);
  check(
    "the encrypted picture is decrypted and shown in the page",
    (await shown(picture)) === "3x2",
  );
  let saved = await save(picture);
  check(
    "it is saved as the picture it is, under the file's own ID",
    saved.name === nameOf(encrypted.url, "png") && saved.bytes.equals(PNG),
  );
  await look(notPicture);
  check(
    "the web page that says it is a picture is not shown",
    (await notPicture.getByText("不是后台认得的图片、声音或者视频").isVisible()) &&
      (await notPicture.locator("img, audio, video, iframe, object, embed").count()) === 0,
  );
  saved = await save(notPicture);
  check(
    "it is saved under a name that nothing opens, and never ran",
    saved.name === nameOf(disguised, "bin") &&
      saved.bytes.equals(PAGE) &&
      !(await page.evaluate(() => window.__ran)),
  );
  check(
    "the reported picture is served to the members until the operator acts",
    (await download(owner, encrypted.url)) === "other bytes",
  );
  await picture.getByRole("button", { name: "隔离", exact: true }).click();
  await picture.locator("textarea").fill(notes.evidence);
  await picture.getByRole("button", { name: "隔离", exact: true }).click();
  await picture.getByText("已经隔离。").waitFor({ timeout: WAIT_MS });
  await picture.getByRole("button", { name: "收起", exact: true }).click();
  const put = await picture.locator("img").count();
  await look(picture);
  check(
    "quarantined beside the message, the members no longer get it and the operator still does",
    put === 0 && (await download(owner, encrypted.url)) === 404 && (await shown(picture)) === "3x2",
  );
  const gone = await eventually(() => download(owner, withdrawn.uri), 404);
  await look(deleted);
  check(
    "a picture whose message was deleted is gone for the members, and kept for the operator",
    wasServed === "other bytes" &&
      gone === 404 &&
      (await shown(deleted)) === "3x2" &&
      (await deleted.getByText("这是收到举报时留下的那一份").isVisible()),
  );
  await deleted.getByRole("button", { name: "删除", exact: true }).click();
  await deleted.getByRole("button", { name: "确认删除", exact: true }).click();
  await deleted.getByText("已经删除。").waitFor({ timeout: WAIT_MS });
  const viewed = await call("POST", `${ADMIN}/media/${withdrawn.uri.slice("mxc://".length)}/view`, {
    body: { v: 1 },
    cookie,
  });
  check(
    "until the operator deletes it in the page",
    viewed.status === 404 && (await deleted.locator("img").count()) === 0 && (await quiet(page)),
  );

  // -- from the report to whom it is about, and back -----------------------------------
  const opened = page.locator("main article.entry", { hasText: `举报编号：${receipt.report_id}` });
  /** Clicks a button that leads to another page, and waits for that one's name. */
  const lead = async (button, name) => {
    await button.click();
    await page.locator("main h2", { hasText: name }).waitFor({ timeout: WAIT_MS });
    await idle(page);
  };
  const back = async (name) => {
    await page.goBack();
    await page.locator("main h2", { hasText: name }).waitFor({ timeout: WAIT_MS });
    await idle(page);
  };
  const line = (within, text) => within.locator("li", { hasText: text });
  const toRead = (within, text) =>
    line(within, text).getByRole("button", { name: "去看", exact: true });
  const about = await opened.innerText();
  check(
    "the report names the community and its owner, and says that there is no other on it",
    ["治理后台检查", `群主：${owner.userId}`, "关于它的举报：只有这一条"].every((text) =>
      about.includes(text),
    ),
  );
  const who = opened.locator(".people li", { hasText: forgetful.userId });
  const looked = looks();
  const isCalled = (await who.innerText()).includes(nickname);
  const closed = await who.locator("img").count();
  await who.getByRole("button", { name: "查看头像", exact: true }).click();
  await who.getByRole("button", { name: "收起", exact: true }).waitFor({ timeout: WAIT_MS });
  check(
    "who sent the files has a name there, and a picture that comes when the operator asks",
    isCalled && closed === 0 && (await shown(who)) === "3x2" && looks() === looked + 1,
  );
  await lead(opened.getByRole("button", { name: `账号 ${forgetful.userId}` }), "账号");
  const sender = await found.innerText();
  check(
    "it leads to the account that sent the files, with what became of it before",
    [forgetful.userId, "关于它的举报：1 条", "对它做过的操作：1 条"].every((text) =>
      sender.includes(text),
    ),
  );
  await lead(toRead(found, "关于它的举报"), "举报");
  const reported = page.locator("main ul.entries article.entry");
  check(
    "from there to the reports on what the account sent, which is this one",
    (await reported.count()) === 1 && (await reported.innerText()).includes(space),
  );
  await back("账号");
  await back("举报");
  await lead(opened.getByRole("button", { name: "这个社群", exact: true }), "社群");
  const community = page.locator("main > section > section").nth(0).locator("article.entry");
  await lead(community.getByRole("button", { name: "群主的账号", exact: true }), "账号");
  check(
    "and to the community, its owner, and the communities that the owner has",
    (await found.innerText()).includes(owner.userId) &&
      (await toRead(found, "治理后台检查").count()) === 1,
  );
  const kept = await page.evaluate(() => [location.href, JSON.stringify(history.state)]);
  check(
    "neither the address nor the browser's history has an ID",
    kept[0] === `${HS1}/admin/accounts` && /^\{"entry":\d+\}$/.test(kept[1]),
  );
  await back("社群");
  await back("举报");
  check(
    "the back button leads to the same report, with its evidence closed again",
    (await opened.count()) === 1 &&
      (await opened.locator(".attachments").count()) === 0 &&
      (await quiet(page)),
  );
  await opened.getByRole("button", { name: "处理完", exact: true }).click();
  await opened.getByText("已经处理（在备注里写明做了什么）").click();
  await opened.locator("textarea").fill(notes.resolution);
  await opened.getByRole("button", { name: "确定", exact: true }).click();
  await opened.locator(".resolution", { hasText: notes.resolution }).waitFor({ timeout: WAIT_MS });
  check("the report is resolved in the page, with a note", await quiet(page));
  // Its reporter asks what became of it, with the number that the app showed once.
  await page.locator("main form.add input").fill(` ${receipt.report_id} `);
  await page.getByRole("button", { name: "查找", exact: true }).click();
  await page.getByRole("button", { name: "回到列表", exact: true }).waitFor({ timeout: WAIT_MS });
  const byNumber = await page.locator("main article.entry").allInnerTexts();
  const says = [receipt.report_id, owner.userId, notes.resolution];
  check(
    "it is found by the number that its reporter was given, also once it is resolved",
    byNumber.length === 1 &&
      says.every((text) => byNumber[0].includes(text)) &&
      (await quiet(page)),
  );

  // -- a report about harm to minors, which the operator is to look at first ------------
  need("report", await reportFor("minors"));
  await open(page, "概况");
  const counted = page.locator('main li[data-count="reports_minors"]');
  await lead(counted.getByRole("link", { name: "去看", exact: true }), "举报");
  const first = await page.locator("main ul.entries article.entry h3").allInnerTexts();
  check(
    "reports about harm to minors have a count of their own, which leads to them alone",
    (await page.locator("main ul.entries article.entry", { hasText: space }).count()) === 1 &&
      first.every((title) => title === "举报社群 · 伤害未成年人") &&
      (await quiet(page)),
  );

  // -- the community: listed, closed, given back; one of nowhere blocked ahead of time --
  const listing = { v: 1, listed: true, category: "other", tags: ["检查"], lang: "zh-Hans" };
  need(
    "list the community",
    await call("PUT", `/_matrix/client/v3/rooms/${q(space)}/state/org.usir.community.listing`, {
      body: listing,
      token: owner.token,
    }),
  );
  await open(page, "社群");
  const directory = page.locator("main section.listed");
  await directory.locator("select").selectOption("all");
  const entries = directory.locator("article.entry");
  /** What the page says of the community in the directory, read again; "" when it is not there. */
  const inDirectory = async () => {
    const answered = page.waitForResponse((r) => r.url().endsWith("/listed_communities"));
    await directory.getByRole("button", { name: "刷新", exact: true }).click();
    await answered;
    await directory.locator(".state").waitFor({ state: "detached", timeout: WAIT_MS });
    const more = directory.getByRole("button", { name: "再读一页", exact: true });
    while (await more.isVisible()) {
      await more.click();
      await idle(page);
    }
    const entry = entries.filter({ hasText: space });
    return (await entry.count()) === 0 ? "" : await entry.innerText();
  };
  const taken = await eventually(async () => {
    const text = await inDirectory();
    return text.includes("目录收下了") && text;
  });
  check(
    "a listed community is shown with its name and that the directory took it",
    taken && taken.includes("治理后台检查") && (await quiet(page)),
  );
  const pick = async (spaceId) => {
    await page.locator("main form.add input").fill(spaceId);
    await page.getByRole("button", { name: "确定", exact: true }).click();
  };
  const panel = page.locator("main > section > section").nth(0).locator("article.entry");
  /** What hs1 answers the community's owner to a message, once it is ``want``. */
  const ownerWrites = (want) =>
    eventually(async () => (await message(owner, channel)).status, want);
  check(
    "the owner can write in the community before it is closed",
    (await ownerWrites(200)) === 200,
  );
  await pick(space);
  const close = panel.getByRole("button", { name: "关闭社群", exact: true });
  await close.waitFor({ timeout: WAIT_MS });
  const known = await panel.innerText();
  check(
    "picked by its ID, the page says which community it is, and offers to close it alone",
    ["治理后台检查", "建在本服务器上", `群主：${owner.userId}`].every((text) =>
      known.includes(text),
    ) && (await panel.getByRole("button", { name: "屏蔽", exact: true }).count()) === 0,
  );
  await close.click();
  check("closing waits for the space ID typed again", await close.isDisabled());
  await panel.locator("input.confirm-input").fill(space);
  await panel.locator("select[name=reason]").selectOption("spam");
  await panel.locator("textarea[name=message]").fill(`全是广告。\n${notes.tellOwner}`);
  await panel.locator("textarea[name=note]").fill(notes.close);
  await close.click();
  await panel.getByText("已经关闭").waitFor({ timeout: WAIT_MS });
  await panel.locator(".flag", { hasText: "正在关闭" }).waitFor({ timeout: WAIT_MS });
  // hs1 freezes it: its members stay, and none of them can write.
  let answered = await ownerWrites(403);
  check(
    `closed in the communities page, its owner stays in it and cannot write (http ${answered})`,
    answered === 403 && (await joined(owner, space)) === "joined",
  );
  const closing = page.locator("main section.closing article.entry", { hasText: space });
  await closing.waitFor({ timeout: WAIT_MS });
  const entry = await closing.innerText();
  check(
    "it is among those being closed, with its name, the note and when it will be dissolved",
    ["治理后台检查", `备注：${notes.close}`, "解散"].every((text) => entry.includes(text)) &&
      (await quiet(page)),
  );
  const why = () =>
    call("GET", `/_usir/client/v1/communities/${q(space)}/closure`, { token: owner.token }).then(
      ({ status, json }) => (status === 200 ? json.closure : `http ${status}`),
    );
  const said = await why();
  check(
    "its owner's app hears the reason and the operator's words, but not the note",
    said.reason === "spam" &&
      said.message === `全是广告。\n${notes.tellOwner}` &&
      said.dissolves_ts > Date.now() &&
      !JSON.stringify(said).includes(notes.close),
  );
  await closing.getByRole("button", { name: "改理由和备注", exact: true }).click();
  await closing.locator("select[name=reason]").selectOption("scam");
  await closing.getByRole("button", { name: "确定", exact: true }).click();
  await closing.getByText("告诉群主的理由：诈骗").waitFor({ timeout: WAIT_MS });
  const corrected = await why();
  check(
    "the operator corrects the reason in the list, which changes nothing else",
    corrected.reason === "scam" &&
      corrected.message === said.message &&
      corrected.dissolves_ts === said.dissolves_ts &&
      (await closing.innerText()).includes(`备注：${notes.close}`) &&
      (await quiet(page)),
  );
  check(
    "and it is off the list of the directory once that knows",
    (await eventually(async () => (await inDirectory()) === "", true)) && (await quiet(page)),
  );
  await closing.getByRole("button", { name: "撤销关闭", exact: true }).click();
  await closing.locator(".confirm").waitFor({ timeout: WAIT_MS });
  await closing.getByRole("button", { name: "撤销关闭", exact: true }).click();
  await closing.waitFor({ state: "detached", timeout: WAIT_MS });
  answered = await ownerWrites(200);
  check(
    `given back in the page after a confirmation, its owner can write again (http ${answered})`,
    answered === 200 && (await why()) === "http 404" && (await quiet(page)),
  );
  // Closed again, it is named on the first page, which every operator sees first.
  await pick(space);
  await close.click();
  await panel.locator("input.confirm-input").fill(space);
  await close.click();
  await closing.waitFor({ timeout: WAIT_MS });
  await open(page, "概况");
  const named = page.locator("main section.closing-notice li", { hasText: "治理后台检查" });
  await named.first().waitFor({ timeout: WAIT_MS });
  check("the first page names it while it is being closed", await quiet(page));
  await page.locator("main section.closing-notice a").click();
  await closing.waitFor({ timeout: WAIT_MS });
  // Its owner need not wait for the days to pass, which also cleans up.
  need(
    "dissolve the community",
    await call("PUT", `/_matrix/client/v3/rooms/${q(space)}/state/org.usir.community.dissolved`, {
      body: { v: 1, dissolved_ts: Date.now() },
      token: owner.token,
    }),
  );

  await pick(aheadSpace);
  await panel.getByText("这台服务器不认识这个社群").waitFor({ timeout: WAIT_MS });
  await panel.getByRole("button", { name: "屏蔽", exact: true }).click();
  await panel.locator("textarea").fill(notes.block);
  await panel.getByRole("button", { name: "屏蔽", exact: true }).click();
  await panel.getByText("已经屏蔽").waitFor({ timeout: WAIT_MS });
  const blockedEntry = page.locator("main ul.entries article.entry", { hasText: aheadSpace });
  await blockedEntry.waitFor({ timeout: WAIT_MS });
  let listed = need(
    "blocked communities",
    await call("GET", `${ADMIN}/blocked_communities`, { cookie }),
  );
  check(
    "a community blocked ahead of time in the page is on hs1's list",
    listed.items.some((c) => c.space_id === aheadSpace && c.server_name === undefined),
  );
  await blockedEntry.getByRole("button", { name: "解除屏蔽", exact: true }).click();
  await blockedEntry.getByRole("button", { name: "解除屏蔽", exact: true }).click();
  await blockedEntry.waitFor({ state: "detached", timeout: WAIT_MS });
  listed = need(
    "blocked communities",
    await call("GET", `${ADMIN}/blocked_communities`, { cookie }),
  );
  check(
    "and off it once unblocked after a confirmation",
    !listed.items.some((c) => c.space_id === aheadSpace) && (await quiet(page)),
  );

  // -- a domain made up for this run: blocked, noted, unblocked ------------------------
  await open(page, "屏蔽的服务器");
  const addForm = page.locator("main section form").first();
  await addForm.locator("input").fill(domain.toUpperCase());
  await addForm.locator("textarea").fill(notes.block);
  await addForm.getByRole("button", { name: "屏蔽", exact: true }).click();
  await page.locator("main section .confirm", { hasText: domain }).waitFor({ timeout: WAIT_MS });
  let servers = need("blocked servers", await call("GET", `${ADMIN}/blocked_servers`, { cookie }));
  check(
    "a domain is not blocked before the page's warning about its users is confirmed",
    !servers.items.some((s) => s.entry === domain),
  );
  await page.getByRole("button", { name: "确认屏蔽", exact: true }).click();
  const serverEntry = page.locator("main ul.entries article.entry", { hasText: domain });
  await serverEntry.waitFor({ timeout: WAIT_MS });
  servers = need("blocked servers", await call("GET", `${ADMIN}/blocked_servers`, { cookie }));
  check(
    "a domain blocked in the page, in lower case, is on hs1's list with its note",
    servers.items.some((s) => s.entry === domain && s.note === notes.block),
  );
  await serverEntry.getByRole("button", { name: "改备注", exact: true }).click();
  await serverEntry.locator("textarea").fill(`${notes.block} ${notes.suspend}`);
  await serverEntry.getByRole("button", { name: "确定", exact: true }).click();
  await serverEntry
    .getByText(`备注：${notes.block} ${notes.suspend}`)
    .waitFor({ timeout: WAIT_MS });
  await serverEntry.getByRole("button", { name: "解除屏蔽", exact: true }).click();
  await serverEntry.getByRole("button", { name: "解除屏蔽", exact: true }).click();
  await serverEntry.waitFor({ state: "detached", timeout: WAIT_MS });
  servers = need("blocked servers", await call("GET", `${ADMIN}/blocked_servers`, { cookie }));
  check(
    "its note changes in the page, and it is off the list once unblocked",
    !servers.items.some((s) => s.entry === domain) && (await quiet(page)),
  );

  // -- the governance log: what the operator did above -------------------------------
  await open(page, "治理日志");
  const logEntries = page.locator("main ul.entries article.entry");
  await logEntries.first().waitFor({ timeout: WAIT_MS });
  const newest = (await logEntries.allInnerTexts()).slice(0, 3);
  check(
    "the governance log names the last three actions, who did them and the domain, newest first",
    ["解除屏蔽服务器", "改屏蔽的服务器的备注", "屏蔽服务器"].every(
      (title, i) =>
        newest[i]?.startsWith(title) && newest[i].includes("· e2e") && newest[i].includes(domain),
    ),
  );
  await page.locator("main .filters select").selectOption("account");
  await logEntries.first().getByText("关掉账号的登录保护口令").waitFor({ timeout: WAIT_MS });
  const [removed, ...earlier] = await logEntries.allInnerTexts();
  const onAccount = earlier.filter((s) => s.includes(banned.userId));
  check(
    "filtered by accounts, it has the steps of the account, the first with its note and what " +
      "its owner was told",
    onAccount.length === 5 &&
      ["停用账号", "暂停账号", "恢复账号", "告诉账号的主人为什么暂停", "暂停账号"].every(
        (title, i) => onAccount[i].startsWith(title),
      ) &&
      onAccount[3].includes(notes.tell) &&
      onAccount[4].includes(notes.suspend) &&
      (await quiet(page)),
  );
  check(
    "and the removed login passphrase, with its account and the operator's note",
    removed.includes(forgetful.userId) && removed.includes(notes.guard),
  );

  await page.locator("main .filters select").selectOption("community");
  await logEntries.first().getByText("解除屏蔽社群").waitFor({ timeout: WAIT_MS });
  const onCommunity = (await logEntries.allInnerTexts()).filter((s) => s.includes(space));
  check(
    "filtered by communities, it has that this one was closed, what its owner was told, that it " +
      "was given back and closed again",
    onCommunity.length === 5 &&
      [
        "关闭社群",
        "撤销关闭社群",
        "告诉群主为什么关闭社群",
        "告诉群主为什么关闭社群",
        "关闭社群",
      ].every((title, i) => onCommunity[i].startsWith(title)) &&
      onCommunity[3].includes(notes.tellOwner) &&
      onCommunity[4].includes(notes.close),
  );

  await page.locator("main .filters select").selectOption("media");
  // The newest: the picture of who sent the files, which was looked at last.
  await logEntries.filter({ hasText: portrait }).first().waitFor({ timeout: WAIT_MS });
  const onFiles = await logEntries.allInnerTexts();
  /** Whether what was done to a file is this, the last thing first. */
  const didTo = (uri, ...titles) => {
    const entries = onFiles.filter((s) => s.includes(uri));
    return entries.length === titles.length && titles.every((t, i) => entries[i].startsWith(t));
  };
  check(
    "filtered by files, it has each look at the reported picture, and the quarantine between them",
    didTo(encrypted.url, "查看文件的内容", "隔离文件", "查看文件的内容") &&
      onFiles.some((s) => s.startsWith("隔离文件") && s.includes(notes.evidence)),
  );
  check(
    "and of the picture that was kept, the look and the deletion",
    didTo(withdrawn.uri, "删除文件", "查看文件的内容"),
  );
  check("and the look at the picture of who sent them", didTo(portrait, "查看文件的内容"));

  // -- what the page did not do ------------------------------------------------------
  await idle(page);
  const own = requests.filter((r) => !asksDirectory(r));
  const elsewhere = own.filter(
    (r) => r.origin !== HS1 || !(r.path.startsWith("/admin/") || r.path.startsWith(`${ADMIN}/`)),
  );
  check(
    `the page talks only to hs1's admin API (${own.length} requests)`,
    elsewhere.length === 0,
  );
  check(
    "no request carries a bearer token",
    own.every((r) => r.authorization === null),
  );
  check(
    "nothing is kept in web storage",
    (await page.evaluate(() => localStorage.length + sessionStorage.length)) === 0,
  );
  const violations = await page.evaluate(() => window.__csp);
  check(`no content security policy violations (${violations.length})`, violations.length === 0);
  check(`no errors in the console (${errors.length})`, errors.length === 0);
  const log = server.logsSince(since);
  check(
    "hs1's log has none of the operator's notes, nor what the owners were told",
    log.length > 0 && Object.values(notes).every((note) => !log.includes(note)),
  );
} finally {
  await browser.close();
  // Put back what the run changed, whatever happened.
  await call("DELETE", `${ADMIN}/blocked_servers/${q(domain)}`, { cookie });
  await call("DELETE", `${ADMIN}/blocked_communities/${q(aheadSpace)}`, { cookie });
  await call("DELETE", `${ADMIN}/session`, { cookie });
}

const ok = results.length > 0 && results.every(Boolean);
console.log(ok ? "ALL PASS" : "SOME FAILED");
process.exitCode = ok ? 0 : 1;
