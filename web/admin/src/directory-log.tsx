// SPDX-License-Identifier: AGPL-3.0-only
// What operators did in the directory (contracts/http/directory.yaml, adminListActions), newest
// first: all of it, what came from one login to the backend, or what was done to one community
// or report. The directory knows the logins by numbers alone. Whose they were is in this
// server's governance log (directory.session in admin-governance.yaml), so the page asks there,
// and the directory never learns it.

import { useEffect, useRef, useState } from "preact/hooks";
import { type AdminApi, ApiError } from "./api.ts";
import type { DirectoryAction, DirectoryApi, Page } from "./directory.ts";
import type { Action, Listed } from "./governance.ts";
import type { Go } from "./places.ts";
import type { DirectoryPath } from "./routes.ts";
import {
  DIRECTORY_ACTION_LABELS as ACTION_LABELS,
  DIRECTORY_TEXT as D,
  directoryNotice,
  formatTime,
  LOG_TEXT as L,
  SUBJECT_TEXT as S,
  DIRECTORY_LOG_TEXT as T,
} from "./strings.ts";
import { Failure, useFailure } from "./ui.tsx";

export interface DirectoryLogProps {
  directory: DirectoryApi;
  /** This server's admin API, for the names of the operators. */
  api: AdminApi;
  onNavigate: Go;
  onSessionEnded: () => void;
  /** The number of a login: only what came from it. Otherwise only what was done to this. */
  about?: string | undefined;
}

/** directory.yaml, ``session_id``: no target of an action that a page leads here with has it. */
const SESSION_ID_RE = /^[A-Za-z0-9_-]{22}$/;

export function DirectoryLog({
  directory,
  api,
  onNavigate,
  onSessionEnded,
  about,
}: DirectoryLogProps) {
  const [only, setOnly] = useState<string | undefined>(about);
  const [items, setItems] = useState<DirectoryAction[] | null>(null);
  const [cursor, setCursor] = useState<string | null>(null);
  const [round, setRound] = useState(0);
  /** Counts the lists begun, so that a page asked for before a change of the filter stays out. */
  const list = useRef(0);
  const { failure, fail, clear } = useFailure(onSessionEnded, directoryNotice);
  const operators = useOperators(api, items, onSessionEnded);
  const session = only !== undefined && SESSION_ID_RE.test(only) ? only : undefined;

  const read = async (from: string | null) => {
    const mine = list.current;
    const query = new URLSearchParams();
    if (only !== undefined) {
      query.set(session === undefined ? "target" : "session_id", only);
    }
    if (from !== null) {
      query.set("cursor", from);
    }
    const search = query.toString();
    try {
      const page = await directory.call<Page<DirectoryAction>>(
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
  }, [directory, only, round]);

  const more = () => {
    clear();
    void read(cursor);
  };

  return (
    <>
      <p class="hint">{T.hint}</p>
      <p class="filters">
        {only !== undefined && (
          <>
            <span>{session === undefined ? L.onlyTarget(only) : T.onlySession(session)}</span>
            <button type="button" onClick={() => setOnly(undefined)}>
              {D.showAll}
            </button>
          </>
        )}
        <button type="button" onClick={() => setRound(round + 1)}>
          {D.reload}
        </button>
      </p>
      {items === null && <p class="state">{D.loading}</p>}
      {items !== null && items.length === 0 && failure === null && <p>{D.empty}</p>}
      {items !== null && items.length > 0 && (
        <ul class="entries">
          {items.map((item) => (
            <li key={item.action_id}>
              <Entry
                item={item}
                operator={operators.get(item.session_id)}
                onLook={(page, what) => onNavigate(page, what, only)}
                onSession={
                  session === undefined
                    ? () => onNavigate("directory/log", item.session_id, only)
                    : null
                }
              />
            </li>
          ))}
        </ul>
      )}
      <Failure text={failure} />
      {cursor !== null && (
        <button type="button" onClick={more}>
          {D.more}
        </button>
      )}
    </>
  );
}

function Entry({
  item: { action, target, ts, session_id },
  operator,
  onLook,
  onSession,
}: {
  item: DirectoryAction;
  operator: Operator | undefined;
  /** Opens the page that shows what the action was done to. */
  onLook: (page: DirectoryPath, about: string) => void;
  /** Shows all that came from the same login; null when that is what the page shows. */
  onSession: (() => void) | null;
}) {
  const kind = action.slice(0, action.indexOf("."));
  const [server = "", space = ""] = target.split(" ");
  return (
    <article class="entry">
      <h3>{ACTION_LABELS[action] ?? action}</h3>
      <p class="meta">{L.when(formatTime(ts), nameOf(operator, session_id))}</p>
      {kind === "listing" ? (
        <p class="ids">
          <span>{server}</span> <code>{space}</code>
        </p>
      ) : (
        <p>{targetText(kind, target)}</p>
      )}
      <p class="actions">
        {kind === "listing" && (
          <button type="button" onClick={() => onLook("directory", space)}>
            {S.look}
          </button>
        )}
        {kind === "report" && (
          <button type="button" onClick={() => onLook("directory/reports", target)}>
            {S.look}
          </button>
        )}
        {onSession !== null && (
          <button type="button" onClick={onSession}>
            {T.sameSession}
          </button>
        )}
      </p>
    </article>
  );
}

/** What an action was done to, in words where the bare target would say little. */
function targetText(kind: string, target: string): string {
  switch (kind) {
    case "report":
      return T.report(target);
    case "keywords":
      return T.keywords(target);
    case "categories":
      return T.categories(target);
    default:
      return target;
  }
}

/** Who logged in, as far as this server's governance log says; ``failed``: it did not answer. */
type Operator = { name: string } | "unknown" | "failed";

function nameOf(operator: Operator | undefined, session: string): string {
  switch (operator) {
    case undefined:
      return T.asking;
    case "unknown":
      return T.unknown(session);
    case "failed":
      return T.failed;
    default:
      return operator.name;
  }
}

/** The operators behind these actions, by the number of their login; each is asked for once. */
function useOperators(
  api: AdminApi,
  items: DirectoryAction[] | null,
  onSessionEnded: () => void,
): ReadonlyMap<string, Operator> {
  const [operators, setOperators] = useState<ReadonlyMap<string, Operator>>(new Map());
  const asked = useRef(new Set<string>());
  useEffect(() => {
    const sessions = new Set((items ?? []).map((item) => item.session_id));
    for (const session of sessions) {
      if (asked.current.has(session)) {
        continue;
      }
      asked.current.add(session);
      const query = new URLSearchParams({ kind: "directory", target: session });
      const found = (operator: Operator) =>
        setOperators((current) => new Map(current).set(session, operator));
      api.call<Listed<Action>>("GET", `/actions?${query.toString()}`).then(
        ({ items: [entry] }) => found(entry === undefined ? "unknown" : { name: entry.actor }),
        (error: unknown) => {
          if (error instanceof ApiError && error.needsLogin) {
            onSessionEnded();
          } else {
            // Asked for again with the next list.
            asked.current.delete(session);
            found("failed");
          }
        },
      );
    }
  }, [api, items]);
  return operators;
}
