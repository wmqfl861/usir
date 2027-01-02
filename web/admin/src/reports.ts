// SPDX-License-Identifier: AGPL-3.0-only
// This server's reports, as contracts/http/admin-governance.yaml gives them: the list
// (listReports), one report (getReport), the content of its evidence
// (decryptReportEvidence), its messages that an operator deletes (deleteReportedMessages)
// and its resolution (resolveReport, reopenReport).

import type { EvidenceItem } from "./evidence.tsx";
import { serverOf, type Told, validUserId, withoutPort } from "./governance.ts";

export type ReportState = "open" | "resolved";
export type ReportOrigin = "local" | "inbound";
export type ReportOutcome = "no_action" | "action_taken" | "invalid";

export const REPORT_OUTCOMES: readonly ReportOutcome[] = ["no_action", "action_taken", "invalid"];

/** client-governance.yaml ReportReason: the words that there are now, as the app offers them. */
export const REPORT_REASONS = [
  "spam",
  "scam",
  "harassment",
  "hate",
  "violence",
  "sexual",
  "minors",
  "illegal",
  "impersonation",
  "other",
] as const;

export type ReportReason = (typeof REPORT_REASONS)[number];

export function isReason(word: string | undefined): word is ReportReason {
  return REPORT_REASONS.some((reason) => reason === word);
}

/** public-governance.yaml ReportId: the number that the app shows to who reported. */
const REPORT_ID_RE = /^r_[A-Za-z0-9_-]{22}$/;

export function validReportId(value: string): boolean {
  return REPORT_ID_RE.test(value);
}

/** ReportedTarget; a private chat's room goes when the content is deleted. */
export type ReportTarget =
  | { kind: "community"; community: { server_name: string; space_id: string } }
  | { kind: "dm"; room_id?: string; user_id: string };

export interface ReportSummary {
  report_id: string;
  origin: ReportOrigin;
  from_server: string;
  created_ts: number;
  received_ts: number;
  target: ReportTarget;
  reason: string;
  listed?: boolean;
  state: ReportState;
  evidence_count: number;
  verified_count?: number;
  /** How many of those this server checked itself; the others are from_server's word. */
  verified_here_count?: number;
}

export interface HandedOver {
  kind: "community_server" | "peer_server" | "directory";
  server_name: string;
  state: "pending" | "picked_up" | "refused" | "expired";
}

export interface Resolution {
  outcome: ReportOutcome;
  note?: string;
  ts: number;
}

/** A message that an operator deleted, and what was written about it. */
export interface DeletedMessage {
  event_id: string;
  deleted_ts: number;
  note?: string;
  told?: Told;
}

/** What an account looks like to others. */
export interface Look {
  name?: string;
  avatar?: string;
}

/** Somebody in a report, as the others there see them by now. */
export interface Person extends Look {
  user_id: string;
  /** What they looked like when they sent the messages and when the report came in, as far as
   * that is something else. */
  before?: Look[];
}

export interface Report extends ReportSummary {
  source_report_id?: string;
  reporter?: string;
  comment?: string;
  evidence: EvidenceItem[];
  evidence_viewed_ts?: number;
  deleted_messages?: DeletedMessage[];
  /** The reported account and the senders, as far as there is more to say than the ID. */
  people?: Person[];
  /** What the community was called and looked like when the report came in, as far as that is
   * something else now. */
  community_before?: { name?: string; description?: string; avatar?: string };
  handed_over?: HandedOver[];
  resolution?: Resolution;
}

export interface ReportPage {
  v: 1;
  items: ReportSummary[];
  next_cursor?: string;
}

export interface ReportAnswer {
  v: 1;
  report: Report;
}

export interface EvidenceAnswer {
  v: 1;
  evidence: EvidenceItem[];
}

/** What deleteReportedMessages answers: the messages that were gone before. */
export interface DeletionAnswer {
  v: 1;
  gone: string[];
}

/** One that an operator can delete. */
export type Message = EvidenceItem & { event_id: string };

/** What happens in a channel without being a message, such as somebody's name there. */
const NO_MESSAGE = /^m\.room\.(?!message$)/;

/**
 * The messages that an operator can delete, of a report whose content is ``shown``: those
 * that this server found to be real, in the channels of a community created on it, and that
 * no operator deleted yet. The server has the last word.
 */
export function deletable(report: Report, shown: readonly EvidenceItem[]): Message[] {
  const { target, origin, from_server } = report;
  // Another server hands over only what was reported about a community of this one.
  if (target.kind !== "community") {
    return [];
  }
  const { community } = target;
  if (origin === "local" && community.server_name !== from_server) {
    return [];
  }
  const deleted = new Set(report.deleted_messages?.map(({ event_id }) => event_id));
  return shown.filter(
    (item): item is Message =>
      item.event_id !== undefined &&
      !deleted.has(item.event_id) &&
      item.content !== undefined &&
      item.status === "verified" &&
      (origin === "local" || item.verified_by !== from_server) &&
      item.room_id !== community.space_id &&
      !NO_MESSAGE.test(item.event_type ?? ""),
  );
}

/** An account of this server in a report, and what it has to do with it. */
export interface Involved {
  userId: string;
  reported: boolean;
  owner: boolean;
  /** How many of the messages in the evidence it sent. */
  sent: number;
}

/**
 * Whom an operator can do something about: the accounts of this server, and the other
 * servers, that were reported or that sent what was reported. ``owner`` is the community's.
 * Whoever reported is not among them, as nobody can cite their own messages.
 */
export function involved(
  report: Report,
  owner?: string,
): { accounts: Involved[]; servers: string[] } {
  const { target, evidence } = report;
  const theirs =
    target.kind === "community" ? target.community.server_name : serverOf(target.user_id);
  // Another server hands a report over to the server that was reported.
  const own = report.origin === "local" ? report.from_server : theirs;
  const people = new Map<string, Involved>();
  const person = (userId: string): Involved => {
    const known = people.get(userId) ?? { userId, reported: false, owner: false, sent: 0 };
    people.set(userId, known);
    return known;
  };
  if (target.kind === "dm") {
    person(target.user_id).reported = true;
  }
  for (const { sender } of evidence) {
    if (sender !== undefined && validUserId(sender)) {
      person(sender).sent += 1;
    }
  }
  if (owner !== undefined && validUserId(owner)) {
    person(owner).owner = true;
  }
  const all = [...people.values()].sort((a, b) => b.sent - a.sent);
  const servers = [theirs, ...all.map(({ userId }) => serverOf(userId))]
    .filter((server) => server !== own)
    .map(withoutPort);
  return {
    accounts: all.filter(({ userId }) => serverOf(userId) === own),
    servers: [...new Set(servers)],
  };
}
