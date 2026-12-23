// SPDX-License-Identifier: AGPL-3.0-only
// The first page: what waits on this server (open reports, suspended accounts), what it
// blocks, how registering is set, and its version. The counts are those of each list's
// first page; each links to its page. A list that cannot be read says so and leaves the
// others.

import { useEffect, useState } from "preact/hooks";
import type { AdminApi } from "./api.ts";
import { type Config, INVITE_REQUIRED, METHODS } from "./config.ts";
import { hrefOf, type PagePath } from "./routes.ts";
import { adminNotice, COMMON_TEXT as C, METHOD_LABELS, OVERVIEW_TEXT as O } from "./strings.ts";
import { type Read, useFailure } from "./ui.tsx";
import { ServerVersion } from "./update-notice.tsx";
import type { Updates } from "./updates.ts";

export interface OverviewPageProps {
  api: AdminApi;
  /** Read by the frame, which shows a missing security update on every page. */
  updates: Read<Updates>;
  readUpdates: () => void;
  onSessionEnded: () => void;
  onNavigate: (to: PagePath) => void;
}

const COUNTS = [
  { label: O.reports, path: "/reports?state=open", page: "reports" },
  { label: O.suspended, path: "/accounts?state=suspended", page: "accounts" },
  { label: O.blockedServers, path: "/blocked_servers", page: "servers" },
  { label: O.blockedCommunities, path: "/blocked_communities", page: "communities" },
] as const satisfies readonly { label: string; path: string; page: PagePath }[];

interface FirstPage {
  items: unknown[];
  next_cursor?: string;
}

export function OverviewPage({
  api,
  updates,
  readUpdates,
  onSessionEnded,
  onNavigate,
}: OverviewPageProps) {
  const [counts, setCounts] = useState<Read<FirstPage>[]>(COUNTS.map(() => null));
  const [config, setConfig] = useState<Read<Config>>(null);
  const [round, setRound] = useState(0);
  // The notice is not shown: a list that cannot be read says so where its count goes.
  // An ended session still leaves the page.
  const { fail } = useFailure(onSessionEnded, adminNotice);

  useEffect(() => {
    let cancelled = false;
    setCounts(COUNTS.map(() => null));
    setConfig(null);
    COUNTS.forEach(({ path }, at) => {
      api.call<FirstPage>("GET", path).then(
        (page) => {
          if (!cancelled) {
            setCounts((current) => current.map((read, i) => (i === at ? { value: page } : read)));
          }
        },
        (error: unknown) => {
          if (!cancelled) {
            setCounts((current) => current.map((read, i) => (i === at ? { failed: true } : read)));
            fail(error);
          }
        },
      );
    });
    api.call<Config>("GET", "/config").then(
      (answer) => {
        if (!cancelled) {
          setConfig({ value: answer });
        }
      },
      (error: unknown) => {
        if (!cancelled) {
          setConfig({ failed: true });
          fail(error);
        }
      },
    );
    return () => {
      cancelled = true;
    };
  }, [api, round]);

  const go = (page: PagePath, label: string) => (
    <a
      href={hrefOf(page)}
      onClick={(event) => {
        event.preventDefault();
        onNavigate(page);
      }}
    >
      {label}
    </a>
  );

  return (
    <>
      <p class="hint">{O.intro}</p>
      <ul class="counts">
        {COUNTS.map(({ label, page }, at) => {
          const read = counts[at] ?? null;
          return (
            <li key={page} data-page={page}>
              <span>{label}</span>
              <strong>
                {read === null
                  ? C.loading
                  : "failed" in read
                    ? O.unavailable
                    : O.count(read.value.items.length, read.value.next_cursor !== undefined)}
              </strong>
              {go(page, O.open)}
            </li>
          );
        })}
      </ul>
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
      <ServerVersion updates={updates} />
    </>
  );
}

function Registration({ config }: { config: Config }) {
  const on = METHODS.filter(
    (method) => config.values[`auth.registration_${method}`]?.value === true,
  );
  return (
    <>
      <p class="methods">
        {on.length === 0 ? O.noMethods : O.methodsOn(on.map((m) => METHOD_LABELS[m]).join("、"))}
      </p>
      <p class="invite">
        {config.values[INVITE_REQUIRED]?.value === true ? O.inviteRequired : O.inviteNotRequired}
      </p>
    </>
  );
}
