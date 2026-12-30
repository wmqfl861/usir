// SPDX-License-Identifier: AGPL-3.0-only
// The form for what somebody is told: the words to begin with, in either language, and that
// nobody is sent any with something left to fill in.
import { render } from "preact";
import { act } from "preact/test-utils";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { hasBlanks, withLetter } from "../src/letters.ts";
import { LANG_LABELS, LANGUAGES, LETTERS, TOLD_TEXT as T } from "../src/strings.ts";
import { type About, ToldForm } from "../src/told.tsx";
import { MAX_NOTE } from "../src/ui.tsx";
import { dom } from "./dom.ts";

const ABOUT: readonly About[] = ["account", "community", "message", "listing"];

let root: HTMLElement;
let page: ReturnType<typeof dom>;
const sent = vi.fn(async () => {});

beforeEach(() => {
  root = document.createElement("div");
  document.body.append(root);
  page = dom(root);
  sent.mockClear();
});

afterEach(() => {
  render(null, root);
  root.remove();
});

function show(about: About, ready?: boolean) {
  const form = { about, label: "ok", written: {}, onSubmit: sent, onCancel: () => {} };
  act(() => render(<ToldForm {...form} {...(ready !== undefined && { ready })} />, root));
}

const words = () => root.querySelector("textarea[name=message]") as HTMLTextAreaElement;
const reason = () => root.querySelector("select[name=reason]");
const begin = (language: string) => page.click(page.button(LANG_LABELS[language] ?? ""));

describe("the words to begin with", () => {
  it.each(ABOUT)("are there in both languages for what is written about %s", (about) => {
    for (const language of LANGUAGES) {
      const letter = LETTERS[language][about];
      expect(hasBlanks(letter)).toBe(true);
      expect(letter.length).toBeLessThan(MAX_NOTE / 2);
      expect(withLetter("", language, about)).toBe(letter);
    }
  });

  it("have to be filled in before they are sent", async () => {
    show("message");
    expect(root.textContent).not.toContain(T.fillIn);
    begin("en");
    expect(words().value).toBe(LETTERS.en.message);
    expect(root.textContent).toContain(T.fillIn);
    expect(page.button("ok").disabled).toBe(true);
    page.submit(root.querySelector("form"));
    expect(sent).not.toHaveBeenCalled();

    page.type(words(), "This message was deleted because it gives away an address.");
    expect(root.textContent).not.toContain(T.fillIn);
    expect(page.button("ok").disabled).toBe(false);
    await act(async () => page.submit(root.querySelector("form")));
    const message = "This message was deleted because it gives away an address.";
    expect(sent).toHaveBeenCalledWith({ v: 1, told: { message } });
  });

  it("take the place of one another, but not of what the operator wrote", () => {
    show("account");
    begin("zh");
    begin("en");
    expect(words().value).toBe(LETTERS.en.account);
    page.type(words(), "三月二日在三个社群里发广告。");
    begin("en");
    const both = `三月二日在三个社群里发广告。\n\n${LETTERS.en.account}`;
    expect(words().value).toBe(both);
    // Not twice, and not when it would be too long to send.
    begin("en");
    expect(words().value).toBe(both);
    const long = "啊".repeat(MAX_NOTE - 10);
    page.type(words(), long);
    begin("zh");
    expect(words().value).toBe(long);
  });

  it("are not offered for harm to minors, where the reason is enough", async () => {
    show("account");
    page.choose(reason(), "minors");
    expect(root.textContent).toContain(T.onlyReason);
    expect(root.textContent).not.toContain(T.ready);
    await act(async () => page.submit(root.querySelector("form")));
    expect(sent).toHaveBeenCalledWith({ v: 1, told: { reason: "minors" } });
    page.choose(reason(), "scam");
    expect(root.textContent).toContain(T.ready);
  });

  it("change nothing about what else the form waits for", () => {
    show("community", false);
    expect(page.button("ok").disabled).toBe(true);
  });
});
