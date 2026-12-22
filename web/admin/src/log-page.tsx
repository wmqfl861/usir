// SPDX-License-Identifier: AGPL-3.0-only
// The governance log (admin-governance.yaml): who did what through this backend and the
// command line, and when, newest first. Read only; reading it leaves no entry.

import { useEffect, useRef, useState } from "preact/hooks";
import type { AdminApi } from "./api.ts";
import type { Action, Listed } from "./governance.ts";
import {
  ACTION_KINDS,
  ACTION_LABELS,
  actionTarget,
  adminNotice,
  COMMON_TEXT as C,
  formatTime,
  LOG_TEXT as L,
} from "./strings.ts";
import { Failure, useFailure } from "./ui.tsx";

export interface LogPageProps {
  api: AdminApi;
  onSessionEnded: () => void;
}

export function LogPage({ api, onSessionEnded }: LogPageProps) {
  const [kind, setKind] = useState("");
  const [items, setItems] = useState<Action[] | null>(null);
  const [cursor, setCursor] = useState<string | null>(null);
  const [round, setRound] = useState(0);
  /** Counts the lists begun, so that a page asked for before a change of the filter stays out. */
  const list = useRef(0);
  const { failure, fail, clear } = useFailure(onSessionEnded, adminNotice);

  const read = async (from: string | null) => {
    const mine = list.current;
    const query = new URLSearchParams();
    if (kind !== "") {
      query.set("kind", kind);
    }
    if (from !== null) {
      query.set("cursor", from);
    }
    const search = query.toString();
    try {
      const page = await api.call<Listed<Action>>(
        "GET",
        search === "" ? "/actions" : `/actions?${search}`,
      );
      if (list.current === mine) {
        setItems((current) => [...(current ?? []), ...page.items]);
        setCursor(page.next_cursor ?? null);
      }
    } catch (error) {
      if (list.current === mine) {
        setItems((current) => current ?? []);
        fail(error);
      }
    }
  };

  useEffect(() => {
    list.current += 1;
    setItems(null);
    setCursor(null);
    clear();
    void read(null);
    return () => {
      list.current += 1;
    };
  }, [api, kind, round]);

  const more = () => {
    clear();
    void read(cursor);
  };

  return (
    <>
      <p class="hint">{L.hint}</p>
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
        <button type="button" onClick={() => setRound(round + 1)}>
          {C.reload}
        </button>
      </p>
      {items === null && <p class="state">{C.loading}</p>}
      {items !== null && items.length === 0 && failure === null && <p>{C.empty}</p>}
      {items !== null && items.length > 0 && (
        <ul class="entries">
          {items.map((item) => (
            <li key={item.action_id}>
              <LogEntry action={item} />
            </li>
          ))}
        </ul>
      )}
      <Failure text={failure} />
      {cursor !== null && (
        <button type="button" onClick={more}>
          {C.more}
        </button>
      )}
    </>
  );
}

function LogEntry({ action }: { action: Action }) {
  return (
    <article class="entry">
      <h3>{ACTION_LABELS[action.action] ?? action.action}</h3>
      <p class="meta">{L.when(formatTime(action.ts), action.actor)}</p>
      <p>{actionTarget(action)}</p>
      {action.note !== undefined && (
        <p class="note">
          {action.action === "config.set" ? L.newValue(action.note) : C.note(action.note)}
        </p>
      )}
    </article>
  );
}
