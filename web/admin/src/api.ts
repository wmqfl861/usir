// SPDX-License-Identifier: AGPL-3.0-only
// Calls to /_usir/admin/v1 with the session cookie (contracts/http/admin-auth.yaml and
// admin-governance.yaml). The browser holds nothing else: no Matrix access token, no
// copy of the cookie, which is HttpOnly. Writes carry Content-Type application/json,
// which the module requires of every POST, PUT and PATCH. Nothing here logs a response.

import { HTTP_ADMIN_V1 } from "../../shared/constants.ts";

export type Fetch = (input: string, init: RequestInit) => Promise<Response>;

/** An answer other than 2xx: the Matrix error format, with the USIR_ code's parameters. */
export class ApiError extends Error {
  readonly status: number;
  readonly errcode: string;
  readonly params: Readonly<Record<string, unknown>>;

  constructor(status: number, errcode: string, params: Record<string, unknown> = {}) {
    super(`${status} ${errcode}`);
    this.name = "ApiError";
    this.status = status;
    this.errcode = errcode;
    this.params = params;
  }

  /** The session is missing, expired or ended: a new login link is needed. */
  get needsLogin(): boolean {
    return this.status === 401;
  }
}

export type Method = "GET" | "POST" | "PUT" | "PATCH" | "DELETE";

/** An answer that is a file (viewMedia). */
export interface FileAnswer {
  bytes: Uint8Array<ArrayBuffer>;
  /** The report the module kept it for; null when it is the file as it is now. */
  keptFor: string | null;
}

export class AdminApi {
  readonly #fetch: Fetch;
  #ahead = 0;

  constructor(fetcher: Fetch) {
    this.#fetch = fetcher;
  }

  /** How many milliseconds the server's clock is ahead of this computer's: 0 as long as they
   * may well agree, by what its answers say. */
  get ahead(): number {
    return this.#ahead;
  }

  /** The time by the server's clock, for all that it gives an end. */
  now(): number {
    return Date.now() + this.#ahead;
  }

  async call<T>(method: Method, path: string, body?: unknown): Promise<T> {
    return (await readJson(await this.#send(method, path, body))) as T;
  }

  /** An answer that is a file; an aborted ``signal`` ends the transfer. */
  async file(path: string, body: unknown, signal: AbortSignal): Promise<FileAnswer> {
    const response = await this.#send("POST", path, body, signal);
    try {
      return {
        bytes: new Uint8Array(await response.arrayBuffer()),
        keptFor: response.headers.get("Usir-Kept-For-Report"),
      };
    } catch {
      throw new ApiError(0, "NETWORK"); // it broke off
    }
  }

  async #send(
    method: Method,
    path: string,
    body: unknown,
    signal?: AbortSignal,
  ): Promise<Response> {
    const init: RequestInit = {
      method,
      credentials: "same-origin",
      cache: "no-store",
      redirect: "error",
      headers: { Accept: signal === undefined ? "application/json" : "*/*" },
    };
    if (signal !== undefined) {
      init.signal = signal;
    }
    if (body !== undefined || (method !== "GET" && method !== "DELETE")) {
      init.headers = { ...init.headers, "Content-Type": "application/json" };
      init.body = JSON.stringify(body ?? { v: 1 });
    }
    const asked = Date.now();
    let response: Response;
    try {
      response = await this.#fetch(HTTP_ADMIN_V1 + path, init);
    } catch {
      throw new ApiError(0, "NETWORK");
    }
    this.#compare(response.headers.get("Date"), asked);
    if (!response.ok) {
      const { errcode, error: _message, ...params } = await readJson(response);
      throw new ApiError(
        response.status,
        typeof errcode === "string" ? errcode : "M_UNKNOWN",
        params,
      );
    }
    return response;
  }

  /** Compares the clocks by the ``date`` of an answer: the server had it, in whole seconds,
   * at some time between the one when this computer ``asked`` and now. */
  #compare(date: string | null, asked: number): void {
    const from = Date.parse(date ?? "");
    if (!Number.isNaN(from)) {
      this.#ahead = Math.min(Math.max(this.#ahead, from - Date.now()), from + 1000 - asked);
    }
  }
}

/** The JSON object of an answer; {} for an empty body, a non-object or broken JSON. */
export async function readJson(response: Response): Promise<Record<string, unknown>> {
  const text = await response.text();
  if (!text) {
    return {};
  }
  try {
    const parsed: unknown = JSON.parse(text);
    return typeof parsed === "object" && parsed !== null && !Array.isArray(parsed)
      ? (parsed as Record<string, unknown>)
      : {};
  } catch {
    return {};
  }
}

/** A path segment: user IDs, room IDs and entries carry characters such as "@", ":" and "!". */
export function segment(value: string): string {
  return encodeURIComponent(value);
}
