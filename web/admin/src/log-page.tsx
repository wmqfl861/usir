// SPDX-License-Identifier: AGPL-3.0-only
// The governance log (admin-governance.yaml): who did what through this backend and the
// command line, and when, newest first; all of it, or what was done to one thing. Read only;
// reading it leaves no entry.

import { useState } from "preact/hooks";
import type { AdminApi } from "./api.ts";
import type { Action, Listed } from "./governance.ts";
import { Entries, Reload, useLongList } from "./long-list.tsx";
import type { Go } from "./places.ts";
import type { PagePath } from "./routes.ts";
import {
  ACTION_KINDS,
  ACTION_LABELS,
  actionTarget,
  adminNotice,
  COMMON_TEXT as C,
  formatTime,
  LOG_TEXT as L,
  SUBJECT_TEXT as S,
} from "./strings.ts";
import { type About, ToldNote } from "./told.tsx";

export interface LogPageProps {
  api: AdminApi;
  onNavigate: Go;
  onSessionEnded: () => void;
  /** Only what was done to this, such as an account. */
  about?: string | undefined;
}

export function LogPage({ api, onNavigate, onSessionEnded, about }: LogPageProps) {
  const [kind, setKind] = useState("");
  const [target, setTarget] = useState<string | undefined>(about);
  const list = useLongList({
    read: (from) => {
      const query = new URLSearchParams();
      if (kind !== "") {
        query.set("kind", kind);
      }
      if (target !== undefined) {
        query.set("target", target);
      }
      if (from !== null) {
        query.set("cursor", from);
      }
      const search = query.toString();
      return api.call<Listed<Action>>("GET", search === "" ? "/actions" : `/actions?${search}`);
    },
    of: [api, kind, target],
    keyOf: (action) => action.action_id,
    onSessionEnded,
    noticeOf: adminNotice,
  });

  return (
    <>
      <p class="hint">{L.hint}</p>
      {target !== undefined && (
        <p class="filters">
          <span>{L.onlyTarget(target)}</span>
          <button type="button" onClick={() => setTarget(undefined)}>
            {C.showAll}
          </button>
        </p>
      )}
      <p class="filters">
        <label>
          {L.kind}{" "}
          <select value={kind} onChange={(event) => setKind(event.currentTarget.value)}>
            <option value="">{C.all}</option>
            {Object.entries(ACTION_KINDS).map(([value, label]) => (
              <option key={value} value={value}>
                {label}
              </option>
            ))}
          </select>
        </label>{" "}
        <Reload list={list} />
      </p>
      <Entries list={list}>
        {(item) => (
          <LogEntry action={item} open={(page) => onNavigate(page, item.target, target)} />
        )}
      </Entries>
    </>
  );
}

/** The pages that show what an action was done to, by the kind of the action. */
const PAGE_OF: Readonly<Record<string, PagePath>> = {
  report: "reports",
  account: "accounts",
  community: "communities",
  media: "media",
  // What came from that login, in the directory's own log.
  directory: "directory/log",
};

function LogEntry({ action, open }: { action: Action; open: (page: PagePath) => void }) {
  const page = PAGE_OF[action.action.slice(0, action.action.indexOf("."))];
  return (
    <article class="entry">
      <h3>{ACTION_LABELS[action.action] ?? action.action}</h3>
      <p class="meta">{L.when(formatTime(action.ts), action.actor)}</p>
      <p>{actionTarget(action)}</p>
      <LogNote action={action} />
      {page !== undefined && (
        <p class="actions">
          <button type="button" onClick={() => open(page)}>
            {S.look}
          </button>
        </p>
      )}
    </article>
  );
}

/** The actions by which somebody is told why, and what it is about. */
const TELLS: Readonly<Record<string, About>> = {
  "account.tell": "account",
  "community.tell": "community",
  "report.tell_sender": "message",
};

/** The operator's note, or for the actions that have none of their own what was changed. */
function LogNote({ action: { action, note } }: { action: Action }) {
  if (note === undefined) {
    return null;
  }
  const about = TELLS[action];
  if (about !== undefined) {
    return <ToldNote about={about} told={JSON.parse(note)} />;
  }
  return <p class="note">{action === "config.set" ? L.newValue(note) : C.note(note)}</p>;
}
