// SPDX-License-Identifier: AGPL-3.0-only
// Accounts on hs1 of the dev environment, registered with a code the way the app does it,
// for the browser checks that need one (delete-account.mjs, governance.mjs): by email, with
// the code read from Mailpit, or by phone, with the code read from the SMS stand-in. Prints
// nothing: no address, number, code or token, and no answer's body. hs1 sends ten codes an
// hour of each kind to one client address, and one a minute to one address or number.

export const HS1 = "http://127.0.0.1:8008";
export const FAKES = "http://127.0.0.1:8090";
export const AUTH = "/_usir/client/v1/auth";
/** The cookie of an admin session. */
export const COOKIE = "usir_admin_session";
const MAILPIT = "http://127.0.0.1:8025";
const WAIT_MS = 20_000;

const q = encodeURIComponent;
export const sleep = (ms) => new Promise((done) => setTimeout(done, ms));

/** A call to hs1, the stand-ins or Mailpit; answers are never printed. */
export async function call(method, url, { body, token, cookie } = {}) {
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

/** The answer of a step that the check cannot go on without. */
export function need(step, answer) {
  if (answer.status !== 200) {
    throw new Error(
      `set-up step failed: ${step}: http ${answer.status} ${answer.json.errcode ?? ""}`,
    );
  }
  return answer.json;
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

/**
 * Registers accounts. `keep` is given every code and token that comes up, and returns it: a
 * check that looks for them where they must not be remembers them there.
 */
export function registrar(keep = (value) => value) {
  function codeOf(text) {
    const codes = new Set(text.match(/\b[0-9]{6}\b/g) ?? []);
    if (codes.size !== 1) throw new Error(`a message with ${codes.size} different codes`);
    return keep([...codes][0]);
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

  /** m.login.token with the granted device: the account's token, ID and device. */
  async function session(result) {
    const login = need(
      "token login",
      await call("POST", `${HS1}/_matrix/client/v3/login`, {
        body: { type: "m.login.token", token: result.login_token, device_id: result.device_id },
      }),
    );
    return { userId: login.user_id, token: keep(login.access_token), deviceId: login.device_id };
  }

  /** The account of an email address or a phone number, registered or logged in to. */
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

  return { solved, emailCode, smsCode, session, registerByCode };
}
