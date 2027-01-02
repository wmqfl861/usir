// SPDX-License-Identifier: AGPL-3.0-only
// A page that cannot be drawn: it says so, and the rest of the backend goes on.
import { render } from "preact";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { Guard } from "../src/guard.tsx";
import { COMMON_TEXT as C } from "../src/strings.ts";
import { dom } from "./dom.ts";

let root: HTMLElement;
let page: ReturnType<typeof dom>;

beforeEach(() => {
  root = document.createElement("div");
  document.body.append(root);
  page = dom(root);
});

afterEach(() => {
  render(null, root);
  root.remove();
});

describe("a page that cannot be drawn", () => {
  let broken: boolean;

  function Drawn() {
    if (broken) {
      throw new RangeError("Invalid time value");
    }
    return <p>举报</p>;
  }

  it("says so, with what the browser calls the error, and can be opened once more", async () => {
    broken = true;
    render(
      <Guard>
        <Drawn />
      </Guard>,
      root,
    );
    await page.shows(C.broken);
    expect(root.querySelector("[role=alert]")?.textContent).toBe(
      `${C.broken}RangeError: Invalid time value`,
    );
    page.click(page.button(C.drawAgain));
    await page.shows(C.broken);
    broken = false;
    page.click(page.button(C.drawAgain));
    await page.shows("举报");
    expect(root.textContent).toBe("举报");
  });
});
