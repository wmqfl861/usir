// SPDX-License-Identifier: AGPL-3.0-only
// The files page: look at a file given by its mxc:// address, quarantine it, lift the
// quarantine or delete it, and list the files this server holds for a community with the
// same actions on each (admin-governance.yaml; the list is WP2's). Deleting cannot be
// undone and is confirmed; only this server's own files can be deleted, the module says
// so otherwise. Files sent encrypted are ciphertext here: their keys are in the messages.

import { useState } from "preact/hooks";
import { type AdminApi, segment } from "./api.ts";
import { FileActions } from "./file-entry.tsx";
import type { MediaTarget } from "./files.ts";
import { type Listed, type MediaFile, parseMxc, validRoomId } from "./governance.ts";
import { Entries, useLongList } from "./long-list.tsx";
import { COMMUNITY_TEXT, filesNotice, formatSize, formatTime, MEDIA_TEXT as M } from "./strings.ts";

export interface MediaPageProps {
  api: AdminApi;
  onSessionEnded: () => void;
  /** The address of a file, or the space ID of a community, to begin with. */
  about?: string | undefined;
}

export function MediaPage({ about = "", ...props }: MediaPageProps) {
  const community = validRoomId(about);
  return (
    <>
      <ByAddress {...props} about={community ? "" : about} />
      <OfCommunity {...props} about={community ? about : ""} />
    </>
  );
}

type PartProps = MediaPageProps & { about: string };

function ByAddress({ api, onSessionEnded, about }: PartProps) {
  const [draft, setDraft] = useState(about);
  const [problem, setProblem] = useState<string | null>(null);
  const [target, setTarget] = useState<MediaTarget | null>(() => parseMxc(about));

  const choose = () => {
    const parsed = parseMxc(draft.trim());
    setProblem(parsed === null ? M.badUri : null);
    setTarget(parsed);
  };

  return (
    <section>
      <h3>{M.find}</h3>
      <form
        class="add"
        onSubmit={(event) => {
          event.preventDefault();
          choose();
        }}
      >
        <label>
          {M.uriLabel}{" "}
          <input
            value={draft}
            placeholder={M.uriPlaceholder}
            autocomplete="off"
            spellcheck={false}
            onInput={(event) => setDraft((event.currentTarget as HTMLInputElement).value)}
          />
        </label>{" "}
        <button type="submit">{M.choose}</button>
      </form>
      {problem !== null && (
        <p class="notice" role="alert">
          {problem}
        </p>
      )}
      {target !== null && (
        <article class="entry" key={`${target.serverName}/${target.mediaId}`}>
          <h3>{`mxc://${target.serverName}/${target.mediaId}`}</h3>
          <FileActions
            api={api}
            onSessionEnded={onSessionEnded}
            target={target}
            keys={null}
            quarantined={null}
          />
        </article>
      )}
    </section>
  );
}

function OfCommunity({ api, onSessionEnded, about }: PartProps) {
  const [draft, setDraft] = useState(about);
  const [problem, setProblem] = useState<string | null>(null);
  /** The community asked about, and how often one was, so that asking again reads again. */
  const [asked, setAsked] = useState<{ space: string; times: number } | null>(
    validRoomId(about) ? { space: about, times: 0 } : null,
  );

  const show = () => {
    const space = draft.trim();
    const valid = validRoomId(space);
    setProblem(valid ? null : COMMUNITY_TEXT.badSpaceId);
    setAsked(valid ? { space, times: (asked?.times ?? 0) + 1 } : null);
  };

  return (
    <section>
      <h3>{M.community}</h3>
      <p class="hint">{M.communityHint}</p>
      <form
        class="add"
        onSubmit={(event) => {
          event.preventDefault();
          show();
        }}
      >
        <label>
          {COMMUNITY_TEXT.spaceIdLabel}{" "}
          <input
            value={draft}
            placeholder={COMMUNITY_TEXT.spaceIdPlaceholder}
            autocomplete="off"
            spellcheck={false}
            onInput={(event) => setDraft((event.currentTarget as HTMLInputElement).value)}
          />
        </label>{" "}
        <button type="submit">{M.list}</button>
      </form>
      {problem !== null && (
        <p class="notice" role="alert">
          {problem}
        </p>
      )}
      {asked !== null && (
        <Files key={asked.times} space={asked.space} api={api} onSessionEnded={onSessionEnded} />
      )}
    </section>
  );
}

function Files({ space, api, onSessionEnded }: MediaPageProps & { space: string }) {
  const list = useLongList({
    read: (from) => {
      const query = from === null ? "" : `?${new URLSearchParams({ cursor: from }).toString()}`;
      return api.call<Listed<MediaFile>>("GET", `/communities/${segment(space)}/media${query}`);
    },
    of: [api, space],
    keyOf: (file) => file.claim_id,
    onSessionEnded,
    noticeOf: filesNotice,
  });
  return (
    <Entries list={list}>
      {(file) => <FileEntry api={api} onSessionEnded={onSessionEnded} file={file} />}
    </Entries>
  );
}

function FileEntry({ api, onSessionEnded, file }: MediaPageProps & { file: MediaFile }) {
  const target = parseMxc(file.mxc_uri);
  return (
    <article class="entry">
      <h3>{file.mxc_uri}</h3>
      <p class="meta">
        {formatSize(file.size)}
        {file.media_type !== undefined && ` · ${file.media_type}`}
        {` · ${M.uploaded(file.user_id, formatTime(file.ts))}`}
      </p>
      {(file.room_id !== undefined || file.event_id !== undefined) && (
        <p class="ids">
          {file.room_id !== undefined && M.inRoom(file.room_id)}
          {file.room_id !== undefined && file.event_id !== undefined && " · "}
          {file.event_id}
        </p>
      )}
      {target !== null && (
        <FileActions
          api={api}
          onSessionEnded={onSessionEnded}
          target={target}
          keys={null}
          quarantined={file.quarantined}
        />
      )}
    </article>
  );
}
