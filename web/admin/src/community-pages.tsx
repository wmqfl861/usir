// SPDX-License-Identifier: AGPL-3.0-only
// The communities page: say which community an ID stands for (subject.tsx) and close it if
// it was created on this server, or block it if on another; those that are being closed
// (closing-communities.tsx), what the directory said
// about the listed ones (listed-communities.tsx), and the list of blocked communities,
// whose note can change and whose block can be lifted (admin-governance.yaml). Closing
// stops everybody in the community at once and can only be undone for some days, so the
// operator types the space ID again. On the official server the list also offers to delist
// a blocked community in the directory, a separate call to the directory (directory.yaml).

import { useState } from "preact/hooks";
import { type AdminApi, segment } from "./api.ts";
import { ClosingCommunities } from "./closing-communities.tsx";
import type { DirectoryApi } from "./directory.ts";
import { Foreign } from "./foreign.tsx";
import {
  type BlockedCommunity,
  type ClosingCommunity,
  canBeListed,
  type KnownCommunityAnswer,
  type Listed,
  serverOf,
  validRoomId,
  withoutPort,
} from "./governance.ts";
import { ListedCommunities } from "./listed-communities.tsx";
import { Entries, Reload, useLongList } from "./long-list.tsx";
import type { Go } from "./places.ts";
import {
  COMMON_TEXT as C,
  communityNotice,
  delistNotice,
  formatTime,
  REPORT_TEXT as R,
  SUBJECT_TEXT as S,
  COMMUNITY_TEXT as T,
} from "./strings.ts";
import { Before, CommunityFacts, CommunityName } from "./subject.tsx";
import { ToldForm, type Written } from "./told.tsx";
import { Confirm, Failure, NoteForm, useFailure, useRead } from "./ui.tsx";

export interface CommunitiesPageProps {
  api: AdminApi;
  onNavigate: Go;
  /** The space ID of a community to choose at once. */
  about?: string | undefined;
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
  about,
  onNavigate,
  onSessionEnded,
}: CommunitiesPageProps) {
  const [draft, setDraft] = useState(about ?? "");
  const [problem, setProblem] = useState<string | null>(null);
  const [spaceId, setSpaceId] = useState<string | null>(
    about !== undefined && validRoomId(about) ? about : null,
  );

  const [closures, setClosures] = useState(0);
  const list = useLongList({
    read: (from) => {
      const query = from === null ? "" : `?${new URLSearchParams({ cursor: from }).toString()}`;
      return api.call<Listed<BlockedCommunity>>("GET", `/blocked_communities${query}`);
    },
    of: [api],
    keyOf: (community) => community.space_id,
    onSessionEnded,
    noticeOf: communityNotice,
  });

  /** A new block goes first, as the list is newest first; a known one keeps its place. */
  const blocked = (community: BlockedCommunity) =>
    list.change((items) =>
      items.some((item) => item.space_id === community.space_id)
        ? items.map((item) => (item.space_id === community.space_id ? community : item))
        : [community, ...items],
    );
  const unblocked = (space: string) =>
    list.change((items) => items.filter((item) => item.space_id !== space));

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
          <div class="found">
            <Community
              key={spaceId}
              spaceId={spaceId}
              api={api}
              onNavigate={onNavigate}
              onSessionEnded={onSessionEnded}
              onClosed={() => setClosures(closures + 1)}
              onBlocked={blocked}
            />
          </div>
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
          <Reload list={list} />
        </p>
        <Entries list={list}>
          {(item) => (
            <BlockedEntry
              community={item}
              api={api}
              directory={directory}
              hasDirectory={hasDirectory}
              onSessionEnded={onSessionEnded}
              onChanged={blocked}
              onUnblocked={unblocked}
            />
          )}
        </Entries>
      </section>
    </>
  );
}

/** The community of a space ID, and what can be done with it: close it if it is this
 * server's, or block it. */
function Community({
  spaceId,
  api,
  onNavigate,
  onSessionEnded,
  onClosed,
  onBlocked,
}: {
  spaceId: string;
  api: AdminApi;
  onNavigate: Go;
  onSessionEnded: () => void;
  onClosed: () => void;
  onBlocked: (community: BlockedCommunity) => void;
}) {
  const [action, setAction] = useState<"close" | "block" | null>(null);
  const [done, setDone] = useState<string | null>(null);
  const [round, setRound] = useState(0);
  const { failure, fail, clear } = useFailure(onSessionEnded, communityNotice);
  const path = segment(spaceId);

  const read = useRead<KnownCommunityAnswer>(api, `/communities/${path}`, onSessionEnded, round);
  const known = read !== null && "value" in read ? read.value.community : null;
  const unknown = read !== null && "failed" in read && read.missing === true;
  // One of this server is always known. When it could not be read, the module still refuses
  // what does not apply.
  const canClose = known === null ? !unknown : known.local && known.state === "active";
  const canBlock = known === null || (!known.local && !known.blocked);
  const elsewhere = known === null || known.local ? null : withoutPort(known.server_name);
  /** The owner, if the accounts page can do something about them. */
  const owner =
    known?.owner !== undefined && known.local && serverOf(known.owner) === known.server_name
      ? known.owner
      : undefined;

  const close = async (written: Written) => {
    clear();
    try {
      const answer = await api.call<Closure>("POST", `/communities/${path}/closure`, written);
      setAction(null);
      setDone(T.closed(formatTime(answer.community.dissolves_ts)));
      setRound(round + 1);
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
      setRound(round + 1);
      onBlocked(answer.community);
    } catch (error) {
      fail(error);
    }
  };

  return (
    <article class="entry">
      <h3>{known === null ? spaceId : <CommunityName community={known} />}</h3>
      {read === null && <p class="state">{C.loading}</p>}
      {unknown && <p>{S.unknown}</p>}
      {known !== null && (
        <>
          <p class="ids">
            {spaceId} · {known.local ? S.createdHere : T.createdOn(known.server_name)}
          </p>
          <CommunityFacts community={known} api={api} onSessionEnded={onSessionEnded} />
        </>
      )}
      <Before
        subject={spaceId}
        here={spaceId}
        round={round}
        api={api}
        onNavigate={onNavigate}
        onSessionEnded={onSessionEnded}
      />
      <Failure text={failure} />
      {done !== null && <p class="done">{done}</p>}
      {action === "close" && (
        <ToldForm
          about="community"
          warning={T.closeHint}
          expected={spaceId}
          prompt={T.confirmClose(spaceId)}
          label={T.close}
          written={{}}
          onSubmit={close}
          onCancel={() => setAction(null)}
        />
      )}
      {action === "block" && (
        <NoteForm label={T.block} initial="" onSubmit={block} onCancel={() => setAction(null)}>
          <p class="hint">{T.blockHint}</p>
        </NoteForm>
      )}
      {action === null && read !== null && (
        <p class="actions">
          {done === null && canClose && (
            <button type="button" onClick={() => setAction("close")}>
              {T.close}
            </button>
          )}
          {done === null && canBlock && (
            <button type="button" onClick={() => setAction("block")}>
              {T.block}
            </button>
          )}
          {owner !== undefined && (
            <button type="button" onClick={() => onNavigate("accounts", owner, spaceId)}>
              {S.ownerAccount}
            </button>
          )}
          {known !== null && (
            <button type="button" onClick={() => onNavigate("media", spaceId, spaceId)}>
              {S.files}
            </button>
          )}
          {elsewhere !== null && (
            <button type="button" onClick={() => onNavigate("servers", elsewhere, spaceId)}>
              {R.goToServer(elsewhere)}
            </button>
          )}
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
          {hasDirectory === true &&
            server !== undefined &&
            canBeListed(community.space_id) &&
            !delisted && (
              <button type="button" onClick={() => setAction("delist")}>
                {T.delistToo}
              </button>
            )}
        </p>
      )}
    </article>
  );
}
