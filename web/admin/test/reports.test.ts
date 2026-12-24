// SPDX-License-Identifier: AGPL-3.0-only
// Whom a report leads to: the accounts that the operator can do something about, and the
// servers they can block; never whoever reported.
import { describe, expect, it } from "vitest";
import type { EvidenceItem } from "../src/evidence.tsx";
import { involved, type Report, type ReportTarget } from "../src/reports.ts";

const SPACE = `!${"s".repeat(43)}`;
const HERE = "hs1.usir.test";
const THERE = "hs2.usir.test";
const ALICE = `@alice:${HERE}`;
const BOB = `@bob:${HERE}`;
const MALLORY = `@mallory:${HERE}`;
const EVE = `@eve:${THERE}`;

const community = (server_name: string): ReportTarget => ({
  kind: "community",
  community: { server_name, space_id: SPACE },
});
const dm = (user_id: string): ReportTarget => ({ kind: "dm", user_id });

function report(target: ReportTarget, senders: (string | undefined)[], from?: string): Report {
  return {
    report_id: `r_${"a".repeat(22)}`,
    origin: from === undefined ? "local" : "inbound",
    from_server: from ?? HERE,
    created_ts: 1,
    received_ts: 1,
    target,
    reason: "harassment",
    state: "open",
    evidence_count: senders.length,
    ...(from === undefined ? { reporter: ALICE } : {}),
    evidence: senders.map((sender): EvidenceItem => {
      const item: EvidenceItem = { type: "megolm", status: "verified" };
      return sender === undefined ? item : { ...item, sender };
    }),
  };
}

/** Accounts as "ID reported|owner|n". */
const told = (found: ReturnType<typeof involved>) => ({
  accounts: found.accounts.map(({ userId, reported, owner, sent }) =>
    [userId, ...(reported ? ["reported"] : []), ...(owner ? ["owner"] : []), sent].join(" "),
  ),
  servers: found.servers,
});

describe("whom a report leads to", () => {
  it("is who sent the messages in a community, most of them first, and its owner", () => {
    const found = involved(report(community(HERE), [BOB, MALLORY, undefined, MALLORY]), BOB);
    expect(told(found)).toEqual({
      accounts: [`${MALLORY} 2`, `${BOB} owner 1`],
      servers: [],
    });
    expect(told(involved(report(community(HERE), []), BOB)).accounts).toEqual([`${BOB} owner 0`]);
    expect(involved(report(community(HERE), []))).toEqual({ accounts: [], servers: [] });
  });

  it("is another server where its users did it, or where the community is", () => {
    const found = involved(report(community(THERE), [EVE, BOB, `@carol:hs3.usir.test:8448`]), EVE);
    // Blocking a server covers all its ports.
    expect(told(found)).toEqual({ accounts: [`${BOB} 1`], servers: [THERE, "hs3.usir.test"] });
  });

  it("is the account that was reported in a private chat, with what it sent", () => {
    expect(told(involved(report(dm(MALLORY), [MALLORY, MALLORY])))).toEqual({
      accounts: [`${MALLORY} reported 2`],
      servers: [],
    });
    expect(told(involved(report(dm(EVE), [])))).toEqual({ accounts: [], servers: [THERE] });
  });

  it("knows its own server by what another server reports to it", () => {
    // hs2's user reported one of this server's, or a community of this server.
    expect(told(involved(report(dm(MALLORY), [MALLORY], THERE)))).toEqual({
      accounts: [`${MALLORY} reported 1`],
      servers: [],
    });
    expect(told(involved(report(community(HERE), [EVE, BOB], THERE), BOB))).toEqual({
      accounts: [`${BOB} owner 1`],
      servers: [THERE],
    });
  });

  it("leaves out what is no account ID, which another server's word may have", () => {
    const senders = ["mallory", "@Mallory:hs1.usir.test", "@:", ""];
    expect(involved(report(community(HERE), senders, THERE), "nobody")).toEqual({
      accounts: [],
      servers: [],
    });
  });

  it("never is whoever reported", () => {
    // The module takes no evidence that the reporter sent, so they are nowhere in it.
    const found = involved(report(community(HERE), [MALLORY]), BOB);
    expect(JSON.stringify(found)).not.toContain(ALICE);
  });
});
