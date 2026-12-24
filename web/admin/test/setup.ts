// SPDX-License-Identifier: AGPL-3.0-only
// The page takes the language that the browser asks for (src/language.ts). The tests look
// for its Chinese texts; those of the English ones say so themselves (test/language.test.tsx).

Object.defineProperty(window.navigator, "languages", {
  value: ["zh-CN", "en-US"],
  configurable: true,
});
