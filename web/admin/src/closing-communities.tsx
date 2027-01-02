// SPDX-License-Identifier: AGPL-3.0-only
// The communities of this server that were closed and are not dissolved yet
// (admin-governance.yaml, listClosingCommunities). They are frozen for some days, and until
// those are over they can be given back as they were. The communities page lists them; the
// first page names them too, so that one that no operator meant to close is seen in time.

import type { JSX } from "preact";
import { useState } from "preact/hooks";
import { type AdminApi, segment } from "./api.ts";
import { Foreign } from "./foreign.tsx";
import type { ClosingCommunity, Listed } from "./governance.ts";
import { Entries, Reload, useLongList } from "./long-list.tsx";
import {
  COMMON_TEXT as C,
  CLOSING_TEXT,
  closingNotice,
  formatTime,
  COMMUNITY_TEXT as T,
} from "./strings.ts";
import { ToldForm, ToldNote, type Written } from "./told.tsx";
import { Confirm, Failure, type Read, useFailure } from "./ui.tsx";

export const CLOSING_PATH = "/closing_communities";

const nameOf = ({ name, space_id }: ClosingCommunity) =>
  name === undefined ? space_id : <Foreign text={name} />;

export function ClosingCommunities({
  api,
  onSessionEnded,
  onReopened,
}: {
  api: AdminApi;
  onSessionEnded: () => void;
  onReopened: (spaceId: string) => void;
}) {
  const list = useLongList({
    read: (from) => {
      const query = from === null ? "" : `?${new URLSearchParams({ cursor: from }).toString()}`;
      return api.call<Listed<ClosingCommunity>>("GET", `${CLOSING_PATH}${query}`);
    },
    of: [api],
    keyOf: (community) => community.space_id,
    onSessionEnded,
    noticeOf: closingNotice,
  });

  const reopened = (space: string) => {
    list.change((items) => items.filter((item) => item.space_id !== space));
    onReopened(space);
  };
  const changed = (community: ClosingCommunity) => {
    list.change((items) =>
      items.map((item) => (item.space_id === community.space_id ? community : item)),
    );
  };

  return (
    <section class="closing">
      <h3>{CLOSING_TEXT.title}</h3>
      <p class="hint">{CLOSING_TEXT.hint}</p>
      <p class="filters">
        <Reload list={list} />
      </p>
      <Entries list={list}>
        {(item) => (
          <Entry
            community={item}
            api={api}
            onSessionEnded={onSessionEnded}
            onReopened={reopened}
            onChanged={changed}
          />
        )}
      </Entries>
    </section>
  );
}

function Entry({
  community,
  api,
  onSessionEnded,
  onReopened,
  onChanged,
}: {
  community: ClosingCommunity;
  api: AdminApi;
  onSessionEnded: () => void;
  onReopened: (spaceId: string) => void;
  onChanged: (community: ClosingCommunity) => void;
}) {
  const [action, setAction] = useState<"reopen" | "note" | null>(null);
  const { failure, fail, clear } = useFailure(onSessionEnded, closingNotice);
  const { space_id, name, note, told, closed_ts, dissolves_ts } = community;
  const path = `/communities/${segment(space_id)}/closure`;

  const reopen = async () => {
    clear();
    try {
      await api.call<unknown>("DELETE", path);
      onReopened(space_id);
    } catch (error) {
      fail(error);
    }
  };
  /** Not by closing it again: if another operator gave it back meanwhile, it stays open. */
  const write = async (written: Written) => {
    clear();
    try {
      const answer = await api.call<{ community: ClosingCommunity }>("PUT", path, written);
      setAction(null);
      onChanged(answer.community);
    } catch (error) {
      fail(error);
    }
  };

  return (
    <article class="entry">
      <h3>{nameOf(community)}</h3>
      <p class="meta">
        {CLOSING_TEXT.closedAt(formatTime(closed_ts))} ·{" "}
        {CLOSING_TEXT.dissolvesAt(formatTime(dissolves_ts))}
      </p>
      {name !== undefined && <p class="ids">{space_id}</p>}
      <ToldNote about="community" told={told ?? {}} />
      {note !== undefined && <p class="note">{C.note(note)}</p>}
      <Failure text={failure} />
      {action === "reopen" && (
        <Confirm
          warning={CLOSING_TEXT.reopenHint}
          label={T.reopen}
          onConfirm={reopen}
          onCancel={() => setAction(null)}
        />
      )}
      {action === "note" && (
        <ToldForm
          about="community"
          label={C.confirm}
          written={community}
          onSubmit={write}
          onCancel={() => setAction(null)}
        />
      )}
      {action === null && (
        <p class="actions">
          <button type="button" onClick={() => setAction("reopen")}>
            {T.reopen}
          </button>
          <button type="button" onClick={() => setAction("note")}>
            {CLOSING_TEXT.editNote}
          </button>
        </p>
      )}
    </article>
  );
}

/** For the first page: nothing while no community is being closed. ``open`` links to the list. */
export function ClosingNotice({
  read,
  open,
}: {
  read: Read<Listed<ClosingCommunity>>;
  open: JSX.Element;
}) {
  if (read === null || ("value" in read && read.value.items.length === 0)) {
    return null;
  }
  return (
    <section class="closing-notice">
      <h3>{CLOSING_TEXT.title}</h3>
      {"failed" in read ? (
        <p>{CLOSING_TEXT.unavailable}</p>
      ) : (
        <>
          <ul>
            {read.value.items.map((item) => (
              <li key={item.space_id}>
                {nameOf(item)}
                {CLOSING_TEXT.line(formatTime(item.dissolves_ts))}
              </li>
            ))}
          </ul>
          {read.value.next_cursor !== undefined && <p>{CLOSING_TEXT.more}</p>}
          <p class="hint">{CLOSING_TEXT.notYours}</p>
        </>
      )}
      <p class="actions">{open}</p>
    </section>
  );
}
