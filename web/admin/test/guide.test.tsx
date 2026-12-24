// SPDX-License-Identifier: AGPL-3.0-only
// The links into the guide to running a server. That the guide has these sections, under
// these names, is tested where the guide is (web/site/test/content.test.ts).
import { render } from "preact";
import { describe, expect, it } from "vitest";
import { WEBSITE_DOMAIN } from "../../shared/constants.ts";
import { guideUrl } from "../src/guide.ts";
import { COMMON_TEXT, GUIDE_SECTIONS } from "../src/strings.ts";
import { GuideLink } from "../src/ui.tsx";

describe("a link into the guide", () => {
  it("goes to the guide in the language of the page", () => {
    expect(guideUrl("zh", "reports")).toBe(`https://${WEBSITE_DOMAIN}/self-host#reports`);
    expect(guideUrl("en", "blocking")).toBe(`https://${WEBSITE_DOMAIN}/en/self-host#blocking`);
  });

  it("names the section, and opens beside the console without telling where it was", () => {
    const root = document.createElement("div");
    render(<GuideLink section="reports" />, root);
    const link = root.querySelector("a");
    expect(link?.href).toBe(guideUrl("zh", "reports"));
    expect(link?.textContent).toBe(COMMON_TEXT.guide(GUIDE_SECTIONS.reports));
    expect(link?.target).toBe("_blank");
    expect(link?.rel).toBe("noreferrer");
  });
});
