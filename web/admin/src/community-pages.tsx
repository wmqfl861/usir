// SPDX-License-Identifier: AGPL-3.0-only
// The communities page: close a community created on this server, block one created on
// another, those that are being closed (closing-communities.tsx), what the directory said
// about the listed ones (listed-communities.tsx), and the list of blocked communities,
// whose note can change and whose block can be lifted (admin-governance.yaml). Closing
// stops everybody in the community at once and can only be undone for some days, so the
// operator types the space ID again. On the official server the list also offers to delist
// a blocked community in the directory, a separate call to the directory (directory.yaml).

import { useEffect, useState } from "preact/hooks";
import { type AdminApi, segment } from "./api.ts";
import { ClosingCommunities } from "./closing-communities.tsx";
import type { DirectoryApi } from "./directory.ts";
import { Foreign } from "./foreign.tsx";
import {
  type BlockedCommunity,
  type ClosingCommunity,
  type Listed,
  validRoomId,
} from "./governance.ts";
import { ListedCommunities } from "./listed-communities.tsx";
import {
  COMMON_TEXT as C,
  communityNotice,
  delistNotice,
  formatTime,
  COMMUNITY_TEXT as T,
} from "./strings.ts";
import { Confirm, ConfirmForm, Failure, NoteForm, useFailure } from "./ui.tsx";

export interface CommunitiesPageProps {
  api: AdminApi;
  directory: DirectoryApi;
  /** Whether this backend manages the directory (the official server); null while asked. */
  hasDirectory: boolean | null;
  onSessionEnded: () => void;
}

interface Answer {
  v: 1;
  community: BlockedCommunity;
}

interface Closure {
  v: 1;
  community: ClosingCommunity;
}

const withNote = (note: string): { v: 1; note?: string } =>
  note === "" ? { v: 1 } : { v: 1, note };

export function CommunitiesPage({
  api,
  directory,
  hasDirectory,
  onSessionEnded,
}: CommunitiesPageProps) {
  const [draft, setDraft] = useState("");
  const [problem, setProblem] = useState<string | null>(null);
  const [spaceId, setSpaceId] = useState<string | null>(null);

  const [items, setItems] = useState<BlockedCommunity[] | null>(null);
  const [cursor, setCursor] = useState<string | null>(null);
  const [round, setRound] = useState(0);
  const [closures, setClosures] = useState(0);
  const listing = useFailure(onSessionEnded, communityNotice);

  const read = (from: string | null) => {
    const query = from === null ? "" : `?${new URLSearchParams({ cursor: from }).toString()}`;
    return api.call<Listed<BlockedCommunity>>("GET", `/blocked_communities${query}`);
  };

  useEffect(() => {
    let cancelled = false;
    setItems(null);
    listing.clear();
    read(null).then(
      (page) => {
        if (!cancelled) {
          setItems(page.items);
          setCursor(page.next_cursor ?? null);
        }
      },
      (error: unknown) => {
        if (!cancelled) {
          setItems([]);
          listing.fail(error);
        }
      },
    );
    return () => {
      cancelled = true;
    };
  }, [api, round]);

  const more = async () => {
    if (cursor === null) {
      return;
    }
    try {
      const page = await read(cursor);
      setItems((current) => [...(current ?? []), ...page.items]);
      setCursor(page.next_cursor ?? null);
    } catch (error) {
      listing.fail(error);
    }
  };

  /** A new block goes first, as the list is newest first; a known one keeps its place. */
  const blocked = (community: BlockedCommunity) =>
    setItems((current) => {
      const list = current ?? [];
      return list.some((item) => item.space_id === community.space_id)
        ? list.map((item) => (item.space_id === community.space_id ? community : item))
        : [community, ...list];
    });
  const unblocked = (space: string) =>
    setItems((current) => (current ?? []).filter((item) => item.space_id !== space));

  return (
    <>
      <section>
        <h3>{T.act}</h3>
        <form
          class="add"
          onSubmit={(event) => {
            event.preventDefault();
            const space = draft.trim();
            const valid = validRoomId(space);
            setProblem(valid ? null : T.badSpaceId);
            setSpaceId(valid ? space : null);
          }}
        >
          <label>
            {T.spaceIdLabel}{" "}
            <input
              value={draft}
              placeholder={T.spaceIdPlaceholder}
              autocomplete="off"
              spellcheck={false}
              onInput={(event) => setDraft((event.currentTarget as HTMLInputElement).value)}
            />
          </label>{" "}
          <button type="submit">{T.choose}</button>
        </form>
        {problem !== null && (
          <p class="notice" role="alert">
            {problem}
          </p>
        )}
        {spaceId !== null && (
          <Community
            key={spaceId}
            spaceId={spaceId}
            api={api}
            onSessionEnded={onSessionEnded}
            onClosed={() => setClosures(closures + 1)}
            onBlocked={blocked}
          />
        )}
      </section>
      {/* Read again after each closure of this page. */}
      <ClosingCommunities
        key={closures}
        api={api}
        onSessionEnded={onSessionEnded}
        // What the form above says of it is no longer true, and it can be closed again.
        onReopened={(space) => setSpaceId((current) => (current === space ? null : current))}
      />
      <ListedCommunities api={api} onSessionEnded={onSessionEnded} />
      <section>
        <h3>{T.blocked}</h3>
        <p class="hint">{T.blockHint}</p>
        <p class="filters">
          <button type="button" onClick={() => setRound(round + 1)}>
            {C.reload}
          </button>
        </p>
        <Failure text={listing.failure} />
        {items === null && <p class="state">{C.loading}</p>}
        {items !== null && items.length === 0 && listing.failure === null && <p>{C.empty}</p>}
        {items !== null && items.length > 0 && (
          <ul class="entries">
            {items.map((item) => (
              <li key={item.space_id}>
                <BlockedEntry
                  community={item}
                  api={api}
                  directory={directory}
                  hasDirectory={hasDirectory}
                  onSessionEnded={onSessionEnded}
                  onChanged={blocked}
                  onUnblocked={unblocked}
                />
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
    </>
  );
}

/** What can be done with a space ID: close it if it is this server's, or block it. */
function Community({
  spaceId,
  api,
  onSessionEnded,
  onClosed,
  onBlocked,
}: {
  spaceId: string;
  api: AdminApi;
  onSessionEnded: () => void;
  onClosed: () => void;
  onBlocked: (community: BlockedCommunity) => void;
}) {
  const [action, setAction] = useState<"close" | "block" | null>(null);
  const [done, setDone] = useState<string | null>(null);
  const { failure, fail, clear } = useFailure(onSessionEnded, communityNotice);
  const path = segment(spaceId);

  const close = async (note: string) => {
    clear();
    try {
      const answer = await api.call<Closure>(
        "POST",
        `/communities/${path}/closure`,
        withNote(note),
      );
      setAction(null);
      setDone(T.closed(formatTime(answer.community.dissolves_ts)));
      onClosed();
    } catch (error) {
      fail(error);
    }
  };
  const block = async (note: string) => {
    clear();
    try {
      const answer = await api.call<Answer>("PUT", `/blocked_communities/${path}`, withNote(note));
      setAction(null);
      setDone(T.blockedNow);
      onBlocked(answer.community);
    } catch (error) {
      fail(error);
    }
  };

  return (
    <article class="entry">
      <h3>{spaceId}</h3>
      <Failure text={failure} />
      {done !== null && <p class="done">{done}</p>}
      {action === "close" && (
        <ConfirmForm
          warning={T.closeHint}
          expected={spaceId}
          prompt={T.confirmClose(spaceId)}
          label={T.close}
          onSubmit={close}
          onCancel={() => setAction(null)}
        />
      )}
      {action === "block" && (
        <NoteForm label={T.block} initial="" onSubmit={block} onCancel={() => setAction(null)}>
          <p class="hint">{T.blockHint}</p>
        </NoteForm>
      )}
      {action === null && done === null && (
        <p class="actions">
          <button type="button" onClick={() => setAction("close")}>
            {T.close}
          </button>
          <button type="button" onClick={() => setAction("block")}>
            {T.block}
          </button>
        </p>
      )}
    </article>
  );
}

type EntryAction = "note" | "unblock" | "delist";

function BlockedEntry({
  community,
  api,
  directory,
  hasDirectory,
  onSessionEnded,
  onChanged,
  onUnblocked,
}: {
  community: BlockedCommunity;
  api: AdminApi;
  directory: DirectoryApi;
  hasDirectory: boolean | null;
  onSessionEnded: () => void;
  onChanged: (community: BlockedCommunity) => void;
  onUnblocked: (spaceId: string) => void;
}) {
  const [action, setAction] = useState<EntryAction | null>(null);
  const [delisted, setDelisted] = useState(false);
  const { failure, fail, clear } = useFailure(onSessionEnded, communityNotice);
  const listing = useFailure(onSessionEnded, delistNotice);
  const path = `/blocked_communities/${segment(community.space_id)}`;
  const server = community.server_name;

  const note = async (text: string) => {
    clear();
    try {
      onChanged((await api.call<Answer>("PUT", path, withNote(text))).community);
      setAction(null);
    } catch (error) {
      fail(error);
    }
  };
  const unblock = async () => {
    clear();
    try {
      await api.call<unknown>("DELETE", path);
      onUnblocked(community.space_id);
    } catch (error) {
      fail(error);
    }
  };
  const delist = async (text: string) => {
    if (server === undefined) {
      return;
    }
    listing.clear();
    const body: { v: 1; listed: false; note?: string } = { v: 1, listed: false };
    if (text !== "") {
      body.note = text;
    }
    try {
      await directory.call<unknown>(
        "PATCH",
        `/listings/${segment(server)}/${segment(community.space_id)}`,
        body,
      );
      setAction(null);
      setDelisted(true);
    } catch (error) {
      listing.fail(error);
    }
  };

  return (
    <article class="entry">
      <h3>
        {community.name === undefined ? community.space_id : <Foreign text={community.name} />}
      </h3>
      <p class="meta">
        {T.blockedAt(formatTime(community.blocked_ts))}
        {server !== undefined && ` · ${T.createdOn(server)}`}
      </p>
      {community.name !== undefined && <p class="ids">{community.space_id}</p>}
      {community.note !== undefined && <p class="note">{C.note(community.note)}</p>}
      <Failure text={failure} />
      <Failure text={listing.failure} />
      {delisted && <p class="done">{T.delisted}</p>}
      {action === "note" && (
        <NoteForm
          label={C.confirm}
          initial={community.note ?? ""}
          onSubmit={note}
          onCancel={() => setAction(null)}
        />
      )}
      {action === "unblock" && (
        <Confirm
          warning={T.unblockHint}
          label={T.unblock}
          onConfirm={unblock}
          onCancel={() => setAction(null)}
        />
      )}
      {action === "delist" && (
        <NoteForm label={T.delistToo} initial="" onSubmit={delist} onCancel={() => setAction(null)}>
          <p class="hint">{T.delistHint}</p>
        </NoteForm>
      )}
      {action === null && (
        <p class="actions">
          <button type="button" onClick={() => setAction("note")}>
            {T.editNote}
          </button>
          <button type="button" onClick={() => setAction("unblock")}>
            {T.unblock}
          </button>
          {hasDirectory === true && server !== undefined && !delisted && (
            <button type="button" onClick={() => setAction("delist")}>
              {T.delistToo}
            </button>
          )}
        </p>
      )}
    </article>
  );
}
