// SPDX-License-Identifier: AGPL-3.0-only
// The page's texts in its language (language.ts), which are in texts/, and which of them a
// failed call gets.

import {
  USIR_AUTH_OWNS_COMMUNITIES,
  USIR_COMMUNITY_DISSOLVED,
  USIR_COMMUNITY_NOT_FOUND,
  USIR_GOVERNANCE_APPEAL_PERIOD,
  USIR_GOVERNANCE_IS_LOCAL,
  USIR_GOVERNANCE_NOT_LOCAL,
  USIR_GOVERNANCE_NOT_SUSPENDED,
} from "../../shared/error_codes.ts";
import { ApiError } from "./api.ts";
import { DirectoryError, isOutdated, type ListingStatus } from "./directory.ts";
import type { Action } from "./governance.ts";
import { LANGUAGE, type Language } from "./language.ts";
import type { ReportReason } from "./reports.ts";
import * as en from "./texts/en.ts";
import * as zh from "./texts/zh.ts";

/** The same texts in another language: the same names, taking the same arguments. */
type Like<T> = T extends string
  ? string
  : T extends (...args: infer Args) => string
    ? (...args: Args) => string
    : { readonly [Key in keyof T]: Like<T[Key]> };

export type Texts = Like<typeof zh>;

const TEXTS: Readonly<Record<Language, Texts>> = { zh, en };

/** The languages of the console, which are those of the app. */
export const LANGUAGES: readonly Language[] = ["zh", "en"];

/** In both, whatever the page is in (letters.ts). */
export const LETTERS: Readonly<Record<Language, Texts["LETTERS"]>> = {
  zh: zh.LETTERS,
  en: en.LETTERS,
};

export const {
  ACCOUNT_STATES,
  ACCOUNT_TEXT,
  ACCOUNT_TIERS,
  ACTION_KINDS,
  ACTION_LABELS,
  ADMIN_TEXT,
  ADVICE_TEXT,
  ANNOUNCEMENT_TEXT,
  CLOSING_TEXT,
  CODES_TEXT,
  COMMON_TEXT,
  COMMUNITY_TEXT,
  CONDITION_TEXT,
  CONFIG_GROUPS,
  CONFIG_TEXT,
  CONNECTIONS_TEXT,
  CONTACT_TEXT,
  DELETION_TEXT,
  DIRECTORY_ACTION_LABELS,
  DIRECTORY_LOG_TEXT,
  DIRECTORY_TEXT,
  EVIDENCE_LABELS,
  FAILURE_LABELS,
  FILE_TEXT,
  GUIDE_SECTIONS,
  HANDED_OVER_KINDS,
  HANDED_OVER_STATES,
  INVITE_STATES,
  INVITE_TEXT,
  JOIN_MODES,
  LANG_LABELS,
  LISTED_TEXT,
  LOG_TEXT,
  LOGINS_TEXT,
  MEDIA_TEXT,
  METHOD_LABELS,
  OIDC_TEXT,
  ONE_UNIT,
  OUTCOME_LABELS,
  OVERVIEW_TEXT,
  PUSH_TEXT,
  REPORT_TEXT,
  SERVER_TEXT,
  SUBJECT_TEXT,
  TEXT,
  TOLD_TEXT,
  TUNABLE_LABELS,
  UNIT_LABELS,
  UPDATE_TEXT,
} = TEXTS[LANGUAGE];

const {
  DIRECTORY_TITLES,
  LISTING_HINTS,
  LISTING_STATES,
  LOCALE,
  PAGE_TITLES,
  REFUSAL_TEXT,
  REFUSALS,
} = TEXTS[LANGUAGE];

export type Notice =
  "linkInvalid" | "sessionEnded" | "rateLimited" | "network" | "loggedOut" | "allEnded" | "unknown";

export const NOTICES: Readonly<Record<Notice, string>> = TEXTS[LANGUAGE].NOTICES;

export const STATUS_LABELS: Readonly<Record<ListingStatus, string>> = TEXTS[LANGUAGE].STATUS_LABELS;

const REASON_LABELS: Readonly<Record<ReportReason, string>> = TEXTS[LANGUAGE].REASON_LABELS;

/** One of ``texts`` by a name that came from a server, which may be a new one. */
function known(texts: Readonly<Record<string, string>>, name: string): string | undefined {
  return Object.hasOwn(texts, name) ? texts[name] : undefined;
}

/** Whole sentences, one after the other; what does not apply is false. */
export function sentences(...parts: readonly (string | false)[]): string {
  return parts.filter((part) => part !== false && part !== "").join(COMMON_TEXT.sentenceGap);
}

/** The pages, in the order of the list. */
export const PAGES = (
  [
    "",
    "reports",
    "accounts",
    "communities",
    "media",
    "servers",
    "announcements",
    "contact",
    "invites",
    "retention",
    "storage",
    "settings",
    "log",
  ] as const
).map((path) => ({ path, title: PAGE_TITLES[path] }));

/** The directory's pages, only in the official server's backend. */
export const DIRECTORY_PAGES = (
  [
    "directory",
    "directory/review",
    "directory/reports",
    "directory/servers",
    "directory/keywords",
    "directory/categories",
    "directory/log",
  ] as const
).map((path) => ({ path, title: DIRECTORY_TITLES[path] }));

/** What to tell the operator about a failed call; ``login`` for the exchange of a link. */
export function noticeFor(error: unknown, during: "login" | "session"): Notice {
  if (!(error instanceof ApiError)) {
    return "unknown";
  }
  if (error.status === 0) {
    return "network";
  }
  if (error.status === 429) {
    return "rateLimited";
  }
  if (error.status === 401 || error.status === 400) {
    return during === "login" ? "linkInvalid" : "sessionEnded";
  }
  return "unknown";
}

/** What to tell the operator about a failed call to this server's admin API. */
export function adminNotice(error: unknown): string {
  if (!(error instanceof ApiError)) {
    return NOTICES.unknown;
  }
  switch (error.status) {
    case 0:
      return NOTICES.network;
    case 400:
      return ADMIN_TEXT.badRequest;
    case 404:
      return ADMIN_TEXT.notKnown;
    case 409:
      return ADMIN_TEXT.conflict;
    case 413:
      return COMMON_TEXT.tooLong;
    case 429:
      return ADMIN_TEXT.tooMany;
    default:
      return NOTICES.unknown;
  }
}

/** What to tell the operator about a report that could not be looked up by its number. */
export function reportLookupNotice(error: unknown): string {
  return error instanceof ApiError && error.status === 404
    ? REPORT_TEXT.unknownId
    : adminNotice(error);
}

/** What to tell the operator when the messages of a report could not all be deleted. */
export function deletionNotice(error: unknown): string {
  if (error instanceof ApiError) {
    if ([USIR_COMMUNITY_DISSOLVED, USIR_COMMUNITY_NOT_FOUND].includes(error.errcode)) {
      return DELETION_TEXT.dissolved;
    }
    if (error.errcode === "M_INVALID_PARAM") {
      return DELETION_TEXT.refused;
    }
    if (error.status >= 500) {
      return DELETION_TEXT.brokeOff;
    }
  }
  return adminNotice(error);
}

/** What to tell the operator about a failed call on an account. */
export function accountNotice(error: unknown): string {
  if (error instanceof ApiError) {
    switch (error.errcode) {
      case USIR_GOVERNANCE_APPEAL_PERIOD: {
        const until = error.params.appeal_until_ts;
        return typeof until === "number"
          ? ACCOUNT_TEXT.inAppeal(formatTime(until))
          : ADMIN_TEXT.conflict;
      }
      case USIR_AUTH_OWNS_COMMUNITIES: {
        const count = error.params.count;
        return ACCOUNT_TEXT.ownsCommunities(typeof count === "number" ? count : 1);
      }
      case USIR_GOVERNANCE_NOT_SUSPENDED:
        return ACCOUNT_TEXT.notSuspended;
      case USIR_GOVERNANCE_NOT_LOCAL:
        return ACCOUNT_TEXT.notLocal;
      case "M_INVALID_PARAM":
        return ACCOUNT_TEXT.invalid;
    }
    if (error.status === 404) {
      return ACCOUNT_TEXT.notFound;
    }
  }
  return adminNotice(error);
}

/** What to tell the operator when the login passphrase could not be removed. */
export function loginGuardNotice(error: unknown): string {
  return error instanceof ApiError && error.status === 404
    ? ACCOUNT_TEXT.noGuard
    : accountNotice(error);
}

/** What to tell the operator about a failed call on a community. */
export function communityNotice(error: unknown): string {
  if (error instanceof ApiError) {
    switch (error.errcode) {
      case USIR_GOVERNANCE_NOT_LOCAL:
        return COMMUNITY_TEXT.notLocal;
      case USIR_GOVERNANCE_IS_LOCAL:
        return COMMUNITY_TEXT.isLocal;
      case USIR_COMMUNITY_NOT_FOUND:
        return COMMUNITY_TEXT.notFound;
      case USIR_COMMUNITY_DISSOLVED:
        return COMMUNITY_TEXT.dissolved;
    }
  }
  return adminNotice(error);
}

/** What to tell the operator when a community that is being closed cannot be given back. */
export function closingNotice(error: unknown): string {
  return error instanceof ApiError && error.errcode === "M_NOT_FOUND"
    ? CLOSING_TEXT.notClosing
    : communityNotice(error);
}

/** What to tell the operator about a failed list of a community's files. */
export function filesNotice(error: unknown): string {
  if (error instanceof ApiError) {
    if (error.errcode === USIR_COMMUNITY_NOT_FOUND) {
      return MEDIA_TEXT.noCommunity;
    }
    if (error.errcode === "M_UNRECOGNIZED") {
      return MEDIA_TEXT.noFileList;
    }
  }
  return adminNotice(error);
}

/** What to tell the operator about a failed delisting in the directory. */
export function delistNotice(error: unknown): string {
  if (error instanceof DirectoryError && error.status === 404 && !error.noDirectory) {
    return COMMUNITY_TEXT.notListed;
  }
  return directoryNotice(error);
}

/** What to tell the operator about a failed call on a file. */
export function mediaNotice(error: unknown): string {
  if (error instanceof ApiError) {
    if (error.errcode === USIR_GOVERNANCE_NOT_LOCAL) {
      return MEDIA_TEXT.notLocal;
    }
    if (error.status === 404) {
      return MEDIA_TEXT.notFound;
    }
    if (error.status === 502) {
      return error.errcode === "M_TOO_LARGE" ? MEDIA_TEXT.tooLarge : MEDIA_TEXT.unreachable;
    }
  }
  return adminNotice(error);
}

/** What to tell the operator about a failed call on the list of blocked servers. */
export function serverNotice(error: unknown): string {
  if (error instanceof ApiError) {
    if (error.errcode === "M_INVALID_PARAM") {
      return SERVER_TEXT.own;
    }
    if (error.status === 404) {
      return SERVER_TEXT.notFound;
    }
  }
  return adminNotice(error);
}

/** What to tell the operator about a failed call on the tunables. */
export function configNotice(error: unknown): string {
  if (error instanceof ApiError && error.errcode === "M_INVALID_PARAM") {
    return CONFIG_TEXT.refused;
  }
  return adminNotice(error);
}

/** What to tell the operator about a failed call on the announcements. */
export function announcementNotice(error: unknown): string {
  if (error instanceof ApiError) {
    if (error.status === 413) {
      return ANNOUNCEMENT_TEXT.full;
    }
    if (error.status === 404) {
      return ANNOUNCEMENT_TEXT.gone;
    }
  }
  return adminNotice(error);
}

/** What to tell the operator about a failed call on the invite codes. */
export function inviteNotice(error: unknown): string {
  if (error instanceof ApiError && error.status === 404) {
    return INVITE_TEXT.notFound;
  }
  return adminNotice(error);
}

/** What to tell the operator about a failed call to the directory. */
export function directoryNotice(error: unknown): string {
  if (error instanceof DirectoryError) {
    if (error.noDirectory) {
      return DIRECTORY_TEXT.noDirectory;
    }
    if (isOutdated(error)) {
      return DIRECTORY_TEXT.changed;
    }
    switch (error.status) {
      case 0:
        return DIRECTORY_TEXT.unreachable;
      case 400:
        return DIRECTORY_TEXT.badRequest;
      case 401:
        return DIRECTORY_TEXT.refused;
      case 404:
        return DIRECTORY_TEXT.notKnown;
      case 413:
        return DIRECTORY_TEXT.tooLong;
      case 429:
        return NOTICES.rateLimited;
      default:
        return DIRECTORY_TEXT.failed;
    }
  }
  if (error instanceof ApiError && error.status === 0) {
    return NOTICES.network;
  }
  if (error instanceof ApiError && error.status === 429) {
    return NOTICES.rateLimited;
  }
  return NOTICES.unknown;
}

/** What an action was done to, in words where the bare target would say little. */
export function actionTarget({ action, target }: Action): string {
  if (action.startsWith("invite.")) {
    return LOG_TEXT.invite(target);
  }
  if (action === "directory.session") {
    return LOG_TEXT.directorySession(target);
  }
  if (action === "session.start" || action === "session.end") {
    return LOG_TEXT.login(target);
  }
  if (action === "session.end_all") {
    return LOG_TEXT.sessions(target);
  }
  const label = action === "config.set" ? TUNABLE_LABELS[target] : undefined;
  return label === undefined ? target : LOG_TEXT.tunable(label, target);
}

/** The name of a language tag; a tag the form does not offer stands for itself. */
export function langLabel(tag: string): string {
  return Object.hasOwn(LANG_LABELS, tag) ? (LANG_LABELS[tag] as string) : tag;
}

/** A file size in bytes, KB, MB or GB (of 1024). */
export function formatSize(bytes: number): string {
  const units = ["KB", "MB", "GB", "TB"];
  if (bytes < 1024) {
    return `${bytes} B`;
  }
  let value = bytes / 1024;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit += 1;
  }
  return `${value < 10 ? value.toFixed(1) : Math.round(value)} ${units[unit]}`;
}

/** Where a report came from. */
export const ORIGIN_LABELS = {
  local: REPORT_TEXT.local,
  inbound: REPORT_TEXT.inbound,
} as const;

/** What a state means to the operator; one that is not known here says as much as waiting. */
export function listingState(state: string): { label: string; hint?: string | undefined } {
  return {
    label: known(LISTING_STATES, state) ?? LISTING_STATES.waiting,
    hint: known(LISTING_HINTS, state),
  };
}

/** Why the directory refused a community. */
export function refusal(reason: string | undefined): string {
  return reason === undefined
    ? REFUSAL_TEXT.noReason
    : (known(REFUSALS, reason) ?? REFUSAL_TEXT.other(reason));
}

export function reasonLabel(reason: string): string {
  return known(REASON_LABELS, reason) ?? REASON_LABELS.other;
}

/** The contract may add words: they show as they are. */
export function failureLabel(word: string): string {
  return known(FAILURE_LABELS, word.startsWith("message_") ? "message_" : word) ?? word;
}

/** The last time that a browser has a date for (ECMAScript, "Time Values and Time Range"). */
const LAST_DATE = 8_640_000_000_000_000;

/** A time in the operator's words. In what others send, such as the time that another server
 * gives to its message, it may be any number, also one without a date. */
export function formatTime(ts: number): string {
  if (ts > LAST_DATE) {
    return COMMON_TEXT.noDate;
  }
  return new Intl.DateTimeFormat(LOCALE, { dateStyle: "medium", timeStyle: "short" }).format(
    new Date(ts),
  );
}
