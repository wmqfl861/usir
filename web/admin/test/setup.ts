// SPDX-License-Identifier: AGPL-3.0-only
// The page takes the language that the browser asks for (src/language.ts). The tests look
// for its Chinese texts; those of the English ones say so themselves (test/language.test.tsx).

import { afterEach, expect } from "vitest";

Object.defineProperty(window.navigator, "languages", {
  value: ["zh-CN", "en-US"],
  configurable: true,
});

// A form that the page does not send itself makes the browser load the page anew, with what
// was typed in the address and so in the history.
let left = 0;
window.addEventListener("submit", (event) => {
  left += event.defaultPrevented ? 0 : 1;
});

afterEach(() => {
  const forms = left;
  left = 0;
  expect(forms, "forms that the browser sent").toBe(0);
});
