// SPDX-License-Identifier: AGPL-3.0-only
import { describe, expect, it } from "vitest";
import { acceptable, checkLockfile } from "../tools/licenses.ts";

describe("acceptable", () => {
  it("takes the permissive licenses and file-level MPL-2.0", () => {
    for (const license of ["MIT", "ISC", "Apache-2.0", "BSD-2-Clause", "BSD-3-Clause", "MPL-2.0"]) {
      expect(acceptable(license)).toBe(true);
    }
  });

  it("refuses copyleft, unknown and missing licenses", () => {
    for (const license of [
      "GPL-3.0-only",
      "AGPL-3.0-or-later",
      "LGPL-2.1",
      "SSPL-1.0",
      "UNLICENSED",
      "SEE LICENSE IN LICENSE.md",
      "",
    ]) {
      expect(acceptable(license)).toBe(false);
    }
  });

  it("needs one side of OR and both sides of AND", () => {
    expect(acceptable("MIT OR Apache-2.0")).toBe(true);
    expect(acceptable("(MIT OR GPL-3.0-only)")).toBe(true);
    expect(acceptable("MIT AND Apache-2.0")).toBe(true);
    expect(acceptable("MIT AND GPL-3.0-only")).toBe(false);
    expect(acceptable("GPL-2.0-only OR (MIT AND BSD-3-Clause)")).toBe(true);
    expect(acceptable("(GPL-2.0-only OR MIT) AND LGPL-3.0-only")).toBe(false);
  });

  it("refuses exceptions, LicenseRefs and expressions that do not parse", () => {
    expect(acceptable("Apache-2.0 WITH LLVM-exception")).toBe(false);
    expect(acceptable("LicenseRef-Proprietary")).toBe(false);
    expect(acceptable("MIT OR")).toBe(false);
    expect(acceptable("(MIT")).toBe(false);
    expect(acceptable("MIT Apache-2.0")).toBe(false);
  });
});

describe("checkLockfile", () => {
  it("counts every package but the project and lists the refused ones", () => {
    const result = checkLockfile({
      lockfileVersion: 3,
      packages: {
        "": { license: "AGPL-3.0-only" },
        "node_modules/a": { version: "1.0.0", license: "MIT" },
        "node_modules/b": { version: "1.0.0", license: "MIT OR Apache-2.0" },
        "node_modules/c": { version: "1.0.0", license: "GPL-3.0-only" },
        "node_modules/a/node_modules/d": { version: "2.0.0" },
        "packages/linked": { link: true },
      },
    });
    expect(Object.fromEntries(result.counts)).toEqual({
      MIT: 1,
      "MIT OR Apache-2.0": 1,
      "GPL-3.0-only": 1,
      "(none)": 1,
    });
    expect(result.refused).toEqual([
      { path: "node_modules/c", license: "GPL-3.0-only" },
      { path: "node_modules/a/node_modules/d", license: "(none)" },
    ]);
  });

  it("needs a lockfile that lists its packages", () => {
    expect(() => checkLockfile({ lockfileVersion: 1 })).toThrow(/version 2/);
  });
});
