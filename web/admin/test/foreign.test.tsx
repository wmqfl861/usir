// SPDX-License-Identifier: AGPL-3.0-only
// Text from outside among the page's own words: what does not show, or turns the text
// after it, is written as its code point, and an ID shows every letter that only looks
// like one of ASCII.
import { render } from "preact";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { Foreign, jsonText } from "../src/foreign.tsx";
import { COMMON_TEXT as C } from "../src/strings.ts";

let root: HTMLElement;

beforeEach(() => {
  root = document.createElement("div");
  document.body.append(root);
});

afterEach(() => {
  render(null, root);
  root.remove();
});

function shown(props: Parameters<typeof Foreign>[0]): string | null {
  render(<Foreign {...props} />, root);
  // In an element of its own, whose direction is nobody else's.
  expect(root.firstElementChild?.tagName).toBe("BDI");
  expect(root.childNodes).toHaveLength(1);
  return root.textContent;
}

describe("a name", () => {
  it.each([
    ["周末桌游", "ordinary words"],
    ["Café №5, ￥100 — ça va?", "accents and signs"],
    ["👨‍👩‍👧 ❤️ 🏳️‍🌈 1️⃣", "emoji, which are joined and varied"],
    ["می‌خواهم", "a script that needs a joiner"],
    ["ᠬ\u180Bᠠ ᠬᠠᠷ\u180Eᠠ", "Mongolian, whose letters are varied too"],
    ["שלום עולם", "words written from the right"],
    ["两\n行\t字", "line ends and tabs"],
  ])("shows %j as it is: %s", (text) => {
    expect(shown({ text })).toBe(text);
    expect(root.querySelector(".codepoint")).toBeNull();
  });

  it.each([
    ["照片\u202Egpj.exe", "照片[U+202E]gpj.exe"],
    ["\u2066a\u2069\u200F", "[U+2066]a[U+2069][U+200F]"],
    ["赌\u200B博", "赌[U+200B]博"],
    ["赌\u3164博", "赌[U+3164]博"],
    ["\uFEFFa\u00ADb\u2060", "[U+FEFF]a[U+00AD]b[U+2060]"],
    ["a\u0000\u007F\u0085\u2028", "a[U+0000][U+007F][U+0085][U+2028]"],
    ["\u{E0061}\u{E007F}", "[U+E0061][U+E007F]"],
    ["\u2800", "[U+2800]"],
  ])("writes what does not show as its number: %j", (text, written) => {
    expect(shown({ text })).toBe(written);
    for (const mark of root.querySelectorAll(".codepoint")) {
      expect(mark.getAttribute("title")).toBe(C.codepoint);
    }
  });

  it("is cut by characters, not in the middle of one", () => {
    expect(shown({ text: "😀".repeat(5), most: 3 })).toBe("😀😀😀…");
    expect(shown({ text: "😀".repeat(3), most: 3 })).toBe("😀😀😀");
  });
});

describe("an ID", () => {
  it("shows as it is when it has nothing but ASCII", () => {
    const id = "@alice._=-/+:hs2.usir.test:8448";
    expect(shown({ id: true, text: id })).toBe(id);
    expect(root.querySelector(".codepoint")).toBeNull();
  });

  it.each([
    // A Cyrillic a, which nobody can tell from the Latin one.
    ["@\u0430lice:hs2.usir.test", "@[U+0430]lice:hs2.usir.test"],
    ["@bob\u202E:tset.risu.1sh:x.example", "@bob[U+202E]:tset.risu.1sh:x.example"],
    ["@a b\n:x.example", "@a[U+0020]b[U+000A]:x.example"],
    ["@😀:x.example", "@[U+1F600]:x.example"],
  ])("shows every other character as its number: %j", (text, written) => {
    expect(shown({ id: true, text })).toBe(written);
  });

  it("is cut like a name", () => {
    expect(shown({ id: true, text: "x".repeat(10), most: 4 })).toBe("xxxx…");
  });
});

describe("the whole content", () => {
  it("is JSON that says the same, with what does not show escaped", () => {
    const content = {
      body: "看\u202Egpj.exe\u200B 👨‍👩‍👧",
      "\u2066key": ["\u{E0061}", "\u0085", '"\\', 1, null, true],
    };
    const text = jsonText(content);
    expect(JSON.parse(text)).toEqual(content);
    expect(text).toContain("看\\u202egpj.exe\\u200b 👨‍👩‍👧");
    expect(text).toContain('"\\u2066key": [\n    "\\udb40\\udc61",\n    "\\u0085"');
    expect(text).not.toMatch(/[\u202E\u200B\u2066\u0085]|\u{E0061}/u);
  });
});
