// SPDX-License-Identifier: AGPL-3.0-only
// This server's reports, as contracts/http/admin-governance.yaml gives them: the list
// (listReports), one report (getReport), the content of its evidence
// (decryptReportEvidence) and its resolution (resolveReport, reopenReport).

import type { EvidenceItem } from "./evidence.tsx";

export type ReportState = "open" | "resolved";
export type ReportOrigin = "local" | "inbound";
export type ReportOutcome = "no_action" | "action_taken" | "invalid";

export const REPORT_OUTCOMES: readonly ReportOutcome[] = ["no_action", "action_taken", "invalid"];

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
  state: "pending" | "picked_up" | "expired";
}

export interface Resolution {
  outcome: ReportOutcome;
  note?: string;
  ts: number;
}

export interface Report extends ReportSummary {
  source_report_id?: string;
  reporter?: string;
  comment?: string;
  evidence: EvidenceItem[];
  evidence_viewed_ts?: number;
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
