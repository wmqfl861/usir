// SPDX-License-Identifier: AGPL-3.0-only
// Dereferences every JSON Schema under the given directory with json-schema-ref-parser,
// the way code generators read them. HTTP resolution is off: every $ref has to be a
// relative path that resolves inside the repository (contracts/events/README.md).
//
//   node tools/ci/node/deref_schemas.mjs contracts
import { readdir } from "node:fs/promises";
import path from "node:path";
import $RefParser from "@apidevtools/json-schema-ref-parser";

async function* schemaFiles(dir) {
  for (const entry of await readdir(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) yield* schemaFiles(full);
    else if (entry.name.endsWith(".schema.json")) yield full;
  }
}

const root = process.argv[2];
if (!root) {
  console.error("usage: deref_schemas.mjs <directory>");
  process.exit(2);
}
let count = 0;
let failed = 0;
for await (const file of schemaFiles(root)) {
  count += 1;
  try {
    await $RefParser.dereference(file, { resolve: { http: false } });
  } catch (error) {
    failed += 1;
    console.error(`${file}: ${error.message}`);
  }
}
if (count === 0) {
  console.error(`${root}: no *.schema.json files`);
  process.exit(1);
}
console.log(`json-schema-ref-parser: ${count - failed} of ${count} schemas dereference`);
process.exit(failed ? 1 : 0);
