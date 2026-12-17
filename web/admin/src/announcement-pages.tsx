// SPDX-License-Identifier: AGPL-3.0-only
// The operator's announcements (admin-governance.yaml): what every app of this server shows
// (server_info.announcements, client-auth.yaml, WP1), a shutdown included (R01-09).
// Publish, change and take down; a changed announcement is shown again as new. Titles and
// bodies are plain text, rendered as text with their line breaks.

import { useEffect, useState } from "preact/hooks";
import {
  type Announcement,
  type AnnouncementFields,
  fieldsOf,
  lengthOf,
  MAX_BODY,
  MAX_TITLE,
  newestFirst,
  sizeOf,
} from "./announcements.ts";
import { type AdminApi, segment } from "./api.ts";
import {
  ANNOUNCEMENT_TEXT as A,
  announcementNotice,
  COMMON_TEXT as C,
  formatTime,
  LANG_LABELS,
  langLabel,
} from "./strings.ts";
import { Confirm, Failure, useFailure } from "./ui.tsx";

export interface AnnouncementsPageProps {
  api: AdminApi;
  onSessionEnded: () => void;
}

interface Answer {
  v: 1;
  announcement: Announcement;
}

const kib = (bytes: number): string => (bytes / 1024).toFixed(1);

export function AnnouncementsPage({ api, onSessionEnded }: AnnouncementsPageProps) {
  const [items, setItems] = useState<Announcement[] | null>(null);
  const [round, setRound] = useState(0);
  const listing = useFailure(onSessionEnded, announcementNotice);

  useEffect(() => {
    let cancelled = false;
    setItems(null);
    listing.clear();
    api.call<{ v: 1; items: Announcement[] }>("GET", "/announcements").then(
      (answer) => {
        if (!cancelled) {
          setItems(newestFirst(answer.items));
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

  /** A published or changed announcement goes where its new ts puts it. */
  const put = (announcement: Announcement) =>
    setItems((current) =>
      newestFirst([...(current ?? []).filter((a) => a.id !== announcement.id), announcement]),
    );
  const removed = (id: string) =>
    setItems((current) => (current ?? []).filter((item) => item.id !== id));

  const publish = async (fields: AnnouncementFields) => {
    put((await api.call<Answer>("POST", "/announcements", fields)).announcement);
  };

  return (
    <>
      <p class="hint">{A.hint}</p>
      <section>
        <h3>{A.publish}</h3>
        <AnnouncementForm
          label={A.publishNow}
          onSubmit={publish}
          onSessionEnded={onSessionEnded}
          clearAfter
        />
      </section>
      <section>
        <h3>{A.list}</h3>
        <p class="filters">
          <button type="button" onClick={() => setRound(round + 1)}>
            {C.reload}
          </button>
        </p>
        <Failure text={listing.failure} />
        {items === null && <p class="state">{C.loading}</p>}
        {items !== null && listing.failure === null && (
          <p class="meta usage">{A.usage(items.length, kib(sizeOf(items)))}</p>
        )}
        {items !== null && items.length === 0 && listing.failure === null && <p>{C.empty}</p>}
        {items !== null && items.length > 0 && (
          <ul class="entries">
            {items.map((item) => (
              <li key={item.id}>
                <AnnouncementEntry
                  announcement={item}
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

/** The form of a new announcement, or of a change to ``initial``. */
function AnnouncementForm({
  initial,
  label,
  onSubmit,
  onCancel,
  onSessionEnded,
  clearAfter = false,
}: {
  initial?: Announcement;
  label: string;
  onSubmit: (fields: AnnouncementFields) => Promise<void>;
  onCancel?: () => void;
  onSessionEnded: () => void;
  clearAfter?: boolean;
}) {
  const [title, setTitle] = useState(initial?.title ?? "");
  const [body, setBody] = useState(initial?.body ?? "");
  const [lang, setLang] = useState(initial?.lang ?? "");
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const { failure, fail, clear } = useFailure(onSessionEnded, announcementNotice);
  // A tag the form does not offer, set through the API, stays selectable.
  const offered = Object.keys(LANG_LABELS);
  const langs = offered.includes(lang) ? offered : [...offered, lang];

  const submit = async () => {
    clear();
    const fields = fieldsOf(title, body, lang);
    if (fields === null) {
      setProblem(A.noBody);
      return;
    }
    setProblem(null);
    setBusy(true);
    try {
      await onSubmit(fields);
      if (clearAfter) {
        setTitle("");
        setBody("");
        setLang("");
      }
    } catch (error) {
      fail(error);
    } finally {
      setBusy(false);
    }
  };

  return (
    <form
      class="note-form announcement-form"
      onSubmit={(event) => {
        event.preventDefault();
        void submit();
      }}
    >
      {initial !== undefined && <p class="confirm">{A.changeHint}</p>}
      <label>
        {A.titleLabel}
        <input
          name="title"
          value={title}
          maxLength={MAX_TITLE}
          autocomplete="off"
          onInput={(event) => setTitle((event.currentTarget as HTMLInputElement).value)}
        />
      </label>
      <label>
        {A.bodyLabel}
        <textarea
          name="body"
          value={body}
          maxLength={MAX_BODY}
          rows={6}
          onInput={(event) => setBody((event.currentTarget as HTMLTextAreaElement).value)}
        />
      </label>
      <p class="meta written">{A.written(lengthOf(body.trim()))}</p>
      <label>
        {A.langLabel}
        <select
          name="lang"
          value={lang}
          onChange={(event) => setLang((event.currentTarget as HTMLSelectElement).value)}
        >
          {langs.map((tag) => (
            <option key={tag} value={tag}>
              {langLabel(tag)}
            </option>
          ))}
        </select>
      </label>
      <p class="actions">
        <button type="submit" disabled={busy}>
          {label}
        </button>
        {onCancel !== undefined && (
          <button type="button" onClick={onCancel} disabled={busy}>
            {C.cancel}
          </button>
        )}
      </p>
      {problem !== null && (
        <p class="notice" role="alert">
          {problem}
        </p>
      )}
      <Failure text={failure} />
    </form>
  );
}

function AnnouncementEntry({
  announcement,
  api,
  onSessionEnded,
  onChanged,
  onRemoved,
}: AnnouncementsPageProps & {
  announcement: Announcement;
  onChanged: (announcement: Announcement) => void;
  onRemoved: (id: string) => void;
}) {
  const [action, setAction] = useState<"edit" | "remove" | null>(null);
  const { failure, fail, clear } = useFailure(onSessionEnded, announcementNotice);
  const path = `/announcements/${segment(announcement.id)}`;

  const change = async (fields: AnnouncementFields) => {
    onChanged((await api.call<Answer>("PUT", path, fields)).announcement);
    setAction(null);
  };
  const remove = async () => {
    clear();
    try {
      await api.call<unknown>("DELETE", path);
      onRemoved(announcement.id);
    } catch (error) {
      fail(error);
    }
  };
  const lang = announcement.lang ?? "";

  return (
    <article class="entry announcement" data-id={announcement.id}>
      <h3>{announcement.title ?? A.untitled}</h3>
      <p class="meta">
        {A.updatedAt(formatTime(announcement.ts))} · {langLabel(lang)}
      </p>
      <blockquote>{announcement.body}</blockquote>
      <Failure text={failure} />
      {action === "edit" && (
        <AnnouncementForm
          initial={announcement}
          label={A.save}
          onSubmit={change}
          onCancel={() => setAction(null)}
          onSessionEnded={onSessionEnded}
        />
      )}
      {action === "remove" && (
        <Confirm
          warning={A.takeDownHint}
          label={A.takeDown}
          onConfirm={remove}
          onCancel={() => setAction(null)}
        />
      )}
      {action === null && (
        <p class="actions">
          <button
            type="button"
            onClick={() => {
              clear();
              setAction("edit");
            }}
          >
            {A.edit}
          </button>
          <button
            type="button"
            onClick={() => {
              clear();
              setAction("remove");
            }}
          >
            {A.takeDown}
          </button>
        </p>
      )}
    </article>
  );
}
