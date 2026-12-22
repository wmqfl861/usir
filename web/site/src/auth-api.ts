// SPDX-License-Identifier: AGPL-3.0-only
// The account deletion page's calls to the server's auth API, the ones that need no
// login (contracts/http/client-auth.yaml): a challenge, reauth/start, reauth/verify and
// deactivate. JSON in and out, and nothing else: no cookies, no referrer, no cache, no
// redirects. The server's own error text is for debugging and is never shown.

import { HTTP_CLIENT_V1 } from "../../shared/constants.ts";
import type { ChallengeParams } from "./pow.ts";

/** The four usual methods; a key identity is only ever deleted in the app. */
export type Method = "email" | "phone" | "google" | "apple";

export type Json = Readonly<Record<string, unknown>>;

/** The server refused, with this HTTP status and Matrix-style errcode. */
export class ApiError extends Error {
  override name = "ApiError";
  readonly status: number;
  readonly errcode: string;
  readonly body: Json;
  constructor(status: number, errcode: string, body: Json) {
    super(errcode === "" ? `HTTP ${status}` : errcode);
    this.status = status;
    this.errcode = errcode;
    this.body = body;
  }

  /** A whole number the error carries, such as attempts_left or retry_in_ms. */
  count(name: string): number | undefined {
    const value = this.body[name];
    return Number.isSafeInteger(value) && (value as number) >= 0 ? (value as number) : undefined;
  }
}

/** No answer at all: the network, or a server that does not let this page in. */
export class NetworkError extends Error {
  override name = "NetworkError";
}

/** An answer that is not what the contract says. */
export class UnexpectedAnswer extends Error {
  override name = "UnexpectedAnswer";
}

export type Fetch = (url: string, init: RequestInit) => Promise<Response>;

export interface Challenge {
  challengeId: string;
  params: ChallengeParams;
  expiresTs: number;
}

export interface Started {
  reauthId: string;
  expiresTs: number;
  resendAfterMs: number;
}

export interface Verified {
  credential: string;
  userId: string;
  expiresTs: number;
}

function isObject(value: unknown): value is Json {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function text(body: Json, name: string): string {
  const value = body[name];
  if (typeof value !== "string" || value === "") {
    throw new UnexpectedAnswer(`no ${name}`);
  }
  return value;
}

function whole(body: Json, name: string, fallback?: number): number {
  const value = body[name];
  if (value === undefined && fallback !== undefined) {
    return fallback;
  }
  if (!Number.isSafeInteger(value) || (value as number) < 0) {
    throw new UnexpectedAnswer(`no ${name}`);
  }
  return value as number;
}

export class AuthApi {
  private readonly base: string;
  private readonly fetch: Fetch;

  /** `origin` is the server's client API, such as https://usir.example. */
  constructor(origin: string, fetch: Fetch) {
    this.base = `${origin}${HTTP_CLIENT_V1}/auth`;
    this.fetch = fetch;
  }

  async post(path: string, body: Json): Promise<Json> {
    let response: Response;
    try {
      response = await this.fetch(`${this.base}/${path}`, {
        method: "POST",
        mode: "cors",
        credentials: "omit",
        cache: "no-store",
        redirect: "error",
        referrerPolicy: "no-referrer",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(body),
      });
    } catch {
      throw new NetworkError("no answer");
    }
    let answer: unknown = null;
    try {
      answer = await response.json();
    } catch {
      // Not JSON: told apart below.
    }
    if (!response.ok) {
      const fields = isObject(answer) ? answer : {};
      const errcode = typeof fields.errcode === "string" ? fields.errcode : "";
      throw new ApiError(response.status, errcode, fields);
    }
    if (!isObject(answer)) {
      throw new UnexpectedAnswer("not a JSON object");
    }
    return answer;
  }

  /** POST /auth/challenge: a proof of work, before a code is sent. */
  async challenge(method: "email" | "phone"): Promise<Challenge> {
    const body = await this.post("challenge", { v: 1, method });
    const params = body.params;
    if (body.alg !== "argon2id" || !isObject(params)) {
      throw new UnexpectedAnswer("not an argon2id challenge");
    }
    return {
      challengeId: text(body, "challenge_id"),
      params: params as unknown as ChallengeParams,
      expiresTs: whole(body, "expires_ts"),
    };
  }

  /**
   * POST /auth/reauth/start with purpose deactivate and no account: the server finds it
   * from the address, the number or the Google or Apple account.
   */
  async startReauth(
    method: Method,
    code?: { address: string; challengeId: string; solution: string },
  ): Promise<Started> {
    const body = await this.post("reauth/start", {
      v: 1,
      purpose: "deactivate",
      method,
      ...(code === undefined
        ? {}
        : {
            address: code.address,
            challenge: { challenge_id: code.challengeId, solution: code.solution },
          }),
    });
    return {
      reauthId: text(body, "reauth_id"),
      expiresTs: whole(body, "expires_ts"),
      resendAfterMs: whole(body, "resend_after_ms", 0),
    };
  }

  /**
   * POST /auth/reauth/verify with the code, and the login passphrase of an account that
   * has one, or with the identity token.
   */
  async verifyReauth(
    reauthId: string,
    proof: { code: string; loginGuard?: string } | { idToken: string },
  ): Promise<Verified> {
    const body = await this.post("reauth/verify", {
      v: 1,
      reauth_id: reauthId,
      ...("code" in proof ? { code: proof.code } : { id_token: proof.idToken }),
      ...("loginGuard" in proof ? { login_guard: proof.loginGuard } : {}),
    });
    return {
      credential: text(body, "credential"),
      userId: text(body, "user_id"),
      expiresTs: whole(body, "expires_ts"),
    };
  }

  /** POST /auth/deactivate with the credential. */
  async deactivate(credential: string): Promise<void> {
    await this.post("deactivate", { v: 1, credential });
  }
}
