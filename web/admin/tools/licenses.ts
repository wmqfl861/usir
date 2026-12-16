// SPDX-License-Identifier: AGPL-3.0-only
// The license rule of CONTRIBUTING.md for the packages of package-lock.json: third-party
// code under permissive licenses only (Apache-2.0, MIT, BSD and the like), plus MPL-2.0,
// which applies file by file. Every package the lockfile can install counts, the build
// tools and the packages of other platforms included, so that the answer does not
// depend on the machine.

/** The licenses the tree has today. Add another permissive one when a package needs it. */
export const ALLOWED: ReadonlySet<string> = new Set([
  "Apache-2.0",
  "BSD-2-Clause",
  "BSD-3-Clause",
  "ISC",
  "MIT",
  "MPL-2.0",
]);

/**
 * Whether an SPDX license expression is acceptable: one side of OR is enough, AND needs
 * both. A license with an exception (WITH), a LicenseRef, a "+" and anything that does
 * not parse are not.
 */
export function acceptable(expression: string, allowed: ReadonlySet<string> = ALLOWED): boolean {
  const tokens = expression.match(/\(|\)|[^\s()]+/g) ?? [];
  let at = 0;

  const orExpression = (): boolean => {
    let result = andExpression();
    while (tokens[at] === "OR") {
      at += 1;
      const right = andExpression();
      result = result || right;
    }
    return result;
  };
  const andExpression = (): boolean => {
    let result = atom();
    while (tokens[at] === "AND") {
      at += 1;
      const right = atom();
      result = result && right;
    }
    return result;
  };
  const atom = (): boolean => {
    const token = tokens[at];
    at += 1;
    if (token === "(") {
      const inner = orExpression();
      if (tokens[at] !== ")") {
        throw new SyntaxError("unbalanced parentheses");
      }
      at += 1;
      return inner;
    }
    if (token === undefined || token === ")" || token === "AND" || token === "OR") {
      throw new SyntaxError("license expected");
    }
    if (tokens[at] === "WITH") {
      at += 2;
      return false;
    }
    return allowed.has(token);
  };

  try {
    const result = orExpression();
    return at === tokens.length && result;
  } catch {
    return false;
  }
}

export interface LockedPackage {
  version?: string;
  license?: unknown;
  link?: boolean;
}

export interface Lockfile {
  lockfileVersion?: number;
  packages?: Record<string, LockedPackage>;
}

export interface Finding {
  /** The package's path in the lockfile, such as node_modules/vite. */
  path: string;
  license: string;
}

export interface Result {
  /** License expression to the number of packages with it. */
  counts: Map<string, number>;
  refused: Finding[];
}

/** Checks every package of a lockfile (version 2 or 3); the project itself is skipped. */
export function checkLockfile(lockfile: Lockfile, allowed: ReadonlySet<string> = ALLOWED): Result {
  if (lockfile.packages === undefined || (lockfile.lockfileVersion ?? 0) < 2) {
    throw new Error("package-lock.json has no packages: lockfile version 2 or later is needed");
  }
  const counts = new Map<string, number>();
  const refused: Finding[] = [];
  for (const [path, entry] of Object.entries(lockfile.packages)) {
    if (path === "" || entry.link === true) {
      continue;
    }
    const license = typeof entry.license === "string" ? entry.license.trim() : "";
    const shown = license === "" ? "(none)" : license;
    counts.set(shown, (counts.get(shown) ?? 0) + 1);
    if (!acceptable(license, allowed)) {
      refused.push({ path, license: shown });
    }
  }
  return { counts, refused };
}
