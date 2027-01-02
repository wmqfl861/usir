// SPDX-License-Identifier: AGPL-3.0-only
// The sender of a message writes all of it, so any part may be of any kind. Whatever it
// is, the operator gets to see the report: made up at random, and the same ones each time.
import { render } from "preact";
import { afterEach, beforeEach, expect, it } from "vitest";
import { AdminApi } from "../src/api.ts";
import { type EvidenceItem, EvidenceList } from "../src/evidence.tsx";
import { FakeServer } from "./fake.ts";

/** mulberry32: the same numbers for the same seed. */
function numbers(seed: number): () => number {
  let state = seed;
  return () => {
    state = (state + 0x6d2b79f5) >>> 0;
    let t = state;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 2 ** 32;
  };
}

/** What the page looks at in a message, and names that every object has already. */
const KEYS = [
  ...["body", "msgtype", "filename", "url", "file", "info", "avatar_url", "mimetype", "size"],
  ...["thumbnail_file", "thumbnail_url", "thumbnail_info", "key", "k", "iv", "hashes", "sha256"],
  ...["m.new_content", "m.relates_to", "rel_type", "event_id", "format", "formatted_body"],
  ...["__proto__", "constructor", "toString", "length", "0", ""],
];
const VALUES: unknown[] = [
  ...[null, true, false, 0, -1, 0.5, 2 ** 53 - 1, -(2 ** 53), 1e308, 8_640_000_000_000_001],
  ...[
    "",
    " ",
    "你好",
    "m.image",
    "m.replace",
    "$event",
    "image/png",
    "A".repeat(43),
    "=".repeat(9),
  ],
  ...["mxc://hs2.usir.test/Picture", "mxc://", "mxc:///", "mxc://a/b/c", "https://example.org/"],
  ...["\ud800", "\udfff\ud800", "\u0000", "\u202e\u2066", "\u200b".repeat(99), "x".repeat(70_000)],
  ...["<img src=x onerror=alert(1)>", "👩‍👩‍👧‍👦", "e\u0301".repeat(500), "javascript:alert(1)"],
];

let root: HTMLElement;

beforeEach(() => {
  root = document.createElement("div");
  document.body.append(root);
});

afterEach(() => {
  render(null, root);
  root.remove();
});

it("shows a report whatever its messages say", () => {
  const server = new FakeServer();
  const random = numbers(20_261_230);
  const pick = <T,>(from: readonly T[]): T => from[Math.floor(random() * from.length)] as T;
  const value = (depth: number): unknown => {
    const kind = random();
    if (depth === 0 || kind < 0.5) {
      return pick(VALUES);
    }
    return kind < 0.6 ? Array.from({ length: 3 }, () => value(depth - 1)) : content(depth - 1);
  };
  /** As it comes from the network: a key like "__proto__" is one like any other. */
  const content = (depth: number): Record<string, unknown> => {
    const fields = Array.from({ length: Math.floor(random() * 9) }, () => [
      pick(KEYS),
      value(depth),
    ]);
    const text = fields.map(([k, v]) => `${JSON.stringify(k)}:${JSON.stringify(v)}`).join(",");
    return JSON.parse(`{${text}}`) as Record<string, unknown>;
  };
  for (let i = 0; i < 300; i += 1) {
    const evidence: EvidenceItem[] = [
      { type: pick(["megolm", "room", "direct"]), status: "verified", content: content(4) },
      { type: "room", status: "unverified", content: { body: `after ${i}` } },
    ];
    render(
      <EvidenceList
        key={i}
        evidence={evidence}
        open
        api={new AdminApi(server.fetch)}
        onSessionEnded={() => {}}
        reportId={null}
        from={null}
      />,
      root,
    );
    expect(root.textContent, JSON.stringify(evidence[0])).toContain(`after ${i}`);
  }
  expect(root.querySelector("img, script, iframe")).toBeNull();
  expect(server.calls).toEqual([]);
}, 20_000); // 300 pages: some seconds on a busy machine
