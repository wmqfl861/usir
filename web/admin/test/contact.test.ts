// SPDX-License-Identifier: AGPL-3.0-only
// What the form of the contact sends: the form that admin-governance.yaml asks for, from what
// people type.
import { describe, expect, it } from "vitest";
import { contactOf, MAX_EMAIL, MAX_PAGE } from "../src/contact.ts";

/** What becomes of a page typed alone; null where it does not fit. */
function page(text: string): string | null {
  const found = contactOf("", text);
  return "problem" in found ? null : (found.contact.page ?? null);
}

function email(text: string): string | null {
  const found = contactOf(text, "");
  return "problem" in found ? null : (found.contact.email ?? null);
}

describe("the contact that the form sends", () => {
  it("has both, or one, or neither", () => {
    expect(contactOf(" help@example.org ", " https://example.org/help ")).toEqual({
      contact: { v: 1, email: "help@example.org", page: "https://example.org/help" },
    });
    expect(contactOf("help@example.org", "")).toEqual({
      contact: { v: 1, email: "help@example.org" },
    });
    expect(contactOf("  ", "https://example.org/")).toEqual({
      contact: { v: 1, page: "https://example.org/" },
    });
    expect(contactOf("", " ")).toEqual({ contact: { v: 1 } });
  });

  it("says which of the two does not fit, the first one if it is both", () => {
    expect(contactOf("help", "https://example.org/")).toEqual({ problem: "email" });
    expect(contactOf("help@example.org", "help")).toEqual({ problem: "page" });
    expect(contactOf("help", "help")).toEqual({ problem: "email" });
  });

  it.each([
    ["one of a person", "first.last+usir@mail.example.org"],
    ["one with every sign that a browser takes", "a!#$%&'*+/=?^_`{|}~-b@example.org"],
    ["the longest name", `${"n".repeat(64)}@example.org`],
  ])("takes an address: %s", (_, text) => {
    expect(email(text)).toBe(text);
  });

  it.each([
    ["no @", "example.org"],
    ["no name", "@example.org"],
    ["no dot in the domain", "help@localhost"],
    ["two of them", "help@example.org, me@example.org"],
    ["a name with it", "Help <help@example.org>"],
    ["a link", "mailto:help@example.org"],
    ["characters outside of ASCII", "帮助@example.org"],
    ["too long a name", `${"n".repeat(65)}@example.org`],
    ["too long", `help@${`${"d".repeat(60)}.`.repeat(4)}example.org`],
  ])("refuses as an address: %s", (_, text) => {
    expect(email(text)).toBeNull();
  });

  it("is as long as an address may be, and no longer", () => {
    const domain = (n: number) => `${"d".repeat(60)}.`.repeat(4).slice(0, n);
    const longest = `help@${domain(240)}d.example`.slice(0, MAX_EMAIL);
    expect(longest.length).toBeLessThanOrEqual(MAX_EMAIL);
    expect(email(longest)).toBe(longest);
  });

  it.each([
    ["one with a path", "https://example.org/help#appeal", "https://example.org/help#appeal"],
    ["one without a scheme", "example.org/help", "https://example.org/help"],
    ["a bare host", "example.org", "https://example.org/"],
    ["capital letters in the host", "HTTPS://Example.ORG/Help", "https://example.org/Help"],
    ["a port", "https://example.org:8443/", "https://example.org:8443/"],
    ["a host in Chinese", "https://例子.测试/", "https://xn--fsqu00a.xn--0zwm56d/"],
    ["a path in Chinese", "https://example.org/帮助", "https://example.org/%E5%B8%AE%E5%8A%A9"],
    ["the link of a group", "https://t.example.org/+AbC_9-x", "https://t.example.org/+AbC_9-x"],
  ])("takes a page: %s", (_, text, sent) => {
    expect(page(text)).toBe(sent);
  });

  it.each([
    ["without encryption", "http://example.org/"],
    ["another scheme", "ftp://example.org/"],
    ["a script", "javascript:alert(1)"],
    ["an address", "mailto:help@example.org"],
    ["an address alone", "help@example.org"],
    ["a user name that looks like a host", "https://usir.example@evil.example.org/"],
    ["a user name with a password", "https://usir.example:443@evil.example.org/"],
    ["a host without a dot", "https://localhost/"],
    ["a host that is a number of the newer kind", "https://[2001:db8::1]/"],
    ["words", "ask in the group"],
    ["too long", `https://example.org/${"p".repeat(MAX_PAGE)}`],
  ])("refuses as a page: %s", (_, text) => {
    expect(page(text)).toBeNull();
  });
});
