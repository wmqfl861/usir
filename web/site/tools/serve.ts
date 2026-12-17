// SPDX-License-Identifier: AGPL-3.0-only
// npm run serve: dist/ on this machine, by the rules of tools/rules.ts, for a look in
// a browser and for the browser checks (tests/e2e/wp10/browser/site.mjs). Not for
// production. Node runs this file as it is.
//
//   node tools/serve.ts [--root dist] [--host 127.0.0.1] [--port 8080]

import { existsSync, readFileSync, statSync } from "node:fs";
import { createServer, type Server } from "node:http";
import { join, resolve as resolvePath } from "node:path";
import { fileURLToPath } from "node:url";
import { parseArgs } from "node:util";
import { HEADERS, resolve } from "./rules.ts";

export function createSiteServer(root: string): Server {
  const has = (file: string): boolean => {
    const path = join(root, file);
    return existsSync(path) && statSync(path).isFile();
  };
  return createServer((request, response) => {
    for (const [name, value] of Object.entries(HEADERS)) {
      response.setHeader(name, value);
    }
    response.setHeader("Cache-Control", "no-cache");
    if (request.method !== "GET" && request.method !== "HEAD") {
      response.writeHead(405, { Allow: "GET, HEAD" }).end();
      return;
    }
    const pathname = (request.url ?? "/").split("?")[0] ?? "/";
    const answer = resolve(pathname, has);
    const body = has(answer.file) ? readFileSync(join(root, answer.file)) : Buffer.alloc(0);
    response.writeHead(answer.status, {
      "Content-Type": answer.type,
      "Content-Length": body.length,
    });
    response.end(request.method === "HEAD" ? undefined : body);
  });
}

if (
  process.argv[1] !== undefined &&
  resolvePath(process.argv[1]) === fileURLToPath(import.meta.url)
) {
  const { values } = parseArgs({
    options: {
      root: { type: "string", default: fileURLToPath(new URL("../dist", import.meta.url)) },
      host: { type: "string", default: "127.0.0.1" },
      port: { type: "string", default: "8080" },
    },
  });
  const root = resolvePath(values.root);
  const server = createSiteServer(root);
  server.listen(Number(values.port), values.host, () => {
    const address = server.address();
    const port = typeof address === "object" && address !== null ? address.port : values.port;
    console.log(`serving ${root} at http://${values.host}:${port}/`);
  });
}
