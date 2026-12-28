// SPDX-License-Identifier: AGPL-3.0-only
// Whom a report leads to: the accounts that the operator can do something about, and the
// servers they can block; never whoever reported. And which of its messages the operator
// can delete.
import { describe, expect, it } from "vitest";
import type { EvidenceItem } from "../src/evidence.tsx";
import { deletable, involved, type Report, type ReportTarget } from "../src/reports.ts";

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

describe("which messages of a report can be deleted", () => {
  const message = (about: Partial<EvidenceItem> = {}): EvidenceItem => ({
    type: "room",
    status: "verified",
    verified_by: HERE,
    room_id: `!${"c".repeat(43)}`,
    event_id: "$one",
    event_type: "m.room.message",
    content: { body: "hi" },
    ...about,
  });
  /** The IDs of those that can be. */
  const ids = (of: Report, ...shown: EvidenceItem[]) =>
    deletable(of, shown).map(({ event_id }) => event_id);
  const here = report(community(HERE), []);

  it("are those in the channels of a community of this server", () => {
    expect(ids(here, message(), message({ event_id: "$two", type: "megolm" }))).toEqual([
      "$one",
      "$two",
    ]);
    // A poll or a sticker is one, too.
    expect(ids(here, message({ event_type: "org.example.poll" }))).toEqual(["$one"]);
    expect(ids(report(community(THERE), []), message())).toEqual([]);
    expect(ids(report(dm(MALLORY), []), message())).toEqual([]);
    expect(ids(here, message({ room_id: SPACE }))).toEqual([]);
  });

  it("are those that this server found, with their content on the page", () => {
    const { content: _content, ...unseen } = message();
    const { event_id: _id, ...lead } = message({ type: "direct" });
    const missing = message({ status: "failed", failure: "not_found" });
    expect(ids(here, unseen, lead, missing, message({ status: "unverified" }))).toEqual([]);
    // What another server handed over it also looked up itself, or did not find.
    const handed = report(community(HERE), [], THERE);
    expect(ids(handed, message(), message({ event_id: "$two", verified_by: THERE }))).toEqual([
      "$one",
    ]);
  });

  it("are none that are no messages, and none that are deleted already", () => {
    for (const event_type of ["m.room.member", "m.room.name", "m.room.redaction"]) {
      expect(ids(here, message({ event_type }))).toEqual([]);
    }
    const done = { ...here, deleted_messages: [{ event_id: "$one", deleted_ts: 1 }] };
    expect(ids(done, message(), message({ event_id: "$two" }))).toEqual(["$two"]);
  });
});
