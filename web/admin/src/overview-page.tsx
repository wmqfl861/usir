// SPDX-License-Identifier: AGPL-3.0-only
// The first page: codes, a disk, backups or a certificate that need the operator; a clock that
// does not agree with the one here; what waits on this server (open reports, suspended
// accounts), and in the directory where this backend manages it (communities to review, open
// reports); what the server blocks, which listed communities the directory has not got, which
// communities are being closed, what will soon be kept for less time, how registering is set,
// how users reach the operator, who is logged in to this backend, whether codes go out, what it
// can reach, how the disk, the backups and the certificates are, and the server's version.
// Reports about harm to minors come first: where some are open, they have a line of their
// own, which leads to them alone. The counts of this server are those of each list's first
// page; each links to its page. A list that cannot be read says so and leaves the others.

import type { JSX } from "preact";
import { useEffect, useState } from "preact/hooks";
import type { AdminApi } from "./api.ts";
import { CLOSING_PATH, ClosingNotice } from "./closing-communities.tsx";
import {
  ClockNotice,
  CodesSection,
  ConditionNotice,
  ConditionSection,
  KeysSection,
  RemindersSection,
} from "./condition.tsx";
import { type Config, INVITE_REQUIRED, METHODS } from "./config.ts";
import { formatValue } from "./config-pages.tsx";
import { ConnectionsSection, TryAgain } from "./connections.tsx";
import { CONTACT_PATH, type Contact } from "./contact.ts";
import { ContactSection } from "./contact-page.tsx";
import type { DirectoryApi, DirectoryWaiting } from "./directory.ts";
import type { ClosingCommunity, Listed, ServerCondition } from "./governance.ts";
import { Logins } from "./logins.tsx";
import type { Go } from "./places.ts";
import type { ReportReason } from "./reports.ts";
import { hrefOf, type PagePath } from "./routes.ts";
import { type OpenSessions, SESSIONS_PATH } from "./session.ts";
import {
  adminNotice,
  COMMON_TEXT as C,
  CLOSING_TEXT,
  formatTime,
  METHOD_LABELS,
  OVERVIEW_TEXT as O,
  TUNABLE_LABELS,
} from "./strings.ts";
import { type Read, useFailure } from "./ui.tsx";
import { ServerVersion } from "./update-notice.tsx";
import type { Updates } from "./updates.ts";

export interface OverviewPageProps {
  api: AdminApi;
  directory: DirectoryApi;
  /** Whether this backend manages the directory; null while that is being asked. */
  hasDirectory: boolean | null;
  /** Read by the frame, which shows a missing security update on every page. */
  updates: Read<Updates>;
  readUpdates: () => void;
  onSessionEnded: () => void;
  /** After the operator ended every login, their own included. */
  onAllEnded: () => void;
  onNavigate: Go;
}

interface FirstPage {
  items: unknown[];
  next_cursor?: string;
  directory?: string;
}

/** A line about what ``T`` counts. */
interface Line<T> {
  name: string;
  label: string;
  page: PagePath;
  /** Of the page, only what was reported for this. */
  about?: ReportReason;
  /** Without it the line is always there, with it once the answer says so. */
  when?: (answer: T) => boolean;
}

const MINORS = "minors";
const CONDITION_PATH = "/condition";

const REPORTS: readonly (Line<FirstPage> & { path: string })[] = [
  { name: "reports", label: O.reports, path: "/reports?state=open", page: "reports" },
  {
    name: "reports_minors",
    label: O.minors,
    path: `/reports?state=open&reason=${MINORS}`,
    page: "reports",
    about: MINORS,
    when: ({ items }) => items.length > 0,
  },
];

const COUNTS: readonly (Line<FirstPage> & { path: string })[] = [
  ...REPORTS,
  { name: "accounts", label: O.suspended, path: "/accounts?state=suspended", page: "accounts" },
  {
    name: "unlisted",
    label: O.unlisted,
    path: "/listed_communities?problems=true",
    page: "communities",
    // A server without a directory lists nothing.
    when: (listed) => listed.directory !== undefined,
  },
  { name: "servers", label: O.blockedServers, path: "/blocked_servers", page: "servers" },
  {
    name: "communities",
    label: O.blockedCommunities,
    path: "/blocked_communities",
    page: "communities",
  },
];

/** The directory's, after this server's own reports: it counts them itself. */
const DIRECTORY_COUNTS: readonly (Line<DirectoryWaiting> & {
  queue: Exclude<keyof DirectoryWaiting, "v">;
})[] = [
  {
    name: "directory_review",
    label: O.directoryReview,
    queue: "review",
    page: "directory/review",
  },
  {
    name: "directory_reports",
    label: O.directoryReports,
    queue: "reports",
    page: "directory/reports",
  },
  {
    name: "directory_reports_minors",
    label: O.directoryMinors,
    queue: "reports_minors",
    page: "directory/reports",
    about: MINORS,
    when: (waiting) => waiting.reports_minors.count > 0,
  },
];

export function OverviewPage({
  api,
  directory,
  hasDirectory,
  updates,
  readUpdates,
  onSessionEnded,
  onAllEnded,
  onNavigate,
}: OverviewPageProps) {
  const [counts, setCounts] = useState<Read<FirstPage>[]>(COUNTS.map(() => null));
  const [waiting, setWaiting] = useState<Read<DirectoryWaiting>>(null);
  const [closing, setClosing] = useState<Read<Listed<ClosingCommunity>>>(null);
  const [condition, setCondition] = useState<Read<ServerCondition>>(null);
  const [config, setConfig] = useState<Read<Config>>(null);
  const [contact, setContact] = useState<Read<Contact>>(null);
  const [sessions, setSessions] = useState<Read<OpenSessions>>(null);
  const [round, setRound] = useState(0);
  // The notice is not shown: a list that cannot be read says so where its count goes.
  // An ended session still leaves the page.
  const { fail } = useFailure(onSessionEnded, adminNotice);

  /** Reads with `get` until the function that this returns is called. */
  const reading = (
    from: AdminApi | DirectoryApi,
    all: (get: <T>(path: string, set: (read: Read<T>) => void) => void) => void,
  ) => {
    let cancelled = false;
    all(<T,>(path: string, set: (read: Read<T>) => void) => {
      set(null);
      from.call<T>("GET", path).then(
        (value) => {
          if (!cancelled) {
            set({ value });
          }
        },
        (error: unknown) => {
          if (!cancelled) {
            set({ failed: true });
            fail(error);
          }
        },
      );
    });
    return () => {
      cancelled = true;
    };
  };

  useEffect(
    () =>
      reading(api, (get) => {
        COUNTS.forEach(({ path }, at) => {
          get<FirstPage>(path, (now) =>
            setCounts((current) => current.map((read, i) => (i === at ? now : read))),
          );
        });
        get(CLOSING_PATH, setClosing);
        get(CONDITION_PATH, setCondition);
        get("/config", setConfig);
        get(CONTACT_PATH, setContact);
        get(SESSIONS_PATH, setSessions);
      }),
    [api, round],
  );

  useEffect(
    () =>
      hasDirectory === true ? reading(directory, (get) => get("/waiting", setWaiting)) : undefined,
    [directory, hasDirectory, round],
  );

  /** What was read before stays until the answer is there, and if there is none. */
  const lookAgain = () => {
    api.call<ServerCondition>("GET", CONDITION_PATH).then((value) => setCondition({ value }), fail);
  };
  const retry = <TryAgain api={api} onTried={lookAgain} onSessionEnded={onSessionEnded} />;

  const go = (page: PagePath, label: string, about?: ReportReason) => (
    <a
      href={hrefOf(page)}
      onClick={(event) => {
        event.preventDefault();
        if (about === undefined) {
          onNavigate(page);
        } else {
          onNavigate(page, about);
        }
      }}
    >
      {label}
    </a>
  );

  const line = <T,>(
    { name, label, page, about, when }: Line<T>,
    read: Read<T>,
    count: (value: T) => string,
  ) => {
    // One that cannot be read says so all the same.
    if (when !== undefined && (read === null || ("value" in read && !when(read.value)))) {
      return null;
    }
    return (
      <li key={name} data-count={name}>
        <span>{label}</span>
        <strong>
          {read === null ? C.loading : "failed" in read ? O.unavailable : count(read.value)}
        </strong>
        {go(page, O.open, about)}
      </li>
    );
  };
  const own = COUNTS.map((entry, at) =>
    line(entry, counts[at] ?? null, (first) =>
      O.count(first.items.length, first.next_cursor !== undefined),
    ),
  );

  return (
    <>
      <ConditionNotice read={condition} retry={retry} />
      <ClockNotice api={api} />
      <p class="hint">{O.intro}</p>
      <ul class="counts">
        {own.slice(0, REPORTS.length)}
        {hasDirectory === true &&
          DIRECTORY_COUNTS.map((entry) =>
            line(entry, waiting, (now) => O.count(now[entry.queue].count, false)),
          )}
        {own.slice(REPORTS.length)}
      </ul>
      <ClosingNotice read={closing} open={go("communities", CLOSING_TEXT.open)} />
      {config !== null && "value" in config && (
        <Waiting config={config.value} open={go("retention", O.waitingOpen)} />
      )}
      <section class="registration">
        <h3>{O.registration}</h3>
        {config === null && <p class="state">{C.loading}</p>}
        {config !== null && "failed" in config && <p>{O.unavailable}</p>}
        {config !== null && "value" in config && <Registration config={config.value} />}
        <p class="actions">
          {go("settings", O.change)}
          {go("invites", O.invites)}
          <button
            type="button"
            onClick={() => {
              setRound(round + 1);
              readUpdates();
            }}
          >
            {C.reload}
          </button>
        </p>
      </section>
      <ContactSection read={contact} open={(label) => go("contact", label)} />
      <Logins api={api} read={sessions} onAllEnded={onAllEnded} onSessionEnded={onSessionEnded} />
      <CodesSection read={condition} />
      <KeysSection read={condition} />
      <RemindersSection read={condition} />
      <ConnectionsSection read={condition} retry={retry} />
      <ConditionSection read={condition} />
      <ServerVersion updates={updates} now={api.now()} />
    </>
  );
}

/** What will be kept for less time, so that a change nobody meant is seen before it counts. */
function Waiting({ config, open }: { config: Config; open: JSX.Element }) {
  const lines = Object.entries(config.values).flatMap(([key, tunable]) =>
    tunable.next_value === undefined
      ? []
      : [
          O.waitingLine(
            TUNABLE_LABELS[key] ?? tunable.description,
            formatValue(key, tunable.value),
            formatValue(key, tunable.next_value),
            formatTime(tunable.next_from_ts ?? 0),
          ),
        ],
  );
  return lines.length === 0 ? null : (
    <section class="waiting">
      <h3>{O.waiting}</h3>
      <ul>
        {lines.map((line) => (
          <li key={line}>{line}</li>
        ))}
      </ul>
      <p class="hint">{O.waitingHint}</p>
      <p class="actions">{open}</p>
    </section>
  );
}

function Registration({ config }: { config: Config }) {
  const on = METHODS.filter(
    (method) => config.values[`auth.registration_${method}`]?.value === true,
  );
  return (
    <>
      <p class="methods">
        {on.length === 0
          ? O.noMethods
          : O.methodsOn(on.map((m) => METHOD_LABELS[m]).join(C.listGap))}
      </p>
      <p class="invite">
        {config.values[INVITE_REQUIRED]?.value === true ? O.inviteRequired : O.inviteNotRequired}
      </p>
    </>
  );
}
