// SPDX-License-Identifier: AGPL-3.0-only
// The directory's admin API (contracts/http/directory.yaml, /admin/v1), which only the
// official server's backend uses (docs/adr/0007-admin-console.md, point 6). The browser
// calls the directory itself, with a short-lived assertion that the module signs for
// this backend session: POST /_usir/admin/v1/directory_assertion (admin-governance.yaml).
// A server without the directory key answers that with 404, and then this backend has
// no directory pages.
//
// The assertion stays in memory and goes in the Authorization header. No cookie goes to
// the directory (credentials "omit"), and no referrer. The assertion is renewed a minute
// before it expires, and once more when the directory answers 401. Nothing here logs.

import { USIR_DIRECTORY_CHANGED } from "../../shared/error_codes.ts";
import { type AdminApi, ApiError, type Fetch, type Method, readJson } from "./api.ts";
import type { Told } from "./governance.ts";

/** Renew this long before the assertion expires: clocks differ, requests take time. */
export const RENEW_BEFORE_MS = 60_000;
const ASSERTION_RE = /^[A-Za-z0-9_-]{1,2048}$/;
/** directory_url as admin-governance.yaml writes it. */
const DIRECTORY_URL_RE =
  /^https?:\/\/[a-z0-9]([a-z0-9.-]*[a-z0-9])?(:[0-9]{1,5})?(\/[A-Za-z0-9._~-]+)*$/;

/** An answer of the directory other than 2xx. Never means that the backend session ended. */
export class DirectoryError extends ApiError {
  constructor(status: number, errcode: string, params: Record<string, unknown> = {}) {
    super(status, errcode, params);
    this.name = "DirectoryError";
  }

  override get needsLogin(): boolean {
    return false;
  }

  /** This backend has no directory: the server has no directory key. */
  get noDirectory(): boolean {
    return this.status === 404 && this.errcode === NO_DIRECTORY;
  }
}

const NO_DIRECTORY = "USIR_NO_DIRECTORY";

/** Whether nothing was done because it is another by now than what the operator had read. */
export function isOutdated(error: unknown): boolean {
  return error instanceof DirectoryError && error.errcode === USIR_DIRECTORY_CHANGED;
}

export type ListingStatus =
  "pending" | "listed" | "review" | "delisted" | "unreachable" | "removed" | "rejected_server";

export const LISTING_STATUSES: readonly ListingStatus[] = [
  "pending",
  "listed",
  "review",
  "delisted",
  "unreachable",
  "removed",
  "rejected_server",
];

/** The community card as the directory last pulled it (common.yaml CommunityCard). */
export interface Card {
  server_name: string;
  space_id: string;
  name: string;
  description?: string;
  category: string;
  tags: string[];
  lang: string;
  join_mode: "open" | "approval";
  member_count: number;
  updated_ts: number;
}

export interface ListingEntry {
  server_name: string;
  space_id: string;
  status: ListingStatus;
  card?: Card;
  review_reason?: string;
  last_error?: string;
  note?: string;
  /** Of one that an operator took off: what its owner is told, if anything, and since when
   * the community's server knows it. */
  told?: Told;
  heard_ts?: number;
  approved?: boolean;
  submitted_ts: number;
  status_ts: number;
  last_ok_ts?: number;
  unreachable_since_ts?: number;
  /** What was read, for a decision about it; none from a directory of an older version. */
  revision?: string;
}

export interface Evidence {
  type: "megolm" | "room" | "direct";
  status: "verified" | "failed" | "not_found" | "unverified";
  verified_by?: string;
  event_id?: string;
  sender?: string;
  origin_server_ts?: number;
  event_type?: string;
  content?: Record<string, unknown>;
  failure?: string;
}

export interface HandedOverReport {
  report_id: string;
  from_server: string;
  created_ts: number;
  target:
    | { kind: "community"; community: { server_name: string; space_id: string } }
    | { kind: "dm"; room_id: string; user_id: string };
  reason: string;
  comment?: string;
  listed?: boolean;
  evidence: Evidence[];
}

export interface DirectoryReport {
  id: string;
  from_server: string;
  report: HandedOverReport;
  listing?: ListingEntry;
  received_ts: number;
  state: "open" | "resolved";
  note?: string;
  revision?: string;
}

/** One change that an operator made in the directory. */
export interface DirectoryAction {
  action_id: string;
  ts: number;
  /** The session of the backend, by a number that names no one. */
  session_id: string;
  action: string;
  target: string;
}

export interface Page<T> {
  v: 1;
  items: T[];
  next_cursor?: string;
}

/** One of the directory's queues: how much is in it, and when the newest of it came there. */
export interface WaitingQueue {
  count: number;
  newest_ts?: number;
}

/** What waits for an operator in the directory: communities to review, open reports, and
 * those of the reports about harm to minors. */
export interface DirectoryWaiting {
  v: 1;
  review: WaitingQueue;
  reports: WaitingQueue;
  reports_minors: WaitingQueue;
}

export interface StringList {
  v: 1;
  items: string[];
  revision?: string;
}

export interface Category {
  key: string;
  names: Record<string, string>;
}

export interface Categories {
  v: 1;
  version: number;
  categories: Category[];
}

interface Assertion {
  token: string;
  expiresTs: number;
  url: string;
}

export class DirectoryApi {
  readonly #admin: AdminApi;
  readonly #fetch: Fetch;
  readonly #now: () => number;
  #assertion: Assertion | null = null;
  #absent = false;
  #renewing: Promise<Assertion | null> | null = null;

  constructor(admin: AdminApi, fetcher: Fetch, now: () => number = Date.now) {
    this.#admin = admin;
    this.#fetch = fetcher;
    this.#now = now;
  }

  /**
   * Whether this backend manages the directory, which takes an assertion: false on every
   * server but the official one. Errors of the backend (an ended session: needsLogin)
   * and of the network are thrown.
   */
  async available(): Promise<boolean> {
    if (this.#absent) {
      return false;
    }
    return (await this.#valid(false)) !== null;
  }

  async call<T>(method: Method, path: string, body?: unknown): Promise<T> {
    let response = await this.#send(await this.#required(false), method, path, body);
    if (response.status === 401) {
      // The directory may have changed keys, or the clocks disagree: one new assertion.
      response = await this.#send(await this.#required(true), method, path, body);
    }
    const data = await readJson(response);
    if (!response.ok) {
      const { errcode, error: _message, ...params } = data;
      throw new DirectoryError(
        response.status,
        typeof errcode === "string" ? errcode : "M_UNKNOWN",
        params,
      );
    }
    return data as T;
  }

  /** Forgets the assertion, as when the backend session ends. */
  forget(): void {
    this.#assertion = null;
    this.#absent = false;
  }

  async #required(renew: boolean): Promise<Assertion> {
    const assertion = this.#absent ? null : await this.#valid(renew);
    if (assertion === null) {
      throw new DirectoryError(404, NO_DIRECTORY);
    }
    return assertion;
  }

  async #valid(renew: boolean): Promise<Assertion | null> {
    const held = this.#assertion;
    if (!renew && held !== null && held.expiresTs - this.#now() > RENEW_BEFORE_MS) {
      return held;
    }
    if (this.#renewing === null) {
      this.#renewing = this.#renew().finally(() => {
        this.#renewing = null;
      });
    }
    return this.#renewing;
  }

  async #renew(): Promise<Assertion | null> {
    let body: Record<string, unknown>;
    try {
      body = await this.#admin.call("POST", "/directory_assertion", { v: 1 });
    } catch (error) {
      if (error instanceof ApiError && error.status === 404) {
        this.#assertion = null;
        this.#absent = true;
        return null;
      }
      throw error;
    }
    const { assertion, expires_ts: expiresTs, directory_url: url } = body;
    if (
      typeof assertion !== "string" ||
      !ASSERTION_RE.test(assertion) ||
      typeof expiresTs !== "number" ||
      typeof url !== "string" ||
      !DIRECTORY_URL_RE.test(url)
    ) {
      throw new ApiError(502, "M_UNKNOWN");
    }
    this.#assertion = { token: assertion, expiresTs, url };
    this.#absent = false;
    return this.#assertion;
  }

  async #send(
    assertion: Assertion,
    method: Method,
    path: string,
    body: unknown,
  ): Promise<Response> {
    const headers: Record<string, string> = {
      Accept: "application/json",
      Authorization: `Bearer ${assertion.token}`,
    };
    const init: RequestInit = {
      method,
      mode: "cors",
      credentials: "omit",
      cache: "no-store",
      redirect: "error",
      referrerPolicy: "no-referrer",
      headers,
    };
    if (method !== "GET") {
      headers["Content-Type"] = "application/json";
      init.body = JSON.stringify(body ?? { v: 1 });
    }
    try {
      return await this.#fetch(`${assertion.url}/admin/v1${path}`, init);
    } catch {
      throw new DirectoryError(0, "NETWORK");
    }
  }
}
