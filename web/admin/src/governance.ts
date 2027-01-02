// SPDX-License-Identifier: AGPL-3.0-only
// Accounts, communities, files, blocked servers and the governance log, as
// contracts/http/admin-governance.yaml gives them, and the checks the pages make before
// they send anything.

export type AccountState = "active" | "suspended" | "deactivated";

/** What the owner of a suspended account, or of a community that is being closed or was
 * taken off the directory, reads in the app about why. */
export interface Told {
  /** One of the reasons of a report (reports.ts). */
  reason?: string;
  message?: string;
}

export interface Account {
  user_id: string;
  /** What everybody sees of it; in a community it can have others (people.tsx). */
  name?: string;
  avatar?: string;
  state: AccountState;
  created_ts?: number;
  suspended_ts?: number;
  appeal_until_ts?: number;
  deactivated_ts?: number;
  note?: string;
  told?: Told;
  tier: "low" | "standard";
  tier_upgrade_ts?: number;
}

export interface AccountAnswer {
  v: 1;
  account: Account;
}

export interface BlockedCommunity {
  space_id: string;
  server_name?: string;
  name?: string;
  note?: string;
  blocked_ts: number;
}

/** A community of this server that was closed and can still be given back. */
export interface ClosingCommunity {
  space_id: string;
  name?: string;
  note?: string;
  told?: Told;
  closed_ts: number;
  dissolves_ts: number;
}

/** A community as this server knows it; of another server's, what that one says. */
export interface KnownCommunity {
  space_id: string;
  server_name: string;
  /** Whether it was created on this server, which can close it; others can be blocked. */
  local: boolean;
  state: "active" | "closing" | "dissolved";
  dissolves_ts?: number;
  listed: boolean;
  blocked: boolean;
  name?: string;
  description?: string;
  avatar?: string;
  owner?: string;
  join_mode?: "open" | "approval" | "invite";
  created_ts?: number;
  member_count: number;
  local_member_count: number;
}

export interface KnownCommunityAnswer {
  v: 1;
  community: KnownCommunity;
}

export interface BlockedServer {
  entry: string;
  note?: string;
  blocked_ts: number;
}

export interface MediaFile {
  claim_id: string;
  mxc_uri: string;
  size: number;
  media_type?: string;
  user_id: string;
  ts: number;
  room_id?: string;
  event_id?: string;
  channel_key?: string;
  quarantined: boolean;
}

/** An entry of the governance log. */
export interface Action {
  action_id: string;
  ts: number;
  actor: string;
  /** A kind of thing, a dot and a verb, like server.block. */
  action: string;
  target: string;
  /** The operator's note; for config.set the new value as JSON. */
  note?: string;
}

/** `disk`, `backup` and `certificates` only from a server that install.sh set up. */
export interface ServerCondition {
  v: 1;
  /**
   * disk_full, mail_failing, sms_failing, sms_spent, oidc_failing, servers_failing,
   * push_failing, relay_failing, directory_failing, disk_low, certificate_late, backup_late,
   * copy_late; new values may come.
   */
  needs: string[];
  /** Absent without a mail server. */
  mail?: Sending;
  /** Absent without an SMS gateway. `daily_budget` 0: none are sent. */
  sms?: Sending & { used_today: number; daily_budget: number };
  /** One for each of Google and Apple that people can log in with; absent without either. */
  oidc?: SigningKeys[];
  /** Absent if there was never anything for another server. */
  servers?: OtherServers;
  /** Absent while nobody has a phone that the push gateway wakes. */
  push?: Push;
  /** Absent without one, or where the server does not know on which machine it is. */
  relay?: Asked;
  /** Absent without one. `ours`: whether it is on this server. */
  directory?: Asked & { host: string; ours: boolean };
  disk?: { free_bytes: number; total_bytes: number };
  /** `days`: after how many without a new one the server says so; 0: never. `copy`: where they
   * are stored in the cloud too, the newest there. */
  backup?: { made_ts?: number; days: number; copy?: { made_ts?: number } };
  certificates?: { name: string; expires_ts: number; late: boolean }[];
}

/** How sending codes has gone by email or by SMS since the server last started. */
export interface Sending {
  /** When it last worked. */
  worked_ts?: number;
  failure?: Failure;
  /** How many recipients were refused in a row. */
  refused: number;
}

/** The tries that failed in a row, and at which step the last one did: connect, login, sender,
 * message or reports; new values may come. */
export interface Failure {
  step: string;
  detail: string;
  since_ts: number;
  last_ts: number;
  count: number;
}

/** How something answers that this server asks. */
export interface Asked {
  /** When it last did. */
  worked_ts?: number;
  /** Absent while it does. */
  failure?: Failure;
}

/** Whether what is written here arrives at other servers. */
export interface OtherServers {
  /** When the last of it was written that has. */
  arrived_ts?: number;
  /** Those that something waits for because they could not be reached. */
  waiting: WaitingServer[];
  /** How many more there are. */
  more: number;
}

export interface WaitingServer {
  server_name: string;
  /** Since when nothing has arrived there. */
  since_ts: number;
  /** When this server tries again by itself. */
  next_ts: number;
}

/** The keys that Google or Apple publishes at `host`, with which the server checks who logs in
 * with an account there. */
export interface SigningKeys {
  /** google or apple; new values may come. */
  provider: string;
  host: string;
  /** When those at hand were fetched, and until when they serve; absent when there are none. */
  fetched_ts?: number;
  serve_until_ts?: number;
  failure?: Failure;
  /** Whether this is among what needs the operator. */
  failing: boolean;
}

/** How the reminders of new messages get to the phones: by way of the push gateway at `gateway`,
 * which is on this server where it is `ours`. */
export interface Push {
  gateway: string;
  ours: boolean;
  phones: Reminders[];
}

export interface Reminders {
  /** ios, android or unifiedpush; new values may come. */
  kind: string;
  /** How many here have such a phone. */
  people: number;
  /** When one last went out to any of them. */
  worked_ts?: number;
  /** Since when none has, while so many `waiting` that it is no accident. */
  since_ts?: number;
  waiting: number;
  /** What the gateway says to a signal of this server, with `since_ts` only. */
  answer?: {
    said: "silent" | "not_gateway" | "broken" | "unknown_app" | "taken";
    detail?: string;
  };
  /** Whether this is among what needs the operator. */
  failing: boolean;
}

export interface Listed<T> {
  v: 1;
  items: T[];
  next_cursor?: string;
}

/** What the directory's operators tell the owner of a community that they took off
 * (directory.yaml, Removal). */
export interface Removal extends Told {
  removed_ts: number;
}

/** A community that its owner lists, and what the directory said about it. */
export interface ListedCommunity {
  space_id: string;
  name?: string;
  /** DirectoryListingState of client-governance.yaml; new values may come. */
  state: string;
  reason?: string;
  /** With the reason removed, once the directory has said it. */
  removal?: Removal;
  since_ts?: number;
  answered_ts?: number;
  next_ts?: number;
}

export interface ListedCommunities extends Listed<ListedCommunity> {
  /** The directory's host name; absent when this server takes part in none. */
  directory?: string;
}

/** common.yaml UserId (events/defs.schema.json user_id), at most 255 characters. */
const USER_ID_RE = /^@[a-z0-9._=/+-]+:(?:[a-z0-9.-]+|\[[0-9a-f:.]+\])(?::[0-9]{1,5})?$/;
/** common.yaml RoomId; in room version 12 it carries no server name. */
const ROOM_ID_RE = /^![A-Za-z0-9._~+/=:-]+$/;
/** directory.yaml SpaceId. */
const LISTED_SPACE_RE = /^![A-Za-z0-9_-]{43}$/;
/** admin-governance.yaml BlockedServerEntry, lower case. */
const ENTRY_RE = /^(?:\*\.)?[a-z0-9.-]+$|^\[[0-9a-f:.]+\]$/;
/** The media ID of the media paths of admin-governance.yaml. */
const MEDIA_ID_RE = /^[A-Za-z0-9_-]{1,255}$/;
/**
 * admin-governance.yaml MediaServerName. Capitals too: anyone can post mxc://Evil.Example/…,
 * and Synapse keeps that file under the name as it is written there.
 */
const MEDIA_SERVER_NAME_RE = /^(?:[A-Za-z0-9.-]+|\[[0-9A-Fa-f:.]+\])(?::[0-9]{1,5})?$/;

export function validUserId(value: string): boolean {
  return value.length <= 255 && USER_ID_RE.test(value);
}

export function validRoomId(value: string): boolean {
  return value.length <= 255 && ROOM_ID_RE.test(value);
}

/** Whether the directory can have a community: of those with older IDs it takes none. */
export function canBeListed(spaceId: string): boolean {
  return LISTED_SPACE_RE.test(spaceId);
}

/** The server of an account ID, with its port if it has one. */
export function serverOf(userId: string): string {
  return userId.slice(userId.indexOf(":") + 1);
}

/** What blocks a server, which is without its port. */
export function withoutPort(serverName: string): string {
  return serverName.replace(/:[0-9]{1,5}$/, "");
}

/** The entry as the module and the directory keep it (lower case), or null when it is none. */
export function blockedServerEntry(value: string): string | null {
  const entry = value.trim().toLowerCase();
  return entry.length <= 255 && ENTRY_RE.test(entry) ? entry : null;
}

/**
 * The server name and media ID of an mxc:// URI, or null when it is none. Each may have
 * 255 characters, as in the paths: a server can have a name so long that the URI has more.
 * As strict as the app, and as the module when it keeps the files of a report.
 */
export function parseMxc(value: string): { serverName: string; mediaId: string } | null {
  const match = /^mxc:\/\/([^/]{1,255})\/([^/]+)$/.exec(value);
  if (match === null) {
    return null;
  }
  const [, serverName = "", mediaId = ""] = match;
  return MEDIA_SERVER_NAME_RE.test(serverName) && MEDIA_ID_RE.test(mediaId)
    ? { serverName, mediaId }
    : null;
}
