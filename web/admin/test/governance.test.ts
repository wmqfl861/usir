// SPDX-License-Identifier: AGPL-3.0-only
// The checks the governance pages make before they send anything, against the patterns of
// common.yaml and admin-governance.yaml, and how sizes are written.
import { describe, expect, it } from "vitest";
import {
  asServerName,
  blockedServerEntry,
  parseMxc,
  validRoomId,
  validUserId,
} from "../src/governance.ts";
import { formatSize } from "../src/strings.ts";

describe("account IDs", () => {
  it.each([
    "@alice:hs1.usir.test",
    "@k0123456789abcdefghijklmnopqrstuv:usir.example",
    "@a.b_c=d/e+f-g:hs1.usir.test:8448",
    "@x:[2001:db8::1]",
    "@x:127.0.0.1",
  ])("takes %s", (id) => {
    expect(validUserId(id)).toBe(true);
  });

  it.each([
    "alice:hs1.usir.test",
    "@Alice:hs1.usir.test",
    "@alice",
    "@alice:",
    "@al ice:hs1.usir.test",
    "@alice:hs1.usir.test:123456",
    "@alice:hs1_usir.test",
    "@alice:HS1.usir.test",
    "@x:[2001:DB8::1]",
    `@${"a".repeat(250)}:hs1.usir.test`,
  ])("refuses %s", (id) => {
    expect(validUserId(id)).toBe(false);
  });
});

describe("room IDs", () => {
  it("takes room version 12 IDs and older ones with a server name", () => {
    expect(validRoomId(`!${"A".repeat(43)}`)).toBe(true);
    expect(validRoomId("!abc:hs1.usir.test")).toBe(true);
  });

  it.each(["#general:hs1.usir.test", "!", "! abc", "!abc\n", `!${"a".repeat(255)}`])(
    "refuses %j",
    (id) => {
      expect(validRoomId(id)).toBe(false);
    },
  );
});

describe("server names", () => {
  it("are kept in lower case, without the spaces around them", () => {
    expect(asServerName(" Spam.Example:8448 ")).toBe("spam.example:8448");
    expect(asServerName("[2001:DB8::1]:8448")).toBe("[2001:db8::1]:8448");
    expect(asServerName("127.0.0.1")).toBe("127.0.0.1");
    expect(asServerName("X".repeat(255))).toBe("x".repeat(255));
  });

  it.each(["", "not a server!", "*.example", "a_b.example", "a.example:", "x".repeat(256)])(
    "are not %j",
    (value) => {
      expect(asServerName(value)).toBeNull();
    },
  );
});

describe("entries of the list of blocked servers", () => {
  it("are kept in lower case, without the spaces around them", () => {
    expect(blockedServerEntry(" Spam.Example ")).toBe("spam.example");
    expect(blockedServerEntry("*.Spam.Example")).toBe("*.spam.example");
    expect(blockedServerEntry("[2001:DB8::1]")).toBe("[2001:db8::1]");
  });

  it.each(["spam.example:8448", "*.", "*", "a.*.example", "spam example", "", "x".repeat(256)])(
    "are not %j",
    (value) => {
      expect(blockedServerEntry(value)).toBeNull();
    },
  );
});

describe("mxc addresses", () => {
  it("give the server name and the media ID", () => {
    expect(parseMxc("mxc://hs1.usir.test:8448/AbC_-9")).toEqual({
      serverName: "hs1.usir.test:8448",
      mediaId: "AbC_-9",
    });
    expect(parseMxc("mxc://[2001:db8::1]/x")).toEqual({
      serverName: "[2001:db8::1]",
      mediaId: "x",
    });
  });

  it("keep the capitals of the server name: Synapse has the file under that very name", () => {
    expect(parseMxc("mxc://Spam.Example/abc")).toEqual({
      serverName: "Spam.Example",
      mediaId: "abc",
    });
  });

  it("can be longer than 255 characters: a server's name alone can have nearly that many", () => {
    const serverName = `${"a.".repeat(120)}example`;
    expect(parseMxc(`mxc://${serverName}/abcdefghijklmnop`)).toEqual({
      serverName,
      mediaId: "abcdefghijklmnop",
    });
  });

  it.each([
    " mxc://hs1.usir.test/abc",
    "mxc://hs1.usir.test/abc\n",
    "MXC://hs1.usir.test/abc",
    "mxc://hs1.usir.test/",
    "mxc://hs1.usir.test/a/b",
    "mxc://hs1.usir.test/a%2Fb",
    "mxc://hs1.usir.test/a.b",
    "mxc://hs1 usir/abc",
    "mxc:///abc",
    "mxc://hs1.usir.test/abc?x",
    `mxc://hs1.usir.test/${"a".repeat(256)}`,
    `mxc://${"a".repeat(256)}/abc`,
  ])("are not %j", (value) => {
    expect(parseMxc(value)).toBeNull();
  });
});

describe("sizes", () => {
  it.each([
    [0, "0 B"],
    [1023, "1023 B"],
    [1024, "1.0 KB"],
    [10 * 1024, "10 KB"],
    [2_400_000, "2.3 MB"],
    [5 * 1024 ** 3, "5.0 GB"],
    [3 * 1024 ** 5, "3072 TB"],
  ])("writes %d as %s", (bytes, text) => {
    expect(formatSize(bytes)).toBe(text);
  });
});
