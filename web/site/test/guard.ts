// SPDX-License-Identifier: AGPL-3.0-only
// Every way a page's script could send something or write it down, replaced by a
// recorder that refuses: fetch, XMLHttpRequest, WebSocket, EventSource, sendBeacon,
// images, web storage and the console. A test calls watch() first and expects
// sent() and logged() to be empty at the end.

import { vi } from "vitest";

export interface Watch {
  sent: string[];
  logged: string[];
}

export function watch(): Watch {
  const seen: Watch = { sent: [], logged: [] };
  const refuse = (what: string) =>
    function refused(...args: unknown[]): never {
      seen.sent.push(`${what} ${args.map(String).join(" ")}`);
      throw new Error(`${what} is not allowed`);
    };
  vi.stubGlobal("fetch", refuse("fetch"));
  vi.stubGlobal("XMLHttpRequest", refuse("XMLHttpRequest"));
  vi.stubGlobal("WebSocket", refuse("WebSocket"));
  vi.stubGlobal("EventSource", refuse("EventSource"));
  vi.stubGlobal("Image", refuse("Image"));
  vi.spyOn(navigator, "sendBeacon").mockImplementation(refuse("sendBeacon"));
  for (const storage of [localStorage, sessionStorage]) {
    vi.spyOn(storage, "setItem").mockImplementation(refuse("storage"));
  }
  for (const level of ["log", "info", "warn", "error", "debug"] as const) {
    vi.spyOn(console, level).mockImplementation((...args: unknown[]) => {
      seen.logged.push(`${level} ${args.map(String).join(" ")}`);
    });
  }
  return seen;
}
