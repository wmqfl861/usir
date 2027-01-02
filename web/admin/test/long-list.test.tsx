// SPDX-License-Identifier: AGPL-3.0-only
// A list that is read a page at a time: every entry once, whatever moves or changes while an
// answer is on its way, and what it says when there is nothing or when a page fails. That
// every page of the console that has such a list asks for each of its pages once, and leaves
// those of an earlier list out, is in failures.test.tsx.

import { render } from "preact";
import { act } from "preact/test-utils";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { ApiError } from "../src/api.ts";
import { Entries, type LongList, Reload, useLongList } from "../src/long-list.tsx";
import { COMMON_TEXT as C } from "../src/strings.ts";
import { dom } from "./dom.ts";

interface Thing {
  id: string;
  name: string;
}

interface Page {
  items: Thing[];
  next_cursor?: string;
}

interface Question {
  cursor: string | null;
  answer: (page: Page) => Promise<void>;
  fail: (error: Error) => Promise<void>;
}

const A = { id: "a", name: "甲" };
const B = { id: "b", name: "乙" };
const D = { id: "d", name: "丁" };
const NOTICE = "读不到";

let root: HTMLElement;
let page: ReturnType<typeof dom>;
let asked: Question[];
let list: LongList<Thing>;
const ended = vi.fn();

beforeEach(() => {
  root = document.createElement("div");
  document.body.append(root);
  page = dom(root);
  asked = [];
  ended.mockClear();
});

afterEach(() => {
  act(() => render(null, root));
  root.remove();
});

function read(cursor: string | null): Promise<Page> {
  return new Promise((resolve, reject) => {
    asked.push({
      cursor,
      answer: (given) => act(async () => resolve(given)),
      fail: (error) => act(async () => reject(error)),
    });
  });
}

function Things({ of }: { of: string }) {
  list = useLongList({
    read: (cursor) => read(cursor),
    of: [of],
    keyOf: (thing) => thing.id,
    onSessionEnded: ended,
    noticeOf: () => NOTICE,
  });
  return (
    <>
      <Reload list={list} />
      <Entries list={list}>{(thing) => thing.name}</Entries>
    </>
  );
}

const show = (of = "things") => act(() => render(<Things of={of} />, root));
const entries = () => [...root.querySelectorAll("li")].map((li) => li.textContent);
/** The questions since the last look. */
const questions = () => asked.splice(0);
const only = (): Question => {
  const [question, ...others] = questions();
  if (question === undefined || others.length > 0) {
    throw new Error("not one question");
  }
  return question;
};

describe("a list read a page at a time", () => {
  it("shows its first page, and the others at the press of a button", async () => {
    show();
    expect(root.textContent).toBe(C.reload + C.loading);
    const first = only();
    expect(first.cursor).toBeNull();
    await first.answer({ items: [A], next_cursor: "c1" });
    expect(entries()).toEqual(["甲"]);
    expect(page.buttons()).toEqual([C.reload, C.more]);

    page.click(page.button(C.more));
    const button = page.button(C.loading);
    expect(button.getAttribute("aria-disabled")).toBe("true");
    page.click(button);
    const second = only();
    expect(second.cursor).toBe("c1");
    await second.answer({ items: [B] });
    expect(entries()).toEqual(["甲", "乙"]);
    expect(page.buttons()).toEqual([C.reload]);
  });

  it("shows an entry once that a new one moved to the next page", async () => {
    show();
    await only().answer({ items: [A, B], next_cursor: "c1" });
    page.click(page.button(C.more));
    await only().answer({ items: [B, D] });
    expect(entries()).toEqual(["甲", "乙", "丁"]);
  });

  it("says that there is nothing once that is known", async () => {
    show();
    await only().answer({ items: [], next_cursor: "c1" });
    expect(root.textContent).toBe(C.reload + C.more);
    page.click(page.button(C.more));
    await only().answer({ items: [] });
    expect(root.textContent).toBe(C.reload + C.empty);
    expect(root.querySelector("ul")).toBeNull();

    page.click(page.button(C.reload));
    await only().fail(new TypeError("network down"));
    expect(root.textContent).toBe(C.reload + NOTICE);
  });

  it("keeps what was read when a further page fails, and asks for that one again", async () => {
    show();
    await only().answer({ items: [A], next_cursor: "c1" });
    page.click(page.button(C.more));
    await only().fail(new TypeError("network down"));
    expect(entries()).toEqual(["甲"]);
    expect(root.textContent).toBe(`${C.reload}甲${NOTICE}${C.more}`);

    page.click(page.button(C.more));
    expect(root.textContent).not.toContain(NOTICE);
    const again = only();
    expect(again.cursor).toBe("c1");
    await again.answer({ items: [B] });
    expect(root.textContent).toBe(`${C.reload}甲乙`);
  });

  it("takes an answer that is none for a failure", async () => {
    show();
    await only().answer({ items: [null] } as unknown as Page);
    expect(root.textContent).toBe(C.reload + NOTICE);
  });

  it("begins anew once it is a list of something else", async () => {
    show();
    await only().answer({ items: [A], next_cursor: "c1" });
    show("other things");
    expect(root.textContent).toBe(C.reload + C.loading);
    const other = only();
    expect(other.cursor).toBeNull();
    await other.answer({ items: [B] });
    expect(entries()).toEqual(["乙"]);
    show("other things");
    expect(questions()).toEqual([]);
  });

  it("leaves the page when the session has ended, unless the answer is to an earlier question", async () => {
    const loggedOut = new ApiError(401, "M_UNKNOWN_TOKEN", {});
    show();
    const early = only();
    page.click(page.button(C.reload));
    await early.fail(loggedOut);
    expect(ended).not.toHaveBeenCalled();
    await only().fail(loggedOut);
    expect(ended).toHaveBeenCalledOnce();
    expect(root.textContent).not.toContain(NOTICE);
  });
});

describe("a change of an entry", () => {
  const renamed = { ...A, name: "甲二" };
  const rename = () =>
    act(() => list.change((items) => items.map((item) => (item.id === "a" ? renamed : item))));

  it("shows at once, and knows whether there are entries still to read", async () => {
    show();
    await only().answer({ items: [A], next_cursor: "c1" });
    rename();
    expect(entries()).toEqual(["甲二"]);
    const whole = vi.fn((items: Thing[], _whole: boolean) => items);
    act(() => list.change(whole));
    expect(whole).toHaveBeenLastCalledWith([renamed], false);
    page.click(page.button(C.more));
    await only().answer({ items: [B] });
    act(() => list.change(whole));
    expect(whole).toHaveBeenLastCalledWith([renamed, B], true);
  });

  it.each([
    ["the first page", false],
    ["a further page", true],
  ])("while %s is on its way has that asked for again", async (_, further) => {
    show();
    if (further) {
      await only().answer({ items: [D], next_cursor: "c1" });
      page.click(page.button(C.more));
    }
    const before = only();
    rename();
    // The server made this answer before it heard of the change.
    await before.answer({ items: [A] });
    expect(root.textContent).not.toContain("甲");
    const after = only();
    expect(after.cursor).toBe(before.cursor);
    await after.answer({ items: [renamed] });
    expect(entries()).toEqual(further ? ["丁", "甲二"] : ["甲二"]);
    expect(questions()).toEqual([]);
  });

  it("is not asked about again once the list is another one", async () => {
    show();
    const before = only();
    rename();
    show("other things");
    const other = only();
    await before.answer({ items: [A] });
    expect(questions()).toEqual([]);
    await other.answer({ items: [B] });
    expect(entries()).toEqual(["乙"]);
  });
});
