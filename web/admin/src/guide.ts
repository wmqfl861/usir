// SPDX-License-Identifier: AGPL-3.0-only
// The guide to running a server, a page of the official website in both languages
// (web/site/content/*/self-host.md): what a page of the console has no room to explain.

import { WEBSITE_DOMAIN } from "../../shared/constants.ts";
import type { Language } from "./language.ts";

/** The sections that the console links to, by their ids there. */
export type GuideSection = "blocking" | "reports";

export function guideUrl(language: Language, section: GuideSection): string {
  return `https://${WEBSITE_DOMAIN}${language === "zh" ? "" : "/en"}/self-host#${section}`;
}
