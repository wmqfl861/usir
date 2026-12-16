// SPDX-License-Identifier: AGPL-3.0-only
// A stand-in for the admin API: answers by method and path, and records the calls.

import type { Fetch } from "../src/api.ts";

export interface Recorded {
  method: string;
  url: string;
  init: RequestInit;
  body: unknown;
}

type Answer = { status: number; body?: unknown } | (() => never);

export class FakeServer {
  readonly calls: Recorded[] = [];
  readonly #answers = new Map<string, Answer>();

  answer(method: string, path: string, status: number, body?: unknown): void {
    this.#answers.set(`${method} ${path}`, { status, body });
  }

  failNetwork(method: string, path: string): void {
    this.#answers.set(`${method} ${path}`, () => {
      throw new TypeError("network down");
    });
  }

  readonly fetch: Fetch = async (url, init) => {
    const method = init.method ?? "GET";
    const body = typeof init.body === "string" ? JSON.parse(init.body) : undefined;
    this.calls.push({ method, url, init, body });
    const answer = this.#answers.get(`${method} ${url}`);
    if (answer === undefined) {
      return new Response(JSON.stringify({ errcode: "M_UNRECOGNIZED" }), { status: 404 });
    }
    if (typeof answer === "function") {
      answer();
    }
    const { status, body: payload } = answer as { status: number; body?: unknown };
    return new Response(payload === undefined ? "" : JSON.stringify(payload), { status });
  };
}
