// SPDX-License-Identifier: AGPL-3.0-only
// The server whose backend a browser check opens: hs1 or hs2 of the dev environment, or,
// for a check that can (settings.mjs), a test server that server/deploy/install.sh set up
// on this machine, when USIR_E2E_INSTALL names its home. The two use the same ports, so
// only one of them can run:
//
//   sudo bash server/deploy/install.sh --domain usir-install.test --tls internal \
//     --home /tmp/usir-install --invites 1
//   sudo env "PATH=$PATH" USIR_E2E_INSTALL=/tmp/usir-install node settings.mjs
//
// The browser reaches the installed server the way its operator does: by its name, over
// HTTPS and through its ingress proxy. The name needs no DNS record, because this browser
// alone resolves it to this machine, and the browser accepts the certificates that this
// install's own Caddy signed and no others. The checks themselves ask Synapse on the
// loopback address, as in the dev environment. Root, because the install keeps Caddy's
// data from other users.

import { execFileSync } from "node:child_process";
import { createHash, X509Certificate } from "node:crypto";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

const ROOT = fileURLToPath(new URL("../../../../", import.meta.url));
/** Synapse without the ingress proxy; an installed one listens where hs1 does. */
const SYNAPSE = { hs1: "http://127.0.0.1:8008", hs2: "http://127.0.0.1:8009" };

/** Standard output of a command. What it writes to standard error is never shown. */
function run(command, args) {
  return execFileSync(command, args, {
    cwd: ROOT,
    encoding: "utf8",
    stdio: ["ignore", "pipe", "ignore"],
    maxBuffer: 1 << 28,
  });
}

/**
 * A server of the dev environment. ``origin`` is the backend's own, as the browser sees it;
 * ``api`` answers the checks; ``admin`` runs the server's admin command and returns what it
 * prints; ``logsSince`` returns Synapse's log; ``browserArgs`` go to Chromium. ``endAppeal``,
 * of the dev environment only, makes the appeal period of a suspended account end now: it
 * lasts a week at least, whatever the back end sets.
 */
export function devServer(name) {
  const compose = ["compose", "-f", `${ROOT}server/deploy/dev/compose.yaml`];
  return {
    name,
    origin: SYNAPSE[name],
    api: SYNAPSE[name],
    admin: (...args) => run(`${ROOT}tools/dev/env.sh`, ["admin", name, ...args]),
    logsSince: (since) => run("docker", [...compose, "logs", "--no-color", "--since", since, name]),
    endAppeal: (userId) => {
      const psql = ["exec", "-T", `${name}-db`, "psql", "-U", "synapse", "-d", "synapse", "-c"];
      const over = "UPDATE usir_governance_accounts SET appeal_until_ts = suspended_ts";
      run("docker", [...compose, ...psql, `${over} WHERE user_id = '${userId}'`]);
    },
    browserArgs: [],
  };
}

/** The server installed in ``home``, with what ``devServer`` has. */
function installedServer(home) {
  // install.sh writes .env as KEY='value', one to a line.
  const setting = (key) =>
    readFileSync(`${home}/.env`, "utf8").match(new RegExp(`^${key}='(.*)'$`, "m"))?.[1];
  const domain = setting("USIR_DOMAIN");
  if (!domain || setting("USIR_TLS") !== "internal") {
    throw new Error("USIR_E2E_INSTALL must name the home of a server with --tls internal");
  }
  const compose = ["compose", "--project-directory", home, "-f", `${home}/compose.yaml`];
  const signer = readFileSync(`${home}/data/caddy/caddy/pki/authorities/local/intermediate.crt`);
  const key = new X509Certificate(signer).publicKey.export({ type: "spki", format: "der" });
  const pin = createHash("sha256").update(key).digest("base64");
  return {
    name: domain,
    origin: `https://${domain}`,
    api: SYNAPSE.hs1,
    admin: (...args) => run(`${home}/bin/usir-admin`, args),
    logsSince: (since) =>
      run("docker", [...compose, "logs", "--no-color", "--since", since, "synapse"]),
    browserArgs: [
      "--no-proxy-server",
      `--host-resolver-rules=MAP ${domain} 127.0.0.1`,
      `--ignore-certificate-errors-spki-list=${pin}`,
    ],
  };
}

/** The installed server when USIR_E2E_INSTALL names one, otherwise hs1. */
export function chosenServer() {
  const home = process.env.USIR_E2E_INSTALL;
  return home ? installedServer(home.replace(/\/+$/, "")) : devServer("hs1");
}

/**
 * What the overview asks the directory, in a backend with an assertion key. In the dev
 * environment hs1 has one too, but the directory answers hs2's backend only, so on hs1 the
 * browser stops the call (directory.mjs looks at that) and complains about it.
 */
export const WAITING = "http://127.0.0.1:8092/admin/v1/waiting";

/** Whether a request that ``recordRequests`` wrote down is that call. */
export function asksDirectory(request) {
  return request.origin + request.path === WAITING;
}

/** Whether a message in the browser's console is about that call. */
export function saysStopped(message) {
  return message.text().includes(WAITING) || message.location().url === WAITING;
}

/** A fresh one-time login link; kept in memory only. */
export function newLink(server) {
  const found = server.admin("link", "--name", "e2e").match(/https?:\/\/\S+#link=\S+/);
  if (!found) {
    throw new Error(`set-up step failed: no admin login link from ${server.name}`);
  }
  return found[0];
}

/** Opens a login link. Playwright's own error would print the address with its token. */
export async function openLink(page, link) {
  try {
    return await page.goto(link);
  } catch (e) {
    const reason = String(e?.message).match(/net::\w+|Timeout \d+ms/)?.[0] ?? "no reason given";
    throw new Error(`the login link did not open: ${reason}`);
  }
}
