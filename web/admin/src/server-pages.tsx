// SPDX-License-Identifier: AGPL-3.0-only
// The page of blocked servers: block a server or every server below a domain, change
// the note of an entry and lift it (admin-governance.yaml). A block takes effect at once;
// what it cannot stop is in docs/adr/0004-server-blocking.md.

import { useEffect, useState } from "preact/hooks";
import { type AdminApi, segment } from "./api.ts";
import { type BlockedServer, blockedServerEntry } from "./governance.ts";
import { COMMON_TEXT as C, formatTime, SERVER_TEXT as S, serverNotice } from "./strings.ts";
import { Confirm, Failure, MAX_NOTE, NoteForm, useFailure } from "./ui.tsx";

export interface ServersPageProps {
  api: AdminApi;
  onSessionEnded: () => void;
}

interface Answer {
  v: 1;
  server: BlockedServer;
}

const withNote = (note: string): { v: 1; note?: string } =>
  note === "" ? { v: 1 } : { v: 1, note };

export function ServersPage({ api, onSessionEnded }: ServersPageProps) {
  const [items, setItems] = useState<BlockedServer[] | null>(null);
  const [round, setRound] = useState(0);
  const listing = useFailure(onSessionEnded, serverNotice);

  useEffect(() => {
    let cancelled = false;
    setItems(null);
    listing.clear();
    api.call<{ v: 1; items: BlockedServer[] }>("GET", "/blocked_servers").then(
      (answer) => {
        if (!cancelled) {
          setItems(answer.items);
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

  /** A known entry keeps its place; a new one goes where the sorted list has room for it. */
  const put = (server: BlockedServer) =>
    setItems((current) => {
      const list = current ?? [];
      if (list.some((item) => item.entry === server.entry)) {
        return list.map((item) => (item.entry === server.entry ? server : item));
      }
      const at = list.findIndex((item) => item.entry > server.entry);
      return at === -1 ? [...list, server] : [...list.slice(0, at), server, ...list.slice(at)];
    });
  const removed = (entry: string) =>
    setItems((current) => (current ?? []).filter((item) => item.entry !== entry));

  return (
    <>
      <p class="hint">{S.hint}</p>
      <AddServer api={api} onSessionEnded={onSessionEnded} onBlocked={put} />
      <section>
        <h3>{S.list}</h3>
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
              <li key={item.entry}>
                <ServerEntry
                  server={item}
                  api={api}
                  onSessionEnded={onSessionEnded}
                  onChanged={put}
                  onRemoved={removed}
                />
              </li>
            ))}
          </ul>
        )}
      </section>
    </>
  );
}

function AddServer({
  api,
  onSessionEnded,
  onBlocked,
}: ServersPageProps & { onBlocked: (server: BlockedServer) => void }) {
  const [draft, setDraft] = useState("");
  const [note, setNote] = useState("");
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const { failure, fail, clear } = useFailure(onSessionEnded, serverNotice);

  const add = async () => {
    clear();
    const entry = blockedServerEntry(draft);
    if (entry === null) {
      setProblem(S.badEntry);
      return;
    }
    setProblem(null);
    setBusy(true);
    try {
      const answer = await api.call<Answer>(
        "PUT",
        `/blocked_servers/${segment(entry)}`,
        withNote(note.trim()),
      );
      onBlocked(answer.server);
      setDraft("");
      setNote("");
    } catch (error) {
      fail(error);
    } finally {
      setBusy(false);
    }
  };

  return (
    <section>
      <h3>{S.add}</h3>
      <form
        class="note-form"
        onSubmit={(event) => {
          event.preventDefault();
          void add();
        }}
      >
        <label>
          {S.entryLabel}
          <input
            value={draft}
            placeholder={S.entryPlaceholder}
            autocomplete="off"
            spellcheck={false}
            onInput={(event) => setDraft((event.currentTarget as HTMLInputElement).value)}
          />
        </label>
        <label>
          {C.noteLabel}
          <textarea
            maxLength={MAX_NOTE}
            value={note}
            onInput={(event) => setNote((event.currentTarget as HTMLTextAreaElement).value)}
          />
        </label>
        <p class="actions">
          <button type="submit" disabled={busy}>
            {S.block}
          </button>
        </p>
      </form>
      {problem !== null && (
        <p class="notice" role="alert">
          {problem}
        </p>
      )}
      <Failure text={failure} />
    </section>
  );
}

function ServerEntry({
  server,
  api,
  onSessionEnded,
  onChanged,
  onRemoved,
}: ServersPageProps & {
  server: BlockedServer;
  onChanged: (server: BlockedServer) => void;
  onRemoved: (entry: string) => void;
}) {
  const [action, setAction] = useState<"note" | "unblock" | null>(null);
  const { failure, fail, clear } = useFailure(onSessionEnded, serverNotice);
  const path = `/blocked_servers/${segment(server.entry)}`;

  const note = async (text: string) => {
    clear();
    try {
      onChanged((await api.call<Answer>("PUT", path, withNote(text))).server);
      setAction(null);
    } catch (error) {
      fail(error);
    }
  };
  const unblock = async () => {
    clear();
    try {
      await api.call<unknown>("DELETE", path);
      onRemoved(server.entry);
    } catch (error) {
      fail(error);
    }
  };

  return (
    <article class="entry">
      <h3>{server.entry}</h3>
      <p class="meta">{S.blockedAt(formatTime(server.blocked_ts))}</p>
      {server.note !== undefined && <p class="note">{C.note(server.note)}</p>}
      <Failure text={failure} />
      {action === "note" && (
        <NoteForm
          label={C.confirm}
          initial={server.note ?? ""}
          onSubmit={note}
          onCancel={() => setAction(null)}
        />
      )}
      {action === "unblock" && (
        <Confirm
          warning={S.unblockHint}
          label={S.unblock}
          onConfirm={unblock}
          onCancel={() => setAction(null)}
        />
      )}
      {action === null && (
        <p class="actions">
          <button type="button" onClick={() => setAction("note")}>
            {S.editNote}
          </button>
          <button type="button" onClick={() => setAction("unblock")}>
            {S.unblock}
          </button>
        </p>
      )}
    </article>
  );
}
