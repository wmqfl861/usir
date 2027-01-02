// SPDX-License-Identifier: AGPL-3.0-only
// What the console says to do about a report: something for every reason, only what can be
// done where the community or the account is, and only as long as nobody has dealt with it.
import { render } from "preact";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { ListingAdvice, ReportAdvice } from "../src/advice.tsx";
import { REPORT_REASONS, type Report } from "../src/reports.ts";
import { ADVICE_TEXT as A, reasonLabel } from "../src/strings.ts";

const HERE = "hs1.usir.test";
const THERE = "hs2.usir.test";
const space = (server_name: string): Report["target"] => ({
  kind: "community",
  community: { server_name, space_id: `!${"s".repeat(43)}` },
});
const person = (server: string): Report["target"] => ({ kind: "dm", user_id: `@li:${server}` });

let root: HTMLElement;

beforeEach(() => {
  root = document.createElement("div");
});

afterEach(() => {
  render(null, root);
});

/** What it says to do, in lines; the first one goes by the reason. */
function todo(about: Partial<Report> = {}): string[] {
  const report: Report = {
    report_id: `r_${"a".repeat(22)}`,
    origin: "local",
    from_server: HERE,
    created_ts: 1_765_000_000_000,
    received_ts: 1_765_000_000_000,
    target: space(HERE),
    reason: "spam",
    state: "open",
    evidence_count: 1,
    verified_count: 1,
    verified_here_count: 1,
    evidence: [],
    ...about,
  };
  render(<ReportAdvice report={report} />, root);
  return lines();
}

const lines = () => [...root.querySelectorAll("dd p")].map((line) => line.textContent ?? "");
const details = () => root.querySelector("details");

describe("the advice about a report", () => {
  it.each(REPORT_REASONS)("says what to look at and what to do about %s", (reason) => {
    const { look, act } = A.reasons[reason];
    expect(todo({ reason })).toEqual([act]);
    expect(root.querySelector("summary")?.textContent).toBe(A.summary(reasonLabel(reason)));
    expect(root.querySelector("dd")?.textContent).toBe(look);
    // Nobody may open evidence of harm to minors before they have read what not to do with it.
    expect(details()?.open).toBe(reason === "minors");
  });

  it("takes a reason that only a later version has for something else", () => {
    expect(todo({ reason: "a_new_one" })).toEqual([A.reasons.other.act]);
    expect(root.querySelector("summary")?.textContent).toBe(A.summary(reasonLabel("other")));
  });

  it("says what is left to do about a community of another server", () => {
    const { act } = A.reasons.spam;
    expect(todo({ target: space(THERE) })).toEqual([act, A.communityElsewhere(THERE)]);
    // Another server hands over what was reported about a community or an account of this one.
    expect(todo({ target: space(HERE), origin: "inbound", from_server: THERE })).toEqual([act]);
  });

  it("says that the messages of a private chat stay, and where the account is", () => {
    const { act } = A.reasons.spam;
    expect(todo({ target: person(HERE) })).toEqual([act, A.privateChat]);
    expect(todo({ target: person(THERE) })).toEqual([act, A.accountElsewhere(THERE)]);
    const inbound = { target: person(HERE), origin: "inbound", from_server: THERE } as const;
    expect(todo(inbound)).toEqual([act, A.privateChat]);
  });

  it("warns when this server has confirmed none of the evidence", () => {
    const { act } = A.reasons.spam;
    // Another server's word for it is no more than a lead either.
    expect(todo({ verified_here_count: 0 })).toEqual([act, A.unconfirmed]);
    expect(todo({ evidence_count: 0, verified_count: 0, verified_here_count: 0 })).toEqual([act]);
  });
});

describe("the advice about a report on a community in the directory", () => {
  it("says what the directory can do, and what more there is on this server", () => {
    render(<ListingAdvice reason="scam" />, root);
    expect(root.querySelector("dd")?.textContent).toBe(A.reasons.scam.look);
    expect(lines()).toEqual([A.listing]);
    expect(details()?.open).toBe(false);
  });

  it("says at once what not to do about harm to minors", () => {
    render(<ListingAdvice reason="minors" />, root);
    expect(root.querySelector("dd")?.textContent).toBe(A.reasons.minors.look);
    expect(lines()).toEqual([A.listing, A.minorsListing]);
    expect(details()?.open).toBe(true);
  });
});
