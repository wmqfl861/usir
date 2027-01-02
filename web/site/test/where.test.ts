// SPDX-License-Identifier: AGPL-3.0-only
// What shows a page, by what it says about itself.

import { describe, expect, it } from "vitest";
import { shownIn } from "../src/where.ts";
import { BROWSERS, COMPUTERS, INSIDE_OTHERS, INSIDE_QQ, INSIDE_WECHAT } from "./agents.ts";

describe.each([
  ["browser", BROWSERS],
  ["wechat", INSIDE_WECHAT],
  ["qq", INSIDE_QQ],
  ["app", INSIDE_OTHERS],
  ["computer", COMPUTERS],
] as const)("%s", (where, devices) => {
  it.each(Object.entries(devices))("is %s", (_name, device) => {
    expect(shownIn(device)).toBe(where);
  });
});
