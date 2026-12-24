// SPDX-License-Identifier: AGPL-3.0-only
// npm run build: the website into dist/. Each page is a single HTML file with the
// stylesheet and its script inline (tools/pages.ts); the scripts of src/entries/ are
// bundled with Vite first. What the build is for (the server of the deletion page,
// Google's and Apple's client IDs, what the download page offers and the release of the
// server) comes from the environment: tools/config.ts. Node runs this file as it is.
//
//   node tools/build.ts [out-dir]

import { copyFile, mkdir, readFile, rm, writeFile } from "node:fs/promises";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { build } from "vite";
import * as constants from "../../shared/constants.ts";
import {
  androidFromEnv,
  ConfigError,
  configFromEnv,
  DEFAULT_CONFIG,
  type SiteConfig,
  serverReleaseFromEnv,
} from "./config.ts";
import { FactsError } from "./facts.ts";
import { MarkdownError } from "./markdown.ts";
import { type Assets, renderPage, type ScriptName, sitePages } from "./pages.ts";
import { ReleaseError } from "./release.ts";
import { LIST_FILE } from "./rules.ts";
import { ServerReleaseError } from "./server-release.ts";
import { SignedError } from "./signed.ts";
import { type AppAssociation, associationFromConstants, wellKnownFiles } from "./well-known.ts";

export const SITE_DIR = fileURLToPath(new URL("..", import.meta.url));

const SCRIPTS: readonly ScriptName[] = ["landing", "oidc", "delete-account"];

/** What a build says about the values, the signed lists and the texts it was given. */
const GIVEN = [
  ConfigError,
  FactsError,
  MarkdownError,
  ReleaseError,
  ServerReleaseError,
  SignedError,
];

/** One script of src/entries/, bundled and minified into a single function. */
export async function bundleScript(name: ScriptName): Promise<string> {
  const result = await build({
    configFile: false,
    root: SITE_DIR,
    logLevel: "warn",
    publicDir: false,
    build: {
      write: false,
      minify: true,
      target: "es2020",
      modulePreload: false,
      rolldownOptions: {
        input: join(SITE_DIR, "src/entries", `${name}.ts`),
        output: { format: "iife", entryFileNames: `${name}.js` },
      },
    },
  });
  const outputs = Array.isArray(result) ? result : [result];
  const chunks = outputs.flatMap((out) => ("output" in out ? out.output : []));
  const code = chunks.filter((c) => c.type === "chunk").map((c) => c.code);
  if (code.length !== 1 || code[0] === undefined) {
    throw new Error(`bundling ${name} gave ${code.length} chunks, not 1`);
  }
  return code[0].trim();
}

/** The icon that the console shows too, as a data: address without its comments. */
export async function loadIcon(): Promise<string> {
  const source = await readFile(join(SITE_DIR, "../shared/icon.svg"), "utf8");
  const icon = source.replace(/<!--[\s\S]*?-->/g, "").replace(/\s*\n\s*/g, "");
  return `data:image/svg+xml;base64,${Buffer.from(icon, "utf8").toString("base64")}`;
}

export async function loadAssets(): Promise<Assets> {
  const css = (await readFile(join(SITE_DIR, "src/styles.css"), "utf8")).trim();
  const icon = await loadIcon();
  const bundled = await Promise.all(SCRIPTS.map(bundleScript));
  const scripts = Object.fromEntries(SCRIPTS.map((name, i) => [name, bundled[i]])) as Record<
    ScriptName,
    string
  >;
  return { css, icon, scripts };
}

/** Builds everything into `outDir` (emptied first); returns the files, sorted. */
export async function buildSite(
  outDir: string,
  association: AppAssociation = associationFromConstants(constants),
  config: SiteConfig = DEFAULT_CONFIG,
): Promise<string[]> {
  const assets = await loadAssets();
  const files = new Map<string, string>();
  for (const page of sitePages(config)) {
    files.set(page.file, renderPage(page, assets));
  }
  for (const [file, content] of wellKnownFiles(association)) {
    files.set(file, content);
  }
  const android = config.downloads?.android;
  if (android !== undefined) {
    files.set(LIST_FILE, android.list);
  }
  await rm(outDir, { recursive: true, force: true });
  for (const [file, content] of files) {
    const path = join(outDir, file);
    await mkdir(dirname(path), { recursive: true });
    await writeFile(path, content, "utf8");
  }
  const built = [...files.keys()];
  if (android !== undefined && android.release.file !== null) {
    await copyFile(android.package, join(outDir, android.release.file));
    built.push(android.release.file);
  }
  return built.sort();
}

async function main(): Promise<void> {
  const outDir = resolve(process.argv[2] ?? join(SITE_DIR, "dist"));
  const config = configFromEnv(process.env);
  const keys = constants as Readonly<Record<string, unknown>>;
  const android = await androidFromEnv(process.env, keys.ANDROID_RELEASE_KEY);
  if (android !== null) {
    config.downloads = { ...config.downloads, android };
  }
  const serverRelease = await serverReleaseFromEnv(process.env, keys.SERVER_RELEASE_KEYS);
  if (serverRelease !== null) {
    config.serverRelease = serverRelease;
  }
  const files = await buildSite(outDir, associationFromConstants(constants), config);
  console.log(`built ${files.length} files into ${outDir}: ${files.join(", ")}`);
}

if (process.argv[1] !== undefined && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try {
    await main();
  } catch (error) {
    // Something wrong with what was given: say what, not where in this code it was seen.
    if (!GIVEN.some((kind) => error instanceof kind)) {
      throw error;
    }
    console.error((error as Error).message);
    process.exitCode = 1;
  }
}
