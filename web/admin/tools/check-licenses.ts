// SPDX-License-Identifier: AGPL-3.0-only
// npm run licenses: checks the licenses of every package in package-lock.json against
// the permissive list (tools/licenses.ts), and fails with the packages outside it.
// Reads only the lockfile, so it needs no npm ci; Node runs this file as it is.
//
//   node tools/check-licenses.ts [path/to/package-lock.json]

import { readFileSync } from "node:fs";
import { checkLockfile, type Lockfile } from "./licenses.ts";

const path = process.argv[2] ?? new URL("../package-lock.json", import.meta.url).pathname;
const { counts, refused } = checkLockfile(JSON.parse(readFileSync(path, "utf8")) as Lockfile);

const total = [...counts.values()].reduce((sum, n) => sum + n, 0);
const summary = [...counts.entries()]
  .sort(([a], [b]) => a.localeCompare(b))
  .map(([license, n]) => `${license} ${n}`)
  .join(", ");
console.log(`${total} packages: ${summary}`);

if (refused.length > 0) {
  console.error("licenses outside the permissive list (CONTRIBUTING.md):");
  for (const { path: where, license } of refused) {
    console.error(`  ${where}: ${license}`);
  }
  process.exitCode = 1;
}
