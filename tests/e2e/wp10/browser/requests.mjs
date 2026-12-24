// SPDX-License-Identifier: AGPL-3.0-only
// What a page asks for while a browser check works in it, and when it has its answers.

const WAIT_MS = 15_000;
/** A page that has every answer and has asked for nothing for this long is idle. */
const IDLE_MS = 200;

/** Of each page that is recorded: how to wait until it is idle. */
const waits = new WeakMap();

/**
 * Records a page's requests from now on, in order: method, origin, path (never the query,
 * which could hold a secret), the body of a PATCH, whether the browser stopped the request,
 * and the headers that the checks look at, null where the request has none. An address
 * below blob: is the page's own memory, not a request.
 *
 * Playwright knows the headers a moment after the request. Until then they are undefined,
 * so that a check that expects null cannot pass too early; it can fail too early, so call
 * ``idle`` before it.
 */
export function recordRequests(page) {
  const requests = [];
  const unanswered = new Map();
  const headers = [];
  let changed = 0;

  page.on("request", (r) => {
    const url = new URL(r.url());
    if (url.protocol === "blob:") return;
    const entry = { method: r.method(), origin: url.origin, path: url.pathname, failed: false };
    if (entry.method === "PATCH") entry.body = r.postDataJSON();
    requests.push(entry);
    unanswered.set(r, entry);
    changed = Date.now();
    headers.push(
      r.allHeaders().then((all) => {
        entry.authorization = all.authorization ?? null;
        entry.cookie = all.cookie ?? null;
        entry.referer = all.referer ?? null;
      }),
    );
  });
  page.on("requestfinished", (r) => {
    if (unanswered.delete(r)) changed = Date.now();
  });
  page.on("requestfailed", (r) => {
    const entry = unanswered.get(r);
    if (entry === undefined) return;
    entry.failed = true;
    unanswered.delete(r);
    changed = Date.now();
  });

  waits.set(page, async () => {
    const start = Date.now();
    changed = start; // what was clicked last may not have asked for anything yet
    while (unanswered.size > 0 || Date.now() - changed < IDLE_MS) {
      if (Date.now() - start > WAIT_MS) {
        const open = [...unanswered.values()].map((r) => `${r.method} ${r.path}`);
        throw new Error(`the page did not get idle; without an answer: ${open.join(", ")}`);
      }
      await new Promise((done) => setTimeout(done, 20));
    }
    await Promise.all(headers);
  });
  return requests;
}

/**
 * Waits until a recorded page has its answers and asks for nothing more. Not Playwright's
 * ``networkidle``: once a page has loaded, that is true for good, whatever it asks for later.
 */
export async function idle(page) {
  await waits.get(page)();
}
