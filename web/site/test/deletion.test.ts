// SPDX-License-Identifier: AGPL-3.0-only
// The account deletion page (src/deletion.ts) in happy-dom, with the markup the build
// writes (tools/pages.ts) and a stand-in for the server's auth API: every way through
// it, what each request carries, and what the person sees when the server refuses.

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Fetch } from "../src/auth-api.ts";
import { DeletionPage, normalizeCode, normalizeEmail, normalizePhone } from "../src/deletion.ts";
import { reauthNonce } from "../src/reauth.ts";
import { DELETION } from "../src/strings.ts";
import type { SiteConfig } from "../tools/config.ts";
import { sitePages } from "../tools/pages.ts";
import { CHROME, QQ, SAFARI, WECHAT, WEIBO, WINDOWS } from "./agents.ts";
import { type Watch, watch } from "./guard.ts";

const API = "https://chat.example.org";
const AUTH = `${API}/_usir/client/v1/auth`;
const CONFIG: SiteConfig = {
  serverName: "chat.example.org",
  api: API,
  google: { clientId: "web.apps.example", authorize: "https://accounts.example/auth" },
  apple: { clientId: "org.example.web", authorize: "https://appleid.example/auth/authorize" },
};
const NOW = 1_797_000_000_000;
const USER = "@alice:chat.example.org";
const REAUTH_ID = "EHaRVVhQM477fnq4d5PZIkidD_0fzoQ0v-mDa0Y-YqA";
const TOKEN = "eyJhbGciOiJSUzI1NiJ9.eyJzdWIiOiJ0ZXN0In0.dGVzdC1zaWduYXR1cmU";
// A number set aside for fiction (ACMA, Australia), and an address of a reserved domain.
const PHONE = "+61491570006";
const EMAIL = "alice@example.org";

const zh = DELETION.zh;

interface Call {
  path: string;
  init: RequestInit;
  body: Record<string, unknown>;
  /** What the page said it was doing meanwhile. */
  said: string;
}

/** The auth API: answers queued per path, every request kept. */
class Server {
  calls: Call[] = [];
  private readonly answers = new Map<string, (() => Response | Promise<Response>)[]>();

  answer(path: string, status: number, body: unknown): this {
    return this.answerWith(path, () => Response.json(body, { status }));
  }

  answerWith(path: string, make: () => Response | Promise<Response>): this {
    const queue = this.answers.get(path) ?? [];
    queue.push(make);
    this.answers.set(path, queue);
    return this;
  }

  paths(): string[] {
    return this.calls.map((c) => c.path);
  }

  readonly fetch: Fetch = async (url, init) => {
    expect(url.startsWith(`${AUTH}/`), url).toBe(true);
    const path = url.slice(AUTH.length + 1);
    this.calls.push({ path, init, body: JSON.parse(String(init.body)), said: text("status") });
    const next = this.answers.get(path)?.shift();
    if (next === undefined) {
      throw new Error(`no answer for ${path}`);
    }
    return next();
  };
}

const PARAMS = {
  memory_kib: 8,
  iterations: 1,
  parallelism: 1,
  hash_bytes: 32,
  salt: "AAECAwQFBgcICQoLDA0ODw",
  difficulty: 0,
};
const challenge = (id = "c1", params: Record<string, unknown> = PARAMS) => ({
  v: 1,
  challenge_id: id,
  alg: "argon2id",
  params,
  expires_ts: NOW + 600_000,
});
const started = (method: string, id = REAUTH_ID, resend = 60_000) => ({
  v: 1,
  reauth_id: id,
  method,
  expires_ts: NOW + 600_000,
  ...(method === "email" || method === "phone" ? { resend_after_ms: resend } : {}),
});
const VERIFIED = { v: 1, credential: "cred-1", expires_ts: NOW + 600_000, user_id: USER };
const error = (errcode: string, extra: Record<string, unknown> = {}) => ({
  errcode,
  error: "for debugging only",
  ...extra,
});

let seen: Watch;
let server: Server;
let replaced: string[];
let left: string[];
let now: number;
/** What happens between two tries of the search. */
let pause: () => Promise<void>;

function show(language: "zh" | "en" = "zh", config: SiteConfig = CONFIG): void {
  const page = sitePages(config).find(
    (p) => p.file === `${language === "zh" ? "" : "en/"}delete-account.html`,
  );
  if (page === undefined) {
    throw new Error("no delete-account.html");
  }
  document.documentElement.lang = page.lang;
  document.body.innerHTML = page.body.text;
  for (const name of Object.keys(document.body.dataset)) {
    delete document.body.dataset[name];
  }
  Object.assign(document.body.dataset, page.data);
}

function open(
  hash = "",
  language: "zh" | "en" = "zh",
  config: SiteConfig = CONFIG,
  device = CHROME,
) {
  show(language, config);
  const page = new DeletionPage(document, {
    place: {
      origin: "https://usir.example",
      pathname: language === "zh" ? "/delete-account" : "/en/delete-account",
      hash,
    },
    history: {
      replaceState: (_data: unknown, _unused: string, url?: string | URL | null) => {
        replaced.push(String(url));
      },
    },
    device,
    leave: (url) => left.push(url),
    fetch: server.fetch,
    now: () => now,
    pause: () => pause(),
  });
  page.start();
  return page;
}

const byId = (id: string) => document.getElementById(id) as HTMLElement;
const visible = (id: string) => !byId(id).hidden;
const text = (id: string) => byId(id).textContent ?? "";
const type = (id: string, value: string) => {
  (byId(id) as HTMLInputElement).value = value;
};

/** Waits until the page is done, and no longer says what it was doing: it does go on saying
 * that it opens Google or Apple, as the browser leaves it then. */
async function settled(page: DeletionPage): Promise<void> {
  await page.idle;
  if (left.length === 0) {
    expect(text("status")).toBe("");
  }
}

async function click(page: DeletionPage, id: string): Promise<void> {
  (byId(id) as HTMLButtonElement).click();
  await settled(page);
}

/** Enter in a field that somebody has typed in. */
async function enter(page: DeletionPage, id: string): Promise<void> {
  byId(id).dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", cancelable: true }));
  await settled(page);
}

/** The panels shown, in page order. */
const panels = () =>
  ["choose", "email", "phone", "google", "apple", "key", "code", "guard", "confirm", "done"].filter(
    (id) => document.getElementById(id) !== null && visible(id),
  );

beforeEach(() => {
  seen = watch();
  server = new Server();
  replaced = [];
  left = [];
  now = NOW;
  pause = async () => {};
});
afterEach(() => {
  expect(seen.sent).toEqual([]);
  expect(seen.logged).toEqual([]);
  vi.useRealTimers();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

async function emailToCode(page: DeletionPage): Promise<void> {
  server.answer("challenge", 200, challenge()).answer("reauth/start", 200, started("email"));
  await click(page, "method-email");
  type("email-address", ` ${EMAIL} `);
  await click(page, "email-send");
}

async function emailToConfirm(page: DeletionPage): Promise<void> {
  await emailToCode(page);
  server.answer("reauth/verify", 200, VERIFIED);
  type("code-input", "123456");
  await click(page, "code-verify");
}

describe("the page", () => {
  it("shows the methods only once its script runs, none chosen", () => {
    show();
    expect(visible("choose")).toBe(false);
    open();
    expect(panels()).toEqual(["choose"]);
    expect(visible("intro")).toBe(true);
    const methods = [...document.querySelectorAll("#choose button")].map((b) => b.id);
    expect(methods).toEqual([
      "method-email",
      "method-phone",
      "method-google",
      "method-apple",
      "method-key",
    ]);
    expect(document.querySelectorAll('[aria-pressed="true"]')).toHaveLength(0);
    expect(server.calls).toEqual([]);
    expect(replaced).toEqual([]);
  });

  it("has nowhere to enter a recovery phrase or a key file", () => {
    open();
    const fields = [...document.querySelectorAll("input, textarea, select, [contenteditable]")];
    expect(fields.map((f) => `${f.tagName.toLowerCase()} ${f.id}`)).toEqual([
      "input email-address",
      "input phone-number",
      "input code-input",
      "input guard-input",
      "input guard-show",
    ]);
    expect(document.querySelectorAll('input[type="file"], form')).toHaveLength(0);
    // The one for the login passphrase says that it is not for the other.
    expect(text("guard-note")).toContain("不是助记词");
    expect(byId("guard-input").getAttribute("aria-describedby")).toBe("guard-note");
  });

  it("gives a key identity only the way to delete in the app", () => {
    const page = open();
    page.choose("key");
    expect(panels()).toEqual(["choose", "key"]);
    expect(text("key")).toContain("只能在 App 里注销");
    expect(text("key")).toContain("不会让你输入助记词或者密钥文件");
    const shown = [...document.querySelectorAll("input")].filter(
      (f) => f.closest("[hidden]") === null,
    );
    expect(shown).toEqual([]);
    expect(byId("method-key").getAttribute("aria-pressed")).toBe("true");
    expect(server.calls).toEqual([]);
  });

  it("opens the panel of the method that is clicked, ready for typing", () => {
    open();
    for (const [method, field] of [
      ["email", "email-address"],
      ["phone", "phone-number"],
      ["google", null],
      ["apple", null],
      ["key", null],
      ["email", "email-address"],
    ] as const) {
      byId(`method-${method}`).click();
      expect(panels()).toEqual(["choose", method]);
      const pressed = [...document.querySelectorAll('[aria-pressed="true"]')].map((b) => b.id);
      expect(pressed).toEqual([`method-${method}`]);
      if (field !== null) {
        expect(document.activeElement?.id).toBe(field);
      }
    }
    expect(server.calls).toEqual([]);
  });

  it("does on Enter what the button next to the field does", async () => {
    const page = open();
    server.answer("challenge", 200, challenge()).answer("reauth/start", 200, started("phone"));
    page.choose("phone");
    type("phone-number", PHONE);
    await enter(page, "phone-number");
    expect(panels()).toEqual(["choose", "phone", "code"]);
    server.answer("challenge", 200, challenge()).answer("reauth/start", 200, started("email"));
    page.choose("email");
    type("email-address", EMAIL);
    await enter(page, "email-address");
    expect(panels()).toEqual(["choose", "email", "code"]);
    server.answer("reauth/verify", 401, error("USIR_AUTH_LOGIN_GUARD_REQUIRED"));
    type("code-input", "123456");
    await enter(page, "code-input");
    expect(panels()).toEqual(["choose", "guard"]);
    server.answer("reauth/verify", 200, VERIFIED);
    type("guard-input", "correct horse battery staple");
    await enter(page, "guard-input");
    expect(panels()).toEqual(["confirm"]);
  });

  it("does one thing at a time, and says what", async () => {
    const page = open();
    let answer: (response: Response) => void = () => {};
    server.answer("challenge", 200, challenge()).answerWith(
      "reauth/start",
      () =>
        new Promise((done) => {
          answer = done;
        }),
    );
    page.choose("email");
    type("email-address", EMAIL);
    byId("email-send").click();
    await vi.waitFor(() => expect(text("status")).toBe(zh.sending));
    const controls = [...document.querySelectorAll<HTMLButtonElement>("main button, main input")];
    expect(controls.filter((control) => !control.disabled)).toEqual([]);
    page.choose("phone");
    expect(panels()).toEqual(["choose", "email"]);
    answer(Response.json(started("email")));
    await settled(page);
    expect(controls.filter((control) => control.disabled).map((c) => c.id)).toEqual([
      "code-resend",
    ]);
    expect(document.activeElement?.id).toBe("code-input");
  });
});

describe("by email", () => {
  it("proves work, sends a code, verifies it, shows the account and deletes it", async () => {
    const page = open();
    await emailToCode(page);
    expect(server.paths()).toEqual(["challenge", "reauth/start"]);
    expect(server.calls[0]?.body).toEqual({ v: 1, method: "email" });
    expect(server.calls[1]?.body).toEqual({
      v: 1,
      purpose: "deactivate",
      method: "email",
      address: EMAIL,
      challenge: { challenge_id: "c1", solution: "AAAAAAAAAAA" },
    });
    expect(panels()).toEqual(["choose", "email", "code"]);
    expect(text("code-sent")).toBe(zh.codeSent(EMAIL));
    expect(document.activeElement?.id).toBe("code-input");

    server.answer("reauth/verify", 200, VERIFIED);
    type("code-input", "１２３ ４５６");
    await click(page, "code-verify");
    expect(server.calls[2]?.body).toEqual({ v: 1, reauth_id: REAUTH_ID, code: "123456" });
    expect(panels()).toEqual(["confirm"]);
    expect(text("account")).toBe(USER);
    const until = new Date(NOW + 600_000).toLocaleTimeString("zh-CN", {
      hour: "2-digit",
      minute: "2-digit",
    });
    expect(text("valid-until")).toBe(zh.validUntil(until));

    server.answer("deactivate", 200, { v: 1 });
    await click(page, "confirm-go");
    expect(server.calls[3]?.body).toEqual({ v: 1, credential: "cred-1" });
    expect(panels()).toEqual(["done"]);
    expect(visible("intro")).toBe(false);
    expect(text("done-text")).toBe(zh.done(USER));
    expect(visible("problem")).toBe(false);
  });

  it("sends JSON and nothing else: no cookies, referrer, cache or redirects", async () => {
    const page = open();
    await emailToCode(page);
    for (const call of server.calls) {
      expect(call.init).toMatchObject({
        method: "POST",
        mode: "cors",
        credentials: "omit",
        cache: "no-store",
        redirect: "error",
        referrerPolicy: "no-referrer",
        headers: { "Content-Type": "application/json" },
      });
    }
  });

  it("asks for a whole address before anything is sent", async () => {
    const page = open();
    page.choose("email");
    type("email-address", "alice");
    await click(page, "email-send");
    expect(text("problem")).toBe(zh.emailInvalid);
    expect(server.calls).toEqual([]);
  });

  it("asks for six digits before checking a code", async () => {
    const page = open();
    await emailToCode(page);
    type("code-input", "12345");
    await click(page, "code-verify");
    expect(text("problem")).toBe(zh.codeFormat);
    expect(server.paths()).toEqual(["challenge", "reauth/start"]);
  });

  it("says how many tries a wrong code leaves, and keeps the code field", async () => {
    const page = open();
    await emailToCode(page);
    server.answer("reauth/verify", 400, error("USIR_AUTH_CODE_INVALID", { attempts_left: 3 }));
    type("code-input", "000000");
    await click(page, "code-verify");
    expect(text("problem")).toBe(zh.codeInvalid(3));
    expect(panels()).toEqual(["choose", "email", "code"]);
  });

  it("ends the verification for an address with no account here", async () => {
    const page = open();
    await emailToCode(page);
    server.answer("reauth/verify", 403, error("USIR_AUTH_REAUTH_WRONG_ACCOUNT"));
    type("code-input", "123456");
    await click(page, "code-verify");
    expect(text("problem")).toBe(zh.wrongAccount.email);
    expect(panels()).toEqual(["choose", "email"]);
  });

  it("says when the account is deleted already", async () => {
    const page = open();
    await emailToCode(page);
    server.answer("reauth/verify", 403, error("M_USER_DEACTIVATED"));
    type("code-input", "123456");
    await click(page, "code-verify");
    expect(text("problem")).toBe(zh.alreadyDeleted);
    expect(panels()).toEqual(["choose", "email"]);
  });

  it("waits as long as the server says before sending again", async () => {
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    const page = open();
    await emailToCode(page);
    const resend = byId("code-resend") as HTMLButtonElement;
    expect(resend.disabled).toBe(true);
    expect(resend.textContent).toBe(zh.resendIn(60));
    now += 59_500;
    vi.advanceTimersByTime(1000);
    expect(resend.textContent).toBe(zh.resendIn(1));
    now += 600;
    vi.advanceTimersByTime(1000);
    expect(resend.disabled).toBe(false);
    expect(resend.textContent).toBe(zh.resend);
    server
      .answer("challenge", 200, challenge("c2"))
      .answer("reauth/start", 200, started("email", "second-session"));
    await click(page, "code-resend");
    expect(server.paths()).toEqual(["challenge", "reauth/start", "challenge", "reauth/start"]);
    server.answer("reauth/verify", 200, VERIFIED);
    type("code-input", "654321");
    await click(page, "code-verify");
    expect(server.calls[4]?.body).toMatchObject({ reauth_id: "second-session" });
  });

  it("sends one request for two quick clicks", async () => {
    const page = open();
    server.answer("challenge", 200, challenge()).answer("reauth/start", 200, started("email"));
    page.choose("email");
    type("email-address", EMAIL);
    (byId("email-send") as HTMLButtonElement).click();
    (byId("email-send") as HTMLButtonElement).click();
    await settled(page);
    expect(server.paths()).toEqual(["challenge", "reauth/start"]);
  });
});

describe("by phone", () => {
  it("sends the number in E.164 form with a challenge for phone", async () => {
    const page = open();
    server.answer("challenge", 200, challenge()).answer("reauth/start", 200, started("phone"));
    page.choose("phone");
    type("phone-number", "＋61 491-570-006");
    await click(page, "phone-send");
    expect(server.calls[0]?.body).toEqual({ v: 1, method: "phone" });
    expect(server.calls[1]?.body).toMatchObject({ method: "phone", address: PHONE });
    expect(text("code-sent")).toBe(zh.codeSent(PHONE));
  });

  it("sends another code to the same number", async () => {
    const page = open();
    for (const id of ["first", "second"]) {
      server
        .answer("challenge", 200, challenge(id))
        .answer("reauth/start", 200, started("phone", id, 0));
    }
    page.choose("phone");
    type("phone-number", PHONE);
    await click(page, "phone-send");
    await click(page, "code-resend");
    expect(server.calls.slice(2).map((call) => call.body)).toMatchObject([
      { method: "phone" },
      { method: "phone", address: PHONE, challenge: { challenge_id: "second" } },
    ]);
  });

  it("asks for the country code rather than guessing it", async () => {
    const page = open();
    page.choose("phone");
    type("phone-number", "0491 570 006");
    await click(page, "phone-send");
    expect(text("problem")).toBe(zh.phoneInvalid);
    expect(server.calls).toEqual([]);
  });

  it("says when the number cannot receive a code", async () => {
    const page = open();
    server
      .answer("challenge", 200, challenge())
      .answer("reauth/start", 400, error("M_INVALID_PARAM"));
    page.choose("phone");
    type("phone-number", PHONE);
    await click(page, "phone-send");
    expect(text("problem")).toBe(zh.phoneRefused);
  });
});

describe("an account with a login passphrase", () => {
  const GUARD = "correct horse battery staple";

  /** The code is right, and the server asks for the passphrase. */
  async function toGuard(page: DeletionPage): Promise<void> {
    await emailToCode(page);
    server.answer("reauth/verify", 401, error("USIR_AUTH_LOGIN_GUARD_REQUIRED"));
    type("code-input", "123456");
    await click(page, "code-verify");
  }

  it("is asked for it once the code is right, and the same request goes again with it", async () => {
    const page = open();
    await toGuard(page);
    expect(panels()).toEqual(["choose", "guard"]);
    expect(visible("problem")).toBe(false);
    expect(text("status")).toBe("");
    expect(document.activeElement?.id).toBe("guard-input");

    server.answer("reauth/verify", 200, VERIFIED);
    type("guard-input", ` ${GUARD} `);
    await click(page, "guard-verify");
    expect(server.paths().slice(2)).toEqual(["reauth/verify", "reauth/verify"]);
    expect(server.calls[2]?.body).toEqual({ v: 1, reauth_id: REAUTH_ID, code: "123456" });
    // As typed: the server is the one that knows how passphrases compare.
    expect(server.calls[3]?.body).toEqual({
      v: 1,
      reauth_id: REAUTH_ID,
      code: "123456",
      login_guard: ` ${GUARD} `,
    });
    expect(panels()).toEqual(["confirm"]);
    expect(text("account")).toBe(USER);
    expect((byId("guard-input") as HTMLInputElement).value).toBe("");

    server.answer("deactivate", 200, { v: 1 });
    await click(page, "confirm-go");
    expect(server.calls[4]?.body).toEqual({ v: 1, credential: "cred-1" });
    expect(panels()).toEqual(["done"]);
  });

  it("reads what it waits for, each time the server is asked", async () => {
    const page = open();
    await toGuard(page);
    server.answer("reauth/verify", 200, VERIFIED).answer("deactivate", 200, { v: 1 });
    type("guard-input", GUARD);
    await click(page, "guard-verify");
    await click(page, "confirm-go");
    expect(server.calls.slice(1).map(({ path, said }) => [path, said])).toEqual([
      ["reauth/start", zh.sending],
      ["reauth/verify", zh.checking],
      ["reauth/verify", zh.checking],
      ["deactivate", zh.deleting],
    ]);
  });

  it("can try again after a wrong one, with the same code", async () => {
    const page = open();
    await toGuard(page);
    server.answer("reauth/verify", 401, error("USIR_AUTH_LOGIN_GUARD_INVALID", { retry_in_ms: 0 }));
    type("guard-input", "not this one");
    await click(page, "guard-verify");
    expect(text("problem")).toBe(zh.guardInvalid);
    expect(panels()).toEqual(["choose", "guard"]);
    expect((byId("guard-input") as HTMLInputElement).value).toBe("not this one");

    server.answer("reauth/verify", 200, VERIFIED);
    type("guard-input", GUARD);
    await click(page, "guard-verify");
    expect(server.calls[4]?.body).toMatchObject({ code: "123456", login_guard: GUARD });
    expect(panels()).toEqual(["confirm"]);
    expect(visible("problem")).toBe(false);
  });

  it.each([
    [60_000, "1 分钟"],
    [3_540_001, "60 分钟"],
    [86_400_000, "24 小时"],
  ])("says how long to wait after too many wrong ones: %d ms", async (ms, wait) => {
    const page = open();
    await toGuard(page);
    server.answer(
      "reauth/verify",
      401,
      error("USIR_AUTH_LOGIN_GUARD_INVALID", { retry_in_ms: ms }),
    );
    type("guard-input", "not this one");
    await click(page, "guard-verify");
    expect(text("problem")).toBe(zh.guardWait(wait));
    expect(text("problem")).toContain("对的口令也不行");
    expect(panels()).toEqual(["choose", "guard"]);
  });

  it("goes back for another code when that one runs out meanwhile", async () => {
    const page = open();
    await toGuard(page);
    server.answer("reauth/verify", 400, error("USIR_AUTH_CODE_EXPIRED"));
    type("guard-input", GUARD);
    await click(page, "guard-verify");
    expect(text("problem")).toBe(zh.codeExpired);
    expect(panels()).toEqual(["choose", "email", "code"]);
    expect((byId("guard-input") as HTMLInputElement).value).toBe("");
    // Nothing of the old verification is left to send.
    await click(page, "guard-verify");
    expect(server.paths()).toHaveLength(4);
  });

  it("is asked for something before anything is sent", async () => {
    const page = open();
    await toGuard(page);
    type("guard-input", "   ");
    await click(page, "guard-verify");
    expect(text("problem")).toBe(zh.guardMissing);
    expect(server.paths()).toHaveLength(3);
  });

  it("sees what it types only when it asks to", async () => {
    const page = open();
    await toGuard(page);
    const field = byId("guard-input") as HTMLInputElement;
    const toggle = byId("guard-show") as HTMLInputElement;
    expect(field.type).toBe("password");
    toggle.click();
    expect(field.type).toBe("text");
    toggle.click();
    expect(field.type).toBe("password");
    toggle.click();
    page.choose("phone");
    expect(field.type).toBe("password");
    expect(toggle.checked).toBe(false);
  });

  it("leaves nothing behind when another method is chosen", async () => {
    const page = open();
    await toGuard(page);
    type("guard-input", GUARD);
    page.choose("email");
    expect(panels()).toEqual(["choose", "email"]);
    expect((byId("guard-input") as HTMLInputElement).value).toBe("");
    await click(page, "guard-verify");
    expect(server.paths()).toHaveLength(3);
  });

  it("ends for good when the account turns out to be deleted", async () => {
    const page = open();
    await toGuard(page);
    server.answer("reauth/verify", 403, error("M_USER_DEACTIVATED"));
    type("guard-input", GUARD);
    await click(page, "guard-verify");
    expect(text("problem")).toBe(zh.alreadyDeleted);
    expect(panels()).toEqual(["choose", "email"]);
    expect((byId("guard-input") as HTMLInputElement).value).toBe("");
  });

  it("reads in English too", async () => {
    const page = open("", "en");
    await toGuard(page);
    expect(text("guard")).toContain(DELETION.en.guardLabel);
    server.answer(
      "reauth/verify",
      401,
      error("USIR_AUTH_LOGIN_GUARD_INVALID", { retry_in_ms: 120_000 }),
    );
    type("guard-input", "not this one");
    await click(page, "guard-verify");
    expect(text("problem")).toBe(DELETION.en.guardWait("2 minutes"));
  });
});

describe("the proof of work", () => {
  /** Nobody finds its solution, and each try takes a minute. */
  const HARD = { ...PARAMS, difficulty: 32 };
  const minute = async () => {
    now += 60_000;
  };

  it("asks for a fresh challenge when the search takes too long", async () => {
    const page = open();
    pause = minute;
    server
      .answer("challenge", 200, challenge("old", HARD))
      .answer("challenge", 200, challenge("new"))
      .answer("reauth/start", 200, started("email"));
    page.choose("email");
    type("email-address", EMAIL);
    await click(page, "email-send");
    expect(server.paths()).toEqual(["challenge", "challenge", "reauth/start"]);
    expect(server.calls[2]?.body).toMatchObject({ challenge: { challenge_id: "new" } });
  });

  it("gives up after three", async () => {
    const page = open();
    pause = minute;
    for (const id of ["a", "b", "c"]) {
      server.answer("challenge", 200, challenge(id, HARD));
    }
    page.choose("email");
    type("email-address", EMAIL);
    await click(page, "email-send");
    expect(server.paths()).toEqual(["challenge", "challenge", "challenge"]);
    expect(text("problem")).toBe(zh.challengeFailed);
  });

  it.each([3_600_000, -3_600_000])(
    "is done on a computer whose clock is %i ms ahead",
    async (ahead) => {
      const page = open();
      now = NOW + ahead;
      server.answer("challenge", 200, challenge()).answer("reauth/start", 200, started("email"));
      page.choose("email");
      type("email-address", EMAIL);
      await click(page, "email-send");
      expect(server.paths()).toEqual(["challenge", "reauth/start"]);
      expect(text("problem")).toBe("");
    },
  );

  it("refuses a challenge outside the contract instead of working on it", async () => {
    const page = open();
    server.answer("challenge", 200, challenge("c", { ...PARAMS, parallelism: 4 }));
    page.choose("email");
    type("email-address", EMAIL);
    await click(page, "email-send");
    expect(server.paths()).toEqual(["challenge"]);
    expect(text("problem")).toBe(zh.challengeUnsupported);
  });

  it("shows how far it is", async () => {
    const page = open();
    const shown: string[] = [];
    new MutationObserver(() => shown.push(text("status"))).observe(byId("status"), {
      childList: true,
      characterData: true,
      subtree: true,
    });
    server
      .answer("challenge", 200, challenge("c", { ...PARAMS, difficulty: 3 }))
      .answer("reauth/start", 200, started("email"));
    page.choose("email");
    type("email-address", EMAIL);
    await click(page, "email-send");
    await new Promise((done) => setTimeout(done, 0));
    expect(shown).toContain(zh.working(0));
    expect(shown.some((s) => s === zh.working(1))).toBe(true);
  });
});

describe("with Google or Apple", () => {
  it.each([
    ["WeChat", WECHAT, true],
    ["QQ", QQ, true],
    ["Weibo", WEIBO, true],
    ["Chrome on a phone", CHROME, false],
    ["Safari on an iPhone", SAFARI, false],
    ["a computer", WINDOWS, false],
  ])(
    "in %s: whether to open the page in the browser first, for Google's sake",
    (_name, device, says) => {
      const page = open("", "zh", CONFIG, device);
      page.choose("google");
      expect(visible("google-in-app")).toBe(says);
      expect(byId("google").contains(byId("google-in-app"))).toBe(true);
      expect(text("google-in-app")).toBe(zh.googleInApp);
    },
  );

  it("starts a verification and leaves for Google with the nonce of its reauth_id", async () => {
    const page = open();
    server.answer("reauth/start", 200, started("google"));
    page.choose("google");
    expect(panels()).toEqual(["choose", "google"]);
    await click(page, "google-go");
    expect(server.calls.map((c) => c.body)).toEqual([
      { v: 1, purpose: "deactivate", method: "google" },
    ]);
    expect(server.calls[0]?.said).toBe(zh.leaving("Google"));
    expect(left).toHaveLength(1);
    const url = new URL(left[0] ?? "");
    expect(`${url.origin}${url.pathname}`).toBe("https://accounts.example/auth");
    expect(Object.fromEntries(url.searchParams)).toEqual({
      client_id: "web.apps.example",
      redirect_uri: "https://usir.example/delete-account",
      response_type: "id_token",
      scope: "openid email",
      prompt: "select_account",
      nonce: reauthNonce(REAUTH_ID, "chat.example.org"),
      state: REAUTH_ID,
    });
  });

  it("comes back to the English page from Apple in English", async () => {
    const page = open("", "en");
    server.answer("reauth/start", 200, started("apple"));
    page.choose("apple");
    await click(page, "apple-go");
    const url = new URL(left[0] ?? "");
    expect(url.searchParams.get("redirect_uri")).toBe("https://usir.example/en/delete-account");
    expect(url.searchParams.get("response_mode")).toBe("fragment");
    expect(url.searchParams.get("client_id")).toBe("org.example.web");
  });

  it("refuses a reauth_id that cannot make a nonce, and stays", async () => {
    const page = open();
    server.answer("reauth/start", 200, started("google", "not-32-bytes"));
    page.choose("google");
    await click(page, "google-go");
    expect(left).toEqual([]);
    expect(text("problem")).toBe(zh.unexpected("answer"));
  });

  it("takes the answer out of the address bar first, then verifies the token", async () => {
    server.answer("reauth/verify", 200, VERIFIED);
    const page = open(`#state=${REAUTH_ID}&id_token=${TOKEN}&authuser=0`);
    expect(replaced).toEqual(["/delete-account"]);
    await settled(page);
    expect(server.calls.map((c) => c.body)).toEqual([
      { v: 1, reauth_id: REAUTH_ID, id_token: TOKEN },
    ]);
    expect(server.calls[0]?.said).toBe(zh.returning);
    expect(panels()).toEqual(["confirm"]);
    expect(text("account")).toBe(USER);
    expect(document.body.textContent).not.toContain(TOKEN);
  });

  it("says so when the person cancelled, and sends nothing", async () => {
    const page = open(`#error=user_cancelled_authorize&state=${REAUTH_ID}`);
    await settled(page);
    expect(replaced).toEqual(["/delete-account"]);
    expect(server.calls).toEqual([]);
    expect(text("problem")).toBe(zh.providerCancelled);
    expect(panels()).toEqual(["choose"]);
  });

  it("refuses an answer that is not one, and sends nothing", async () => {
    const page = open(`#state=short&id_token=${TOKEN}`);
    await settled(page);
    expect(server.calls).toEqual([]);
    expect(text("problem")).toBe(zh.callbackBroken);
    expect(panels()).toEqual(["choose"]);
  });

  it("says a Google or Apple account with no account here has none", async () => {
    server.answer("reauth/verify", 403, error("USIR_AUTH_REAUTH_WRONG_ACCOUNT"));
    const page = open(`#state=${REAUTH_ID}&id_token=${TOKEN}`);
    await settled(page);
    expect(text("problem")).toBe(zh.wrongAccount.provider);
    expect(panels()).toEqual(["choose"]);
  });

  it("asks to verify again when the token does not pass", async () => {
    server.answer("reauth/verify", 401, error("USIR_AUTH_OIDC_NONCE_MISMATCH"));
    const page = open(`#state=${REAUTH_ID}&id_token=${TOKEN}`);
    await settled(page);
    expect(text("problem")).toBe(zh.providerFailed);
  });

  it("leaves anything else after # alone", async () => {
    const page = open("#intro");
    await settled(page);
    expect(server.calls).toEqual([]);
    expect(panels()).toEqual(["choose"]);
    expect(visible("problem")).toBe(false);
  });

  it.each([
    ["zh", "删除", "https://support.apple.com/zh-cn/102571"],
    ["en", "tap Delete", "https://support.apple.com/en-us/102571"],
  ] as const)(
    "says what is left to do at Apple once the account is gone: %s",
    async (language, step, url) => {
      server.answer("reauth/verify", 200, VERIFIED).answer("deactivate", 200, { v: 1 });
      const page = open(`#state=${REAUTH_ID}&id_token=${TOKEN}`, language);
      await settled(page);
      expect(visible("done-apple")).toBe(false);
      await click(page, "confirm-go");
      expect(panels()).toEqual(["done"]);
      expect(visible("done-apple")).toBe(true);
      // The page cannot tell Google from Apple by now, so the words say whom they are for.
      expect(text("done-apple")).toMatch(/^(用 Apple 注册的，|If you registered with Apple, )/);
      expect(text("done-apple")).toContain(step);
      const links = [...byId("done-apple").querySelectorAll("a")];
      expect(links.map((a) => a.getAttribute("href"))).toEqual([url]);
    },
  );

  it("says nothing of Apple to those who registered another way", async () => {
    server.answer("reauth/verify", 200, VERIFIED);
    const page = open(`#state=${REAUTH_ID}&id_token=${TOKEN}`);
    await settled(page);
    // Back from Apple, but it is another account that goes.
    await click(page, "confirm-cancel");
    await emailToConfirm(page);
    server.answer("deactivate", 200, { v: 1 });
    await click(page, "confirm-go");
    expect(panels()).toEqual(["done"]);
    expect(visible("done-apple")).toBe(false);
  });

  it("says nothing of Apple on a build with Google alone", async () => {
    server.answer("reauth/verify", 200, VERIFIED).answer("deactivate", 200, { v: 1 });
    const { apple: _, ...google } = CONFIG;
    const page = open(`#state=${REAUTH_ID}&id_token=${TOKEN}`, "zh", google);
    await settled(page);
    await click(page, "confirm-go");
    expect(panels()).toEqual(["done"]);
    expect(document.getElementById("done-apple")).toBeNull();
    expect(visible("problem")).toBe(false);
  });

  it("offers neither on a build without their client IDs, and says what to do", () => {
    open("", "zh", { serverName: "chat.example.org", api: API });
    expect([...document.querySelectorAll("#choose button")].map((b) => b.id)).toEqual([
      "method-email",
      "method-phone",
      "method-key",
    ]);
    expect(document.getElementById("google")).toBeNull();
    expect(text("choose")).toContain(zh.noProvider);
  });
});

describe("confirming", () => {
  it("asks to hand over communities first, and lets the same verification try again", async () => {
    const page = open();
    await emailToConfirm(page);
    server.answer("deactivate", 409, error("USIR_AUTH_OWNS_COMMUNITIES", { count: 2 }));
    await click(page, "confirm-go");
    const until = new Date(NOW + 600_000).toLocaleTimeString("zh-CN", {
      hour: "2-digit",
      minute: "2-digit",
    });
    expect(text("problem")).toBe(zh.ownsCommunities(2, until));
    expect(panels()).toEqual(["confirm"]);
    server.answer("deactivate", 200, { v: 1 });
    await click(page, "confirm-go");
    expect(server.calls.slice(-2).map((c) => c.body)).toEqual([
      { v: 1, credential: "cred-1" },
      { v: 1, credential: "cred-1" },
    ]);
    expect(panels()).toEqual(["done"]);
  });

  it("starts again when the verification has run out", async () => {
    const page = open();
    await emailToConfirm(page);
    server.answer("deactivate", 401, error("USIR_AUTH_REAUTH_INVALID"));
    await click(page, "confirm-go");
    expect(text("problem")).toBe(zh.credentialInvalid);
    expect(panels()).toEqual(["choose"]);
  });

  it("deletes nothing when the person keeps the account", async () => {
    const page = open();
    await emailToConfirm(page);
    await click(page, "confirm-cancel");
    expect(panels()).toEqual(["choose"]);
    expect(server.paths()).not.toContain("deactivate");
  });
});

describe("when something goes wrong", () => {
  async function failingStart(status: number, body: unknown): Promise<string> {
    const page = open();
    server.answer("challenge", 200, challenge()).answer("reauth/start", status, body);
    page.choose("email");
    type("email-address", EMAIL);
    await click(page, "email-send");
    return text("problem");
  }

  it.each([
    [
      429,
      error("USIR_AUTH_DELIVERY_LIMIT_EXCEEDED", { retry_in_ms: 90_000 }),
      zh.deliveryLimit("2 分钟"),
    ],
    [429, error("M_LIMIT_EXCEEDED", { retry_after_ms: 2_500 }), zh.tooFast("3 秒")],
    [502, error("USIR_AUTH_DELIVERY_FAILED"), zh.deliveryFailed],
    [403, error("USIR_AUTH_METHOD_DISABLED", { method: "email" }), zh.methodDisabled],
    [400, error("USIR_AUTH_CHALLENGE_INVALID"), zh.challengeFailed],
    [400, error("M_INVALID_PARAM"), zh.emailRefused],
    [500, error("M_UNKNOWN"), zh.unexpected("M_UNKNOWN")],
    [500, "not an object", zh.unexpected("HTTP 500")],
  ])("HTTP %i %j", async (status, body, words) => {
    expect(await failingStart(status, body)).toBe(words);
  });

  it("says when the server cannot be reached", async () => {
    const page = open();
    server.answerWith("challenge", () => Promise.reject(new TypeError("Failed to fetch")));
    page.choose("email");
    type("email-address", EMAIL);
    await click(page, "email-send");
    expect(text("problem")).toBe(zh.network);
    expect(visible("problem")).toBe(true);
  });

  it("refuses an answer that is not the contract's", async () => {
    const page = open();
    server.answerWith("challenge", () => new Response("<html>", { status: 200 }));
    page.choose("email");
    type("email-address", EMAIL);
    await click(page, "email-send");
    expect(text("problem")).toBe(zh.unexpected("answer"));
  });

  it("clears the problem on the next try", async () => {
    const page = open();
    page.choose("email");
    type("email-address", "alice");
    await click(page, "email-send");
    expect(visible("problem")).toBe(true);
    page.choose("phone");
    expect(visible("problem")).toBe(false);
  });
});

describe("in English", () => {
  it("speaks English throughout", async () => {
    const page = open("", "en");
    expect(document.documentElement.lang).toBe("en");
    page.choose("email");
    type("email-address", "alice");
    await click(page, "email-send");
    expect(text("problem")).toBe(DELETION.en.emailInvalid);
    expect(text("choose")).toContain(DELETION.en.chooseTitle);
  });

  it("counts in English", () => {
    const en = DELETION.en;
    expect(en.wait(1_000)).toBe("1 second");
    expect(en.wait(1_001)).toBe("2 seconds");
    expect(en.wait(60_000)).toBe("1 minute");
    expect(en.wait(7_200_000)).toBe("2 hours");
    expect(en.codeInvalid(1)).toContain("1 try left");
    expect(en.ownsCommunities(1, "12:00")).toContain("1 community: hand it over or dissolve it");
    expect(zh.wait(59_999)).toBe("60 秒");
    expect(zh.wait(3_600_000)).toBe("1 小时");
  });
});

describe("what people type", () => {
  it("tidies up an email address, and refuses what cannot be one", () => {
    expect(normalizeEmail("  alice@example.org ")).toBe("alice@example.org");
    expect(normalizeEmail("alice＠example.org")).toBe("alice@example.org");
    expect(normalizeEmail("alice")).toBeNull();
    expect(normalizeEmail("a b@example.org")).toBeNull();
    expect(normalizeEmail(`${"a".repeat(310)}@example.org`)).toBeNull();
  });

  it("writes a mobile number in E.164 form, and never guesses the country", () => {
    expect(normalizePhone("+61 491 570 006")).toBe(PHONE);
    expect(normalizePhone("0061 (491) 570.006")).toBe(PHONE);
    expect(normalizePhone("＋６１４９１５７０００６")).toBe(PHONE);
    expect(normalizePhone("0491570006")).toBeNull();
    expect(normalizePhone("+0491570006")).toBeNull();
    expect(normalizePhone("+61")).toBeNull();
    expect(normalizePhone("+6149157000612345")).toBeNull();
  });

  it("reads six digits", () => {
    expect(normalizeCode(" 123 456 ")).toBe("123456");
    expect(normalizeCode("１２３４５６")).toBe("123456");
    expect(normalizeCode("12345")).toBeNull();
    expect(normalizeCode("12345a")).toBeNull();
  });
});
