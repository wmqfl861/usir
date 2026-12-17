// SPDX-License-Identifier: AGPL-3.0-only
import { describe, expect, it } from "vitest";
import {
  bytesOf,
  type InviteCode,
  inviteState,
  parseValue,
  sizeDraft,
  sizeUnitOf,
  type Tunable,
  unitOf,
} from "../src/config.ts";

const GB = 1024 ** 3;

function tunable(fields: Partial<Tunable>): Tunable {
  return { value: 1, default: 1, type: "integer", description: "", ...fields };
}

function invite(fields: Partial<InviteCode>): InviteCode {
  return { v: 1, code: "K7QM-2XRA-9WEH", uses: 0, created_ts: 1, ...fields };
}

describe("inviteState", () => {
  it("tells a revoked code before an expired or used up one", () => {
    expect(inviteState(invite({ revoked: true, expires_ts: 5, max_uses: 1, uses: 1 }), 10)).toBe(
      "revoked",
    );
  });

  it("counts a code as expired from its expiry on", () => {
    expect(inviteState(invite({ expires_ts: 10 }), 9)).toBe("usable");
    expect(inviteState(invite({ expires_ts: 10 }), 10)).toBe("expired");
  });

  it("counts a code as used up once its uses reach the most it has", () => {
    expect(inviteState(invite({ max_uses: 3, uses: 2 }), 0)).toBe("usable");
    expect(inviteState(invite({ max_uses: 3, uses: 3 }), 0)).toBe("used_up");
    expect(inviteState(invite({ uses: 1_000 }), 0)).toBe("usable");
  });
});

describe("unitOf", () => {
  it.each([
    ["media.account_bytes", "bytes"],
    ["relay.max_file_mib", "mib"],
    ["auth.pow_memory_kib", "kib"],
    ["retention.dm_days", "days"],
    ["media.claim_ttl_s", "seconds"],
    ["auth.takeover_idle_minutes", "minutes"],
    ["retention.day_ms", "ms"],
    ["governance.low_tier_percent", "percent"],
  ])("reads %s as %s", (key, unit) => {
    expect(unitOf(key)).toBe(unit);
  });

  it.each([
    "common.messages_per_minute",
    "auth.pow_difficulty_key",
    "governance.reports_per_day",
    "auth.registration_email",
  ])("finds no unit in %s", (key) => {
    expect(unitOf(key)).toBeNull();
  });
});

describe("sizes", () => {
  it("writes a size in the largest unit that keeps it whole", () => {
    expect(sizeUnitOf(5 * GB)[0]).toBe("GB");
    expect(sizeUnitOf(3072)[0]).toBe("KB");
    expect(sizeUnitOf(1536)[0]).toBe("B");
    expect(sizeUnitOf(1000)[0]).toBe("B");
    expect(sizeUnitOf(0)[0]).toBe("B");
    expect(sizeDraft(5 * GB)).toBe("5 GB");
    expect(sizeDraft(10_000 * GB)).toBe("10000 GB");
    expect(sizeDraft(0)).toBe("0 B");
  });

  it("reads an amount and a unit as bytes, fractions included", () => {
    expect(bytesOf("5 GB")).toBe(String(5 * GB));
    expect(bytesOf("1.5 MB")).toBe(String(1.5 * 1024 ** 2));
    expect(bytesOf(".5 KB")).toBe("512");
    expect(bytesOf(" 20MB ")).toBe(String(20 * 1024 ** 2));
    expect(bytesOf("0 B")).toBe("0");
  });

  it("leaves anything else to parseValue, which finds no number in it", () => {
    for (const typed of ["", " GB", "5 G", "-1 GB", "5 GB GB", "1e3 B"]) {
      expect(bytesOf(typed)).toBe(typed);
      expect(parseValue(tunable({ min: 0 }), bytesOf(typed))).toEqual({ problem: "type" });
    }
  });
});

describe("parseValue", () => {
  it("takes a boolean only for a boolean", () => {
    const toggle = tunable({ type: "boolean", value: false, default: false });
    expect(parseValue(toggle, true)).toEqual({ value: true });
    expect(parseValue(toggle, "true")).toEqual({ problem: "type" });
    expect(parseValue(tunable({}), true)).toEqual({ problem: "type" });
  });

  it("takes whole numbers for an integer, in its bounds", () => {
    const days = tunable({ min: 1, max: 3650 });
    expect(parseValue(days, " 90 ")).toEqual({ value: 90 });
    expect(parseValue(days, "1")).toEqual({ value: 1 });
    expect(parseValue(days, "3650")).toEqual({ value: 3650 });
    expect(parseValue(days, "0")).toEqual({ problem: "min" });
    expect(parseValue(days, "3651")).toEqual({ problem: "max" });
    for (const typed of ["", "1.5", "1e3", "0x10", "九十", "90 天", "9007199254740993"]) {
      expect(parseValue(days, typed)).toEqual({ problem: "type" });
    }
  });

  it("takes fractions for a number", () => {
    const share = tunable({ type: "number", value: 0.5, default: 0.5, min: 0, max: 1 });
    expect(parseValue(share, "0.25")).toEqual({ value: 0.25 });
    expect(parseValue(share, ".75")).toEqual({ value: 0.75 });
    expect(parseValue(share, "1")).toEqual({ value: 1 });
    expect(parseValue(share, "-0.5")).toEqual({ problem: "min" });
    expect(parseValue(share, "1.")).toEqual({ value: 1 });
    expect(parseValue(share, "abc")).toEqual({ problem: "type" });
  });

  it("takes only a listed choice for a string with choices", () => {
    const mode = tunable({ type: "string", value: "a", default: "a", choices: ["a", "b"] });
    expect(parseValue(mode, "b")).toEqual({ value: "b" });
    expect(parseValue(mode, "c")).toEqual({ problem: "choice" });
    expect(parseValue(tunable({ type: "string", value: "", default: "" }), "x")).toEqual({
      value: "x",
    });
  });
});
