// SPDX-License-Identifier: AGPL-3.0-only
// The communities of this server that their owners list, and what the directory said about
// them (admin-governance.yaml, listListedCommunities). A listing is in effect here as soon
// as the owner sets it, but the directory decides for itself, and it may not get through to
// this server at all, which only the operator can mend. First those that it has not got.

import { useEffect, useState } from "preact/hooks";
import type { AdminApi } from "./api.ts";
import { Foreign } from "./foreign.tsx";
import type { ListedCommunities as Answer, ListedCommunity, Removal } from "./governance.ts";
import {
  adminNotice,
  COMMON_TEXT as C,
  formatTime,
  LISTED_TEXT as L,
  listingState,
  reasonLabel,
  refusal,
} from "./strings.ts";
import { Failure, useFailure } from "./ui.tsx";

export function ListedCommunities({
  api,
  onSessionEnded,
}: {
  api: AdminApi;
  onSessionEnded: () => void;
}) {
  const [problems, setProblems] = useState(true);
  const [items, setItems] = useState<ListedCommunity[] | null>(null);
  /** The directory's host name; undefined when this server has none, or before the answer. */
  const [directory, setDirectory] = useState<string | undefined>(undefined);
  const [cursor, setCursor] = useState<string | null>(null);
  const [round, setRound] = useState(0);
  const { failure, fail, clear } = useFailure(onSessionEnded, adminNotice);

  const read = (from: string | null) => {
    const query = new URLSearchParams();
    if (problems) {
      query.set("problems", "true");
    }
    if (from !== null) {
      query.set("cursor", from);
    }
    const asked = query.toString();
    return api.call<Answer>("GET", `/listed_communities${asked === "" ? "" : `?${asked}`}`);
  };

  useEffect(() => {
    let cancelled = false;
    setItems(null);
    setCursor(null);
    clear();
    read(null).then(
      (page) => {
        if (!cancelled) {
          setItems(page.items);
          setDirectory(page.directory);
          setCursor(page.next_cursor ?? null);
        }
      },
      (error: unknown) => {
        if (!cancelled) {
          setItems([]);
          fail(error);
        }
      },
    );
    return () => {
      cancelled = true;
    };
  }, [api, problems, round]);

  const more = async () => {
    try {
      const page = await read(cursor);
      setItems((current) => [...(current ?? []), ...page.items]);
      setCursor(page.next_cursor ?? null);
    } catch (error) {
      fail(error);
    }
  };

  if (items !== null && failure === null && directory === undefined) {
    return (
      <section class="listed">
        <h3>{L.title}</h3>
        <p>{L.noDirectory}</p>
      </section>
    );
  }
  return (
    <section class="listed">
      <h3>{L.title}</h3>
      <p class="hint">{L.hint(directory)}</p>
      <p class="filters">
        <label>
          {L.show}{" "}
          <select
            value={problems ? "problems" : "all"}
            onChange={(event) =>
              setProblems((event.currentTarget as HTMLSelectElement).value === "problems")
            }
          >
            <option value="problems">{L.problems}</option>
            <option value="all">{L.all}</option>
          </select>
        </label>{" "}
        <button type="button" onClick={() => setRound(round + 1)}>
          {C.reload}
        </button>
      </p>
      <Failure text={failure} />
      {items === null && <p class="state">{C.loading}</p>}
      {items !== null && items.length === 0 && cursor === null && failure === null && (
        <p>{problems ? L.noProblems : C.empty}</p>
      )}
      {items !== null && items.length > 0 && (
        <ul class="entries">
          {items.map((item) => (
            <li key={item.space_id}>
              <Entry community={item} />
            </li>
          ))}
        </ul>
      )}
      {cursor !== null && (
        <button type="button" onClick={more}>
          {C.more}
        </button>
      )}
    </section>
  );
}

function Entry({ community }: { community: ListedCommunity }) {
  const { space_id, name, state, reason, removal, since_ts, answered_ts, next_ts } = community;
  const { label, hint } = listingState(state);
  return (
    <article class="entry">
      <h3>{name === undefined ? space_id : <Foreign text={name} />}</h3>
      {name !== undefined && <p class="ids">{space_id}</p>}
      <p class="listing-state">
        {since_ts === undefined ? label : L.since(label, formatTime(since_ts))}
      </p>
      {state === "refused" && <p>{refusal(reason)}</p>}
      {removal !== undefined && <WhyRemoved removal={removal} />}
      {hint !== undefined && <p class="hint">{hint}</p>}
      <p class="meta">
        {answered_ts === undefined ? L.neverAnswered : L.answered(formatTime(answered_ts))}
        {next_ts !== undefined && ` · ${L.next(formatTime(next_ts))}`}
      </p>
    </article>
  );
}

/** What the owner reads about it in the app, who may ask this server's operator. */
function WhyRemoved({ removal: { removed_ts, reason, message } }: { removal: Removal }) {
  return (
    <>
      <p>{L.removedAt(formatTime(removed_ts))}</p>
      {reason !== undefined && <p class="note">{L.why(reasonLabel(reason))}</p>}
      {message !== undefined && <p class="note">{L.words(message)}</p>}
      {reason === undefined && message === undefined && <p>{L.noWords}</p>}
    </>
  );
}
