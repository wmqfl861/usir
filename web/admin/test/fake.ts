// SPDX-License-Identifier: AGPL-3.0-only
// A stand-in for the admin API: answers by method and path, and records the calls. An
// answer's body goes out as JSON, or as it is when it is bytes.

import type { Fetch } from "../src/api.ts";

export interface Recorded {
  method: string;
  url: string;
  init: RequestInit;
  body: unknown;
}

interface Given {
  status: number;
  body?: unknown;
  headers?: Record<string, string>;
}

type Answer = Given | (() => never);

export class FakeServer {
  readonly calls: Recorded[] = [];
  readonly #answers = new Map<string, Answer>();
  readonly #queued = new Map<string, Answer[]>();
  readonly #held = new Map<string, Promise<void>>();
  /** The time on its clock, which then comes with every answer. */
  now: (() => number) | null = null;

  answer(
    method: string,
    path: string,
    status: number,
    body?: unknown,
    headers: Record<string, string> = {},
  ): void {
    this.#answers.set(`${method} ${path}`, { status, body, headers });
  }

  /** Answers the next calls in turn, before the fixed answer of `answer`. */
  queue(method: string, path: string, ...answers: Given[]): void {
    this.#queued.set(`${method} ${path}`, [
      ...(this.#queued.get(`${method} ${path}`) ?? []),
      ...answers,
    ]);
  }

  /** The calls to one method and path (or URL). */
  callsTo(method: string, path: string): Recorded[] {
    return this.calls.filter((c) => c.method === method && c.url === path);
  }

  failNetwork(method: string, path: string): void {
    this.#answers.set(`${method} ${path}`, () => {
      throw new TypeError("network down");
    });
  }

  /** Keeps the answers to these calls back until the function that it gives is called. */
  hold(method: string, path: string): () => void {
    let letGo = () => {};
    const held = new Promise<void>((done) => {
      letGo = done;
    });
    this.#held.set(`${method} ${path}`, held);
    return letGo;
  }

  readonly fetch: Fetch = async (url, init) => {
    const method = init.method ?? "GET";
    const body = typeof init.body === "string" ? JSON.parse(init.body) : undefined;
    this.calls.push({ method, url, init, body });
    await this.#held.get(`${method} ${url}`);
    const answer =
      this.#queued.get(`${method} ${url}`)?.shift() ?? this.#answers.get(`${method} ${url}`);
    if (answer === undefined) {
      return new Response(JSON.stringify({ errcode: "M_UNRECOGNIZED" }), { status: 404 });
    }
    if (typeof answer === "function") {
      return answer();
    }
    const date = this.now && { Date: new Date(this.now()).toUTCString() };
    const { status, body: payload } = answer;
    const headers = { ...date, ...answer.headers };
    if (payload instanceof Uint8Array) {
      return new Response(payload as Uint8Array<ArrayBuffer>, { status, headers });
    }
    const json = payload === undefined ? "" : JSON.stringify(payload);
    return new Response(json, { status, headers });
  };
}
