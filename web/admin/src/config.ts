// SPDX-License-Identifier: AGPL-3.0-only
// The tunables and invite codes of contracts/http/admin-auth.yaml (WP1), and how the
// pages read what an operator types into a value.

export type TunableType = "boolean" | "integer" | "number" | "string";
export type TunableValue = boolean | number | string;

export interface Tunable {
  /** The one in effect. */
  value: TunableValue;
  /** A lower one that was set and does not count yet: from ``next_from_ts`` on. */
  next_value?: number;
  next_from_ts?: number;
  /** It says how long something is kept: a lower value takes effect only days later. */
  lower_after_days?: number;
  default: TunableValue;
  type: TunableType;
  description: string;
  min?: number;
  max?: number;
  choices?: string[];
}

export interface Config {
  v: 1;
  values: Record<string, Tunable>;
}

/** What the operator set, whether it counts yet or not. */
export function setValue(tunable: Tunable): TunableValue {
  return tunable.next_value ?? tunable.value;
}

/** Whether a value deletes what is older, some days after it is set. */
export function deletesLater(tunable: Tunable, value: TunableValue): boolean {
  return tunable.lower_after_days !== undefined && value < tunable.value;
}

export interface InviteCode {
  v: 1;
  code: string;
  uses: number;
  max_uses?: number;
  expires_ts?: number;
  created_ts: number;
  revoked?: boolean;
}

export interface InvitePage {
  v: 1;
  items: InviteCode[];
  next_cursor?: string;
}

export type InviteState = "usable" | "revoked" | "expired" | "used_up";

export function inviteState(invite: InviteCode, now: number): InviteState {
  if (invite.revoked === true) {
    return "revoked";
  }
  if (invite.expires_ts !== undefined && invite.expires_ts <= now) {
    return "expired";
  }
  if (invite.max_uses !== undefined && invite.uses >= invite.max_uses) {
    return "used_up";
  }
  return "usable";
}

/** The most uses an invite code can have (admin-auth.yaml createInviteCode). */
export const MAX_INVITE_USES = 1_000_000;

/** What a key's number counts, from the end of its name. */
export type Unit = "bytes" | "mib" | "kib" | "days" | "seconds" | "minutes" | "ms" | "percent";

const UNITS: readonly [string, Unit][] = [
  ["_bytes", "bytes"],
  ["_mib", "mib"],
  ["_kib", "kib"],
  ["_days", "days"],
  ["_minutes", "minutes"],
  ["_ms", "ms"],
  ["_s", "seconds"],
  ["_percent", "percent"],
];

export function unitOf(key: string): Unit | null {
  return UNITS.find(([suffix]) => key.endsWith(suffix))?.[1] ?? null;
}

/** The sizes a byte value can be typed in. */
export const SIZE_UNITS = [
  ["B", 1],
  ["KB", 1024],
  ["MB", 1024 ** 2],
  ["GB", 1024 ** 3],
  ["TB", 1024 ** 4],
] as const;

/** The largest unit that writes ``bytes`` as a whole number, for the size input. */
export function sizeUnitOf(bytes: number): (typeof SIZE_UNITS)[number] {
  const found = [...SIZE_UNITS].reverse().find(([, size]) => bytes !== 0 && bytes % size === 0);
  return found ?? SIZE_UNITS[0];
}

export type Problem = "type" | "min" | "max" | "choice";

/** What an operator typed for a tunable, as the value the module takes, or why it is none. */
export function parseValue(
  tunable: Tunable,
  typed: string | boolean,
): { value: TunableValue } | { problem: Problem } {
  if (tunable.type === "boolean") {
    return typeof typed === "boolean" ? { value: typed } : { problem: "type" };
  }
  if (typeof typed === "boolean") {
    return { problem: "type" };
  }
  if (tunable.type === "string") {
    return tunable.choices !== undefined && !tunable.choices.includes(typed)
      ? { problem: "choice" }
      : { value: typed };
  }
  const text = typed.trim();
  const number =
    tunable.type === "integer"
      ? /^-?\d+$/.test(text)
        ? Number(text)
        : Number.NaN
      : /^-?(\d+\.?\d*|\.\d+)$/.test(text)
        ? Number(text)
        : Number.NaN;
  if (!Number.isFinite(number) || (tunable.type === "integer" && !Number.isSafeInteger(number))) {
    return { problem: "type" };
  }
  if (tunable.min !== undefined && number < tunable.min) {
    return { problem: "min" };
  }
  if (tunable.max !== undefined && number > tunable.max) {
    return { problem: "max" };
  }
  return { value: number };
}

/** The tunables of the self-hosted server's pages (plan: retention, storage, invite codes). */
export const RETENTION_KEYS = [
  "retention.dm_days",
  "retention.other_days",
  "community.retention_default_days",
  "community.retention_min_days",
  "community.retention_max_days",
  "community.dissolved_days",
  "media.system_days",
  "governance.report_retention_days",
] as const;

export const STORAGE_KEYS = [
  "media.account_bytes",
  "media.community_bytes",
  "media.member_bytes",
  "media.max_file_bytes",
  "media.system_max_file_bytes",
  "media.system_daily_bytes",
  "relay.max_file_mib",
  "governance.report_files_bytes",
] as const;

export const INVITE_REQUIRED = "auth.invite_code_required";

/** The registration methods of client-auth.yaml, as their switches are named. */
export const METHODS = ["email", "phone", "google", "apple", "key"] as const;
export type MethodName = (typeof METHODS)[number];

const SIZE_RE = /^\s*(\d+(?:\.\d+)?|\.\d+)\s*(B|KB|MB|GB|TB)\s*$/;

/** A size as the page edits it: an amount and a unit, such as "5 GB". */
export function sizeDraft(bytes: number): string {
  const [name, size] = sizeUnitOf(bytes);
  return `${bytes / size} ${name}`;
}

/** The bytes of a size typed as an amount and a unit, as text for parseValue; anything
 * else unchanged, which parseValue then says is no number. */
export function bytesOf(draft: string): string {
  const match = SIZE_RE.exec(draft);
  if (match === null) {
    return draft;
  }
  const [, amount = "", name = "B"] = match;
  const size = SIZE_UNITS.find(([unit]) => unit === name)?.[1] ?? 1;
  return String(Math.round(Number(amount) * size));
}
