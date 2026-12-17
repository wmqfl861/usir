// SPDX-License-Identifier: AGPL-3.0-only
// What the announcements page works out by itself: the order, lengths and size as the
// module counts them, and the body it sends.
import { describe, expect, it } from "vitest";
import {
  type Announcement,
  fieldsOf,
  lengthOf,
  newestFirst,
  sizeOf,
} from "../src/announcements.ts";

const A = "A".repeat(22);
const B = "B".repeat(22);

describe("the announcements", () => {
  it("come newest first, and by id within one millisecond", () => {
    const at = (id: string, ts: number): Announcement => ({ id, ts, body: id });
    expect(newestFirst([at(B, 1), at(A, 2), at("C".repeat(22), 2)]).map((a) => a.id)).toEqual([
      A,
      "C".repeat(22),
      B,
    ]);
  });

  it("count characters as code points, as the module does", () => {
    expect(lengthOf("停机📢a")).toBe(4);
    expect("停机📢a".length).toBe(5);
    expect(lengthOf("")).toBe(0);
  });

  it("measure what server_info carries, byte for byte as the module does", () => {
    // usir_synapse.governance.announcements.size_of gives 184 for the same two.
    const items: Announcement[] = [
      { id: A, ts: 1_765_000_000_000, title: "通知", body: '停\n📢 "引号"', lang: "zh" },
      { id: B, ts: 1_765_000_000_001, body: "<b>x</b>\t\\" },
    ];
    expect(sizeOf(items)).toBe(184);
    expect(sizeOf([])).toBe(2);
  });

  it("send a trimmed body, and leave an empty title or language out", () => {
    expect(fieldsOf("  ", "  停机维护\n ", "")).toEqual({ v: 1, body: "停机维护" });
    expect(fieldsOf(" 通知 ", "停机维护", "zh")).toEqual({
      v: 1,
      title: "通知",
      body: "停机维护",
      lang: "zh",
    });
    expect(fieldsOf("通知", " \n\t　", "en")).toBeNull();
  });
});
