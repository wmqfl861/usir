// SPDX-License-Identifier: AGPL-3.0-only
// The account deletion page (/delete-account, /en/delete-account): the owner verifies
// once more with the method they registered with, sees which account that is, confirms,
// and the page deletes it (contracts/http/client-auth.yaml: reauth/start with purpose
// deactivate and no account ID, reauth/verify, deactivate). None of it logs in, so no
// device is added to the account. Email and phone send a code, after a proof of work
// that the browser computes (src/pow.ts), and an account with a login passphrase needs
// that too, asked for once the code is right; Google and Apple are a trip to their
// sign-in page and back with an identity token after "#" (src/reauth.ts). An account
// with a key identity is only ever deleted in the app: the page explains how and has
// nowhere to enter a recovery phrase or a key file.
//
// The page talks only to the server's client API, the one origin its policy lets it
// connect to; it keeps nothing (no storage, no cookies) and writes nothing down. What
// it sends where is in docs/privacy/points.md.

import {
  USIR_AUTH_CHALLENGE_INVALID,
  USIR_AUTH_CHALLENGE_REQUIRED,
  USIR_AUTH_CODE_EXPIRED,
  USIR_AUTH_CODE_INVALID,
  USIR_AUTH_DELIVERY_FAILED,
  USIR_AUTH_DELIVERY_LIMIT_EXCEEDED,
  USIR_AUTH_LOGIN_GUARD_INVALID,
  USIR_AUTH_LOGIN_GUARD_REQUIRED,
  USIR_AUTH_METHOD_DISABLED,
  USIR_AUTH_OIDC_NONCE_MISMATCH,
  USIR_AUTH_OIDC_TOKEN_INVALID,
  USIR_AUTH_OWNS_COMMUNITIES,
  USIR_AUTH_REAUTH_INVALID,
  USIR_AUTH_REAUTH_WRONG_ACCOUNT,
} from "../../shared/error_codes.ts";
import {
  ApiError,
  AuthApi,
  type Fetch,
  type Method,
  NetworkError,
  UnexpectedAnswer,
  type Verified,
} from "./auth-api.ts";
import { ChallengeUnsupported, SearchStopped, solve } from "./pow.ts";
import {
  authorizeUrl,
  type Callback,
  type Provider,
  type ProviderConfig,
  parseCallback,
  reauthBytes,
} from "./reauth.ts";
import { DELETION, type DeletionWords, providerName } from "./strings.ts";
import { type Device, shownIn } from "./where.ts";

/** What the build tells the page, in data-* attributes of <body> (tools/pages.ts). */
export interface PageConfig {
  /** The server's name: the account IDs end in it, and the nonces are made with it. */
  serverName: string;
  /** The origin of the server's client API. */
  api: string;
  google?: ProviderConfig;
  apple?: ProviderConfig;
}

export function readConfig(body: HTMLElement): PageConfig {
  const data = body.dataset;
  const config: PageConfig = { serverName: data.server ?? "", api: data.api ?? "" };
  for (const provider of ["google", "apple"] as const) {
    const clientId = data[`${provider}Client`];
    const authorize = data[`${provider}Authorize`];
    if (clientId !== undefined && authorize !== undefined) {
      config[provider] = { clientId, authorize };
    }
  }
  return config;
}

/** The page's surroundings: the browser's, or a test's. */
export interface Surroundings {
  /** Where the page is; after Google or Apple, their answer is after "#". */
  place: { origin: string; pathname: string; hash: string };
  history: Pick<History, "replaceState">;
  /** What the browser says about itself: navigator in the browser. */
  device: Device;
  /** Goes to Google's or Apple's sign-in page. */
  leave: (url: string) => void;
  fetch: Fetch;
  now: () => number;
  /** Gives the page its turn between tries of the proof of work. */
  pause?: () => Promise<void>;
}

/** An email address as typed, tidied up, or null when it cannot be one. */
export function normalizeEmail(input: string): string | null {
  const text = input.normalize("NFKC").trim();
  return text.length <= 320 && /^[^\s@]+@[^\s@]+$/.test(text) ? text : null;
}

/**
 * A mobile number as typed, in E.164 form, or null. Full-width characters, spaces,
 * dashes, dots and brackets are fine, and 00 may stand for +; the country or region
 * code is never guessed.
 */
export function normalizePhone(input: string): string | null {
  const text = input.normalize("NFKC").replace(/[\s\-().]/g, "");
  const e164 = text.startsWith("00") ? `+${text.slice(2)}` : text;
  return /^\+[1-9][0-9]{6,14}$/.test(e164) ? e164 : null;
}

/** Six digits as typed, or null. */
export function normalizeCode(input: string): string | null {
  const text = input.normalize("NFKC").replace(/\s/g, "");
  return /^[0-9]{6}$/.test(text) ? text : null;
}

type Panel = "email" | "phone" | "google" | "apple" | "key" | "code" | "guard" | "confirm" | "done";

const PANELS: readonly Panel[] = [
  "email",
  "phone",
  "google",
  "apple",
  "key",
  "code",
  "guard",
  "confirm",
  "done",
];

/** What was being done when an error came, for the words that explain it. */
export type Stage = "start" | "verify" | "deactivate";

/** Challenges that the page looks for a solution of, one after the other. */
const CHALLENGE_ROUNDS = 3;
/** So long it looks for the solution of one. The server takes it for ten minutes, but when these
 * are over the page cannot tell: on a computer whose clock is ahead, every challenge seems to
 * have expired long ago. */
const SEARCH_MS = 5 * 60_000;

export class DeletionPage {
  private readonly doc: Document;
  private readonly env: Surroundings;
  private readonly config: PageConfig;
  private readonly words: DeletionWords;
  private readonly lang: string;
  private readonly api: AuthApi;
  private method: Method | null = null;
  private reauthId: string | null = null;
  /** The right code, while the page asks for the login passphrase to go with it. */
  private code: string | null = null;
  private verified: Verified | null = null;
  /** Whether Google or Apple verified it; the page does not know which of the two. */
  private atProvider = false;
  private resendAt = 0;
  private timer: ReturnType<typeof setTimeout> | undefined;
  private busy = false;
  /** The field to go to once the controls work again; focus skips a disabled one. */
  private next: string | null = null;
  /** Settles when the latest action has finished: for the tests. */
  idle: Promise<void> = Promise.resolve();

  constructor(doc: Document, env: Surroundings) {
    this.doc = doc;
    this.env = env;
    this.config = readConfig(doc.body);
    this.lang = doc.documentElement.lang;
    this.words = DELETION[this.lang.startsWith("zh") ? "zh" : "en"];
    this.api = new AuthApi(this.config.api, env.fetch);
  }

  /** Wires the page up, and takes Google's or Apple's answer if it came with one. */
  start(): void {
    for (const method of ["email", "phone", "google", "apple", "key"] as const) {
      this.doc
        .getElementById(`method-${method}`)
        ?.addEventListener("click", () => this.choose(method));
    }
    this.on("email-send", "start", () => this.sendCode("email"));
    this.on("phone-send", "start", () => this.sendCode("phone"));
    this.on("code-verify", "verify", () => this.verifyCode());
    this.on("code-resend", "start", () =>
      this.sendCode(this.method === "phone" ? "phone" : "email"),
    );
    this.on("guard-verify", "verify", () => this.verifyGuard());
    this.byId("guard-show").addEventListener("change", () => {
      const shown = this.input("guard-show").checked;
      this.input("guard-input").type = shown ? "text" : "password";
    });
    this.on("google-go", "start", () => this.goToProvider("google"));
    this.on("apple-go", "start", () => this.goToProvider("apple"));
    this.on("confirm-go", "deactivate", () => this.deleteAccount());
    this.on("confirm-cancel", "deactivate", async () => this.reset());
    this.onEnter("email-address", "email-send");
    this.onEnter("phone-number", "phone-send");
    this.onEnter("code-input", "code-verify");
    this.onEnter("guard-input", "guard-verify");
    // Google refuses to sign anybody in on a page that another app shows.
    const inApp = this.doc.getElementById("google-in-app");
    if (inApp !== null) {
      inApp.hidden = ["browser", "computer"].includes(shownIn(this.env.device));
    }

    const fragment = this.env.place.hash.replace(/^#/, "");
    if (fragment !== "") {
      // The identity token must not stay in the address bar or the history.
      this.env.history.replaceState(null, "", this.env.place.pathname);
    }
    if (/(?:^|&)(?:state|id_token|error)=/.test(fragment)) {
      const callback = parseCallback(fragment);
      this.run("verify", () => this.finishProvider(callback));
      return;
    }
    // Hidden until now, so that without JavaScript the page offers no dead buttons.
    this.hideChooser(false);
  }

  // -- the steps ----------------------------------------------------------------------

  /** Shows the panel of a method; anything verified so far is dropped. */
  choose(method: Method | "key"): void {
    if (this.busy) {
      return;
    }
    this.method = method === "key" ? null : method;
    this.reauthId = null;
    this.forgetCode();
    this.verified = null;
    this.clearProblem();
    this.setStatus("");
    this.show(method);
    for (const other of ["email", "phone", "google", "apple", "key"]) {
      this.doc
        .getElementById(`method-${other}`)
        ?.setAttribute("aria-pressed", String(other === method));
    }
    const field = method === "email" ? "email-address" : method === "phone" ? "phone-number" : null;
    if (field !== null) {
      this.input(field).focus();
    }
  }

  private async sendCode(method: "email" | "phone"): Promise<void> {
    const w = this.words;
    const typed = this.input(method === "email" ? "email-address" : "phone-number").value;
    const address = method === "email" ? normalizeEmail(typed) : normalizePhone(typed);
    if (address === null) {
      this.problem(method === "email" ? w.emailInvalid : w.phoneInvalid);
      return;
    }
    const answer = await this.proofOfWork(method);
    this.setStatus(w.sending);
    const started = await this.api.startReauth(method, { address, ...answer });
    this.method = method;
    this.reauthId = started.reauthId;
    this.forgetCode();
    this.resendAt = this.env.now() + started.resendAfterMs;
    this.show(method, "code");
    this.text("code-sent", w.codeSent(address));
    this.input("code-input").value = "";
    this.next = "code-input";
    this.setStatus("");
  }

  /** Solves a fresh challenge; asks for another when that takes too long. */
  private async proofOfWork(
    method: "email" | "phone",
  ): Promise<{ challengeId: string; solution: string }> {
    for (let round = 1; ; round += 1) {
      const challenge = await this.api.challenge(method);
      const until = this.env.now() + SEARCH_MS;
      this.setStatus(this.words.working(0));
      try {
        const solution = await solve(challenge.params, {
          onTry: (n) => this.setStatus(this.words.working(n)),
          stopped: () => this.env.now() >= until,
          ...(this.env.pause === undefined ? {} : { pause: this.env.pause }),
        });
        return { challengeId: challenge.challengeId, solution };
      } catch (error) {
        if (!(error instanceof SearchStopped) || round >= CHALLENGE_ROUNDS) {
          throw error;
        }
      }
    }
  }

  private async verifyCode(): Promise<void> {
    const code = normalizeCode(this.input("code-input").value);
    if (code === null) {
      this.problem(this.words.codeFormat);
      return;
    }
    if (this.reauthId === null) {
      return;
    }
    this.setStatus(this.words.checking);
    try {
      this.confirm(await this.api.verifyReauth(this.reauthId, { code }));
    } catch (error) {
      if (!(error instanceof ApiError) || error.errcode !== USIR_AUTH_LOGIN_GUARD_REQUIRED) {
        throw error;
      }
      // The code is right and still good: the same request goes again with the passphrase.
      this.code = code;
      this.show("guard");
      this.next = "guard-input";
      this.setStatus("");
    }
  }

  private async verifyGuard(): Promise<void> {
    // As typed: the server compares it without white space around it and ignores width.
    const loginGuard = this.input("guard-input").value;
    if (loginGuard.trim() === "") {
      this.problem(this.words.guardMissing);
      return;
    }
    if (this.reauthId === null || this.code === null) {
      return;
    }
    this.setStatus(this.words.checking);
    this.confirm(await this.api.verifyReauth(this.reauthId, { code: this.code, loginGuard }));
  }

  private forgetCode(): void {
    this.code = null;
    this.input("guard-input").value = "";
    this.input("guard-input").type = "password";
    this.input("guard-show").checked = false;
  }

  private async goToProvider(provider: Provider): Promise<void> {
    const config = this.config[provider];
    if (config === undefined) {
      return;
    }
    this.setStatus(this.words.leaving(providerName(provider)));
    const started = await this.api.startReauth(provider);
    if (reauthBytes(started.reauthId) === null) {
      throw new UnexpectedAnswer("reauth_id is not 32 bytes");
    }
    const back = `${this.env.place.origin}${this.env.place.pathname}`;
    this.env.leave(authorizeUrl(provider, config, back, started.reauthId, this.config.serverName));
  }

  private async finishProvider(callback: Callback | null): Promise<void> {
    if (callback === null || "error" in callback) {
      this.hideChooser(false);
      this.problem(callback === null ? this.words.callbackBroken : this.words.providerCancelled);
      return;
    }
    this.setStatus(this.words.returning);
    try {
      const { state, idToken } = callback;
      this.confirm(await this.api.verifyReauth(state, { idToken }), true);
    } finally {
      if (this.verified === null) {
        this.hideChooser(false);
      }
    }
  }

  private confirm(verified: Verified, atProvider = false): void {
    this.verified = verified;
    this.atProvider = atProvider;
    this.reauthId = null;
    this.forgetCode();
    this.hideChooser(true);
    this.show("confirm");
    this.text("account", verified.userId);
    this.text("valid-until", this.words.validUntil(this.time(verified.expiresTs)));
    this.setStatus("");
  }

  private async deleteAccount(): Promise<void> {
    const verified = this.verified;
    if (verified === null) {
      return;
    }
    this.setStatus(this.words.deleting);
    await this.api.deactivate(verified.credential);
    this.verified = null;
    this.method = null;
    this.byId("intro").hidden = true;
    this.show("done");
    this.text("done-text", this.words.done(verified.userId));
    const apple = this.doc.getElementById("done-apple");
    if (apple !== null) {
      apple.hidden = !this.atProvider;
    }
    this.setStatus("");
  }

  /** Back to the start, with nothing verified. */
  private reset(): void {
    this.verified = null;
    this.reauthId = null;
    this.forgetCode();
    this.method = null;
    this.hideChooser(false);
    this.show(null);
    for (const method of ["email", "phone", "google", "apple", "key"]) {
      this.doc.getElementById(`method-${method}`)?.setAttribute("aria-pressed", "false");
    }
    this.clearProblem();
    this.setStatus("");
  }

  // -- errors -------------------------------------------------------------------------

  /** Runs one action at a time; while it runs, the controls wait. */
  private run(stage: Stage, action: () => Promise<void>): void {
    if (this.busy) {
      return;
    }
    this.busy = true;
    this.clearProblem();
    this.setControls(false);
    this.idle = action()
      .catch((error: unknown) => this.fail(error, stage))
      .finally(() => {
        this.busy = false;
        this.setControls(true);
        if (this.next !== null) {
          this.input(this.next).focus();
          this.next = null;
        }
      });
  }

  private fail(error: unknown, stage: Stage): void {
    this.setStatus("");
    this.problem(this.explain(error, stage));
    if (!(error instanceof ApiError)) {
      return;
    }
    switch (error.errcode) {
      case USIR_AUTH_REAUTH_WRONG_ACCOUNT:
      case "M_USER_DEACTIVATED":
        // This verification is over: start again, with another method or address.
        this.reauthId = null;
        this.forgetCode();
        this.show(this.method);
        break;
      case USIR_AUTH_CODE_INVALID:
      case USIR_AUTH_CODE_EXPIRED:
        if (this.code !== null) {
          // It ran out while the page asked for the passphrase: back to get another.
          this.forgetCode();
          this.show(this.method, "code");
        }
        break;
      case USIR_AUTH_REAUTH_INVALID:
        this.reset();
        this.problem(this.explain(error, stage));
        break;
    }
  }

  explain(error: unknown, stage: Stage): string {
    const w = this.words;
    if (error instanceof NetworkError) {
      return w.network;
    }
    if (error instanceof ChallengeUnsupported) {
      return w.challengeUnsupported;
    }
    if (error instanceof SearchStopped) {
      return w.challengeFailed;
    }
    if (!(error instanceof ApiError)) {
      return w.unexpected(error instanceof UnexpectedAnswer ? "answer" : "page");
    }
    const wait = (name: string, fallback: number) => w.wait(error.count(name) ?? fallback);
    switch (error.errcode) {
      case USIR_AUTH_METHOD_DISABLED:
        return w.methodDisabled;
      case USIR_AUTH_CHALLENGE_REQUIRED:
      case USIR_AUTH_CHALLENGE_INVALID:
        return w.challengeFailed;
      case USIR_AUTH_DELIVERY_LIMIT_EXCEEDED:
        return w.deliveryLimit(wait("retry_in_ms", 60_000));
      case USIR_AUTH_DELIVERY_FAILED:
        return w.deliveryFailed;
      case USIR_AUTH_CODE_INVALID:
        return w.codeInvalid(error.count("attempts_left") ?? 0);
      case USIR_AUTH_CODE_EXPIRED:
        return w.codeExpired;
      case USIR_AUTH_LOGIN_GUARD_INVALID: {
        const ms = error.count("retry_in_ms") ?? 0;
        return ms === 0 ? w.guardInvalid : w.guardWait(w.wait(ms));
      }
      case USIR_AUTH_REAUTH_WRONG_ACCOUNT:
        return this.method === "email" || this.method === "phone"
          ? w.wrongAccount[this.method]
          : w.wrongAccount.provider;
      case USIR_AUTH_OIDC_TOKEN_INVALID:
      case USIR_AUTH_OIDC_NONCE_MISMATCH:
        return w.providerFailed;
      case USIR_AUTH_OWNS_COMMUNITIES:
        return w.ownsCommunities(
          error.count("count") ?? 1,
          this.time(this.verified?.expiresTs ?? this.env.now()),
        );
      case USIR_AUTH_REAUTH_INVALID:
        return w.credentialInvalid;
      case "M_USER_DEACTIVATED":
        return w.alreadyDeleted;
      case "M_LIMIT_EXCEEDED":
        return w.tooFast(wait("retry_after_ms", 10_000));
      case "M_INVALID_PARAM":
        if (stage === "start" && (this.method === "phone" || this.method === "email")) {
          return this.method === "phone" ? w.phoneRefused : w.emailRefused;
        }
        break;
    }
    return w.unexpected(error.errcode === "" ? `HTTP ${error.status}` : error.errcode);
  }

  // -- the page -----------------------------------------------------------------------

  private byId(id: string): HTMLElement {
    const found = this.doc.getElementById(id);
    if (found === null) {
      throw new Error(`the page has no #${id}`);
    }
    return found;
  }

  private input(id: string): HTMLInputElement {
    return this.byId(id) as HTMLInputElement;
  }

  private text(id: string, text: string): void {
    this.byId(id).textContent = text;
  }

  /** A button the page may lack: Google's or Apple's, on a build without them. */
  private on(id: string, stage: Stage, action: () => Promise<void>): void {
    this.doc.getElementById(id)?.addEventListener("click", () => this.run(stage, action));
  }

  private onEnter(field: string, button: string): void {
    this.byId(field).addEventListener("keydown", (event) => {
      if ((event as KeyboardEvent).key === "Enter") {
        event.preventDefault();
        (this.byId(button) as HTMLButtonElement).click();
      }
    });
  }

  /** Shows these panels and hides the others (Google's and Apple's may be missing). */
  private show(...panels: (Panel | null)[]): void {
    for (const panel of PANELS) {
      const section = this.doc.getElementById(panel);
      if (section !== null) {
        section.hidden = !panels.includes(panel);
      }
    }
    if (panels.includes("code")) {
      this.tick();
    }
  }

  private hideChooser(hidden: boolean): void {
    this.byId("choose").hidden = hidden;
  }

  private setStatus(text: string): void {
    this.text("status", text);
  }

  private problem(text: string): void {
    const problem = this.byId("problem");
    problem.textContent = text;
    problem.hidden = false;
  }

  private clearProblem(): void {
    const problem = this.byId("problem");
    problem.textContent = "";
    problem.hidden = true;
  }

  /** Every button and field waits while something runs. */
  private setControls(enabled: boolean): void {
    for (const control of this.doc.querySelectorAll("main button, main input")) {
      (control as HTMLButtonElement | HTMLInputElement).disabled = !enabled;
    }
    if (enabled) {
      this.tick();
    }
  }

  /** The resend button, which waits as long as the server said. */
  private tick(): void {
    clearTimeout(this.timer);
    const button = this.byId("code-resend") as HTMLButtonElement;
    const left = this.resendAt - this.env.now();
    if (left > 0) {
      button.disabled = true;
      button.textContent = this.words.resendIn(Math.ceil(left / 1000));
      this.timer = setTimeout(() => this.tick(), Math.min(1000, left));
      return;
    }
    button.disabled = this.busy;
    button.textContent = this.words.resend;
  }

  private time(ts: number): string {
    return new Date(ts).toLocaleTimeString(this.lang, { hour: "2-digit", minute: "2-digit" });
  }
}
