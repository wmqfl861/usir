// SPDX-License-Identifier: AGPL-3.0-only
// What the pages do through the shared buttons and forms happens once for each press, however
// long the answer takes and however often the button is pressed meanwhile.

import { render } from "preact";
import { act } from "preact/test-utils";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { COMMON_TEXT as C } from "../src/strings.ts";
import { ActionButton, Confirm, ConfirmForm, NoteForm } from "../src/ui.tsx";
import { dom } from "./dom.ts";

const DO = "就这么办";

let root: HTMLElement;
let page: ReturnType<typeof dom>;

beforeEach(() => {
  root = document.createElement("div");
  document.body.append(root);
  page = dom(root);
});

afterEach(() => {
  act(() => render(null, root));
  root.remove();
});

describe.each([
  ["a step taken at once", (run) => <ActionButton label={DO} onPress={run} />],
  [
    "a step confirmed first",
    (run) => <Confirm warning="不能撤回" label={DO} onConfirm={run} onCancel={() => {}} />,
  ],
  ["a note", (run) => <NoteForm label={DO} initial="" onSubmit={run} onCancel={() => {}} />],
  [
    "a note with a step that cannot be undone",
    (run) => <ConfirmForm label={DO} onSubmit={run} onCancel={() => {}} />,
  ],
] satisfies [string, (run: () => Promise<void>) => preact.JSX.Element][])("%s", (_, shown) => {
  it("is sent once, and can be again after the answer", async () => {
    let answer = () => {};
    const run = vi.fn(
      () =>
        new Promise<void>((done) => {
          answer = done;
        }),
    );
    act(() => render(shown(run), root));
    for (const times of [1, 2]) {
      page.click(page.button(DO));
      page.click(page.button(DO));
      expect(run).toHaveBeenCalledTimes(times);
      // Nor can it be called off any more.
      expect([...root.querySelectorAll("button")].map((b) => b.disabled)).not.toContain(false);
      await act(async () => answer());
      expect([...root.querySelectorAll("button")].map((b) => b.disabled)).not.toContain(true);
    }
    expect(page.buttons()).toEqual(page.buttons().length === 1 ? [DO] : [DO, C.cancel]);
  });
});
