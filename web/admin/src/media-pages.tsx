// SPDX-License-Identifier: AGPL-3.0-only
// The files page: look at a file given by its mxc:// address, quarantine it, lift the
// quarantine or delete it, and list the files this server holds for a community with the
// same actions on each (admin-governance.yaml; the list is WP2's). Deleting cannot be
// undone and is confirmed; only this server's own files can be deleted, the module says
// so otherwise. Files sent encrypted are ciphertext here: their keys are in the messages.

import { useEffect, useRef, useState } from "preact/hooks";
import { type AdminApi, segment } from "./api.ts";
import { FileActions } from "./file-entry.tsx";
import type { MediaTarget } from "./files.ts";
import { type Listed, type MediaFile, parseMxc, validRoomId } from "./governance.ts";
import {
  COMMON_TEXT as C,
  COMMUNITY_TEXT,
  filesNotice,
  formatSize,
  formatTime,
  MEDIA_TEXT as M,
} from "./strings.ts";
import { Failure, useFailure } from "./ui.tsx";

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
  const [spaceId, setSpaceId] = useState<string | null>(null);
  const [items, setItems] = useState<MediaFile[] | null>(null);
  const [cursor, setCursor] = useState<string | null>(null);
  const { failure, fail, clear } = useFailure(onSessionEnded, filesNotice);
  /** Answers to an earlier request than the last one are dropped. */
  const latest = useRef(0);

  const read = (space: string, from: string | null) => {
    const query = from === null ? "" : `?${new URLSearchParams({ cursor: from }).toString()}`;
    return api.call<Listed<MediaFile>>("GET", `/communities/${segment(space)}/media${query}`);
  };

  const show = async () => {
    const space = draft.trim();
    const request = ++latest.current;
    clear();
    if (!validRoomId(space)) {
      setProblem(COMMUNITY_TEXT.badSpaceId);
      setSpaceId(null);
      return;
    }
    setProblem(null);
    setSpaceId(space);
    setItems(null);
    setCursor(null);
    try {
      const page = await read(space, null);
      if (request === latest.current) {
        setItems(page.items);
        setCursor(page.next_cursor ?? null);
      }
    } catch (error) {
      if (request === latest.current) {
        setItems([]);
        fail(error);
      }
    }
  };

  useEffect(() => {
    if (about !== "") {
      void show();
    }
  }, []);

  const more = async () => {
    if (spaceId === null || cursor === null) {
      return;
    }
    const request = latest.current;
    try {
      const page = await read(spaceId, cursor);
      if (request === latest.current) {
        setItems((current) => [...(current ?? []), ...page.items]);
        setCursor(page.next_cursor ?? null);
      }
    } catch (error) {
      if (request === latest.current) {
        fail(error);
      }
    }
  };

  return (
    <section>
      <h3>{M.community}</h3>
      <p class="hint">{M.communityHint}</p>
      <form
        class="add"
        onSubmit={(event) => {
          event.preventDefault();
          void show();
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
      <Failure text={failure} />
      {spaceId !== null && items === null && <p class="state">{C.loading}</p>}
      {spaceId !== null && items !== null && items.length === 0 && failure === null && (
        <p>{C.empty}</p>
      )}
      {spaceId !== null && items !== null && items.length > 0 && (
        <ul class="entries" key={spaceId}>
          {items.map((file) => (
            <li key={file.claim_id}>
              <FileEntry api={api} onSessionEnded={onSessionEnded} file={file} />
            </li>
          ))}
        </ul>
      )}
      {spaceId !== null && cursor !== null && (
        <button type="button" onClick={more}>
          {C.more}
        </button>
      )}
    </section>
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
