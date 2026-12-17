// SPDX-License-Identifier: AGPL-3.0-only
// The directory's pages in the official server's backend (docs/adr/0007, point 6): the
// communities the directory knows, the review queue, the directory's reports, refused
// servers, keywords and categories. Each calls the directory's /admin/v1 through
// DirectoryApi (contracts/http/directory.yaml). Text from the directory (names,
// descriptions, notes, reported messages) is only ever rendered as text.

import { Fragment } from "preact";
import { useEffect, useState } from "preact/hooks";
import { ApiError, segment } from "./api.ts";
import {
  type Categories,
  type Category,
  type DirectoryApi,
  type DirectoryReport,
  type Evidence,
  LISTING_STATUSES,
  type ListingEntry,
  type ListingStatus,
  type Page,
  type StringList,
} from "./directory.ts";
import type { DirectoryPath } from "./routes.ts";
import {
  DIRECTORY_TEXT as D,
  directoryNotice,
  EVIDENCE_LABELS,
  formatTime,
  reasonLabel,
  STATUS_LABELS,
} from "./strings.ts";

const MAX_NOTE = 1000;
const MAX_ITEM = 255;
const MAX_NAME = 64;
/** common.yaml ServerName, at most 255 characters. */
const SERVER_NAME_RE = /^(?:[A-Za-z0-9.-]+|\[[0-9A-Fa-f:.]+\])(?::[0-9]{1,5})?$/;
const CATEGORY_KEY_RE = /^[a-z][a-z0-9_]{0,31}$/;

export interface DirectoryPageProps {
  page: DirectoryPath;
  directory: DirectoryApi;
  /** The backend session ended while a call was made: back to the login notice. */
  onSessionEnded: () => void;
}

export function DirectoryPage({ page, directory, onSessionEnded }: DirectoryPageProps) {
  const props = { directory, onSessionEnded };
  switch (page) {
    case "directory":
      return <Listings {...props} review={false} />;
    case "directory/review":
      return <Listings {...props} review={true} />;
    case "directory/reports":
      return <Reports {...props} />;
    case "directory/servers":
      return <StringListPage {...props} path="/rejected_servers" kind="server" />;
    case "directory/keywords":
      return <StringListPage {...props} path="/keywords" kind="keyword" />;
    case "directory/categories":
      return <CategoriesPage {...props} />;
  }
}

interface CallProps {
  directory: DirectoryApi;
  onSessionEnded: () => void;
}

/** The notice of the last failed call; an ended backend session leaves the page. */
function useFailure(onSessionEnded: () => void) {
  const [failure, setFailure] = useState<string | null>(null);
  const fail = (error: unknown) => {
    if (error instanceof ApiError && error.needsLogin) {
      onSessionEnded();
      return;
    }
    setFailure(directoryNotice(error));
  };
  return { failure, fail, clear: () => setFailure(null) };
}

function Failure({ text }: { text: string | null }) {
  return text === null ? null : (
    <p class="notice" role="alert">
      {text}
    </p>
  );
}

// ---- Communities and the review queue -----------------------------------------------

type Action = "remove" | "restore" | "approve" | "note";

const ACTION_LABELS: Record<Action, string> = {
  remove: D.remove,
  restore: D.restore,
  approve: D.approve,
  note: D.editNote,
};

/** What an operator can do with an entry. A note on an entry under review would approve it. */
function actionsFor(status: ListingStatus): Action[] {
  switch (status) {
    case "review":
      return ["approve", "remove"];
    case "removed":
      return ["restore", "note"];
    case "rejected_server":
      return [];
    default:
      return ["remove", "note"];
  }
}

/** The request's `listed`: false keeps a removed entry removed, true leaves others as they are. */
function listedFor(action: Action, status: ListingStatus): boolean {
  if (action === "remove") {
    return false;
  }
  if (action === "note") {
    return status !== "removed";
  }
  return true;
}

function listingPath(entry: { server_name: string; space_id: string }): string {
  return `/listings/${segment(entry.server_name)}/${segment(entry.space_id)}`;
}

function Listings({ directory, onSessionEnded, review }: CallProps & { review: boolean }) {
  const [status, setStatus] = useState<ListingStatus | "">("");
  const [items, setItems] = useState<ListingEntry[] | null>(null);
  const [next, setNext] = useState<string | null>(null);
  const [round, setRound] = useState(0);
  const { failure, fail, clear } = useFailure(onSessionEnded);

  const read = (cursor: string | null) => {
    const query = new URLSearchParams();
    if (!review && status !== "") {
      query.set("status", status);
    }
    if (cursor !== null) {
      query.set("cursor", cursor);
    }
    const qs = query.toString();
    const path = (review ? "/review_queue" : "/listings") + (qs ? `?${qs}` : "");
    return directory.call<Page<ListingEntry>>("GET", path);
  };

  useEffect(() => {
    let cancelled = false;
    setItems(null);
    clear();
    read(null).then(
      (page) => {
        if (!cancelled) {
          setItems(page.items);
          setNext(page.next_cursor ?? null);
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
  }, [directory, review, status, round]);

  const more = async () => {
    if (next === null) {
      return;
    }
    try {
      const page = await read(next);
      setItems([...(items ?? []), ...page.items]);
      setNext(page.next_cursor ?? null);
    } catch (error) {
      fail(error);
    }
  };

  const replace = (entry: ListingEntry) =>
    setItems((items ?? []).map((e) => (sameListing(e, entry) ? entry : e)));

  return (
    <Fragment>
      {!review && (
        <p class="filters">
          <label>
            {D.status}{" "}
            <select
              value={status}
              onChange={(event) =>
                setStatus((event.currentTarget as HTMLSelectElement).value as ListingStatus | "")
              }
            >
              <option value="">{D.all}</option>
              {LISTING_STATUSES.map((s) => (
                <option key={s} value={s}>
                  {STATUS_LABELS[s]}
                </option>
              ))}
            </select>
          </label>{" "}
          <button type="button" onClick={() => setRound(round + 1)}>
            {D.reload}
          </button>
        </p>
      )}
      <Failure text={failure} />
      <EntryList
        items={items}
        directory={directory}
        fail={fail}
        clear={clear}
        onChanged={replace}
      />
      {next !== null && (
        <button type="button" onClick={more}>
          {D.more}
        </button>
      )}
    </Fragment>
  );
}

function sameListing(a: ListingEntry, b: ListingEntry): boolean {
  return a.server_name === b.server_name && a.space_id === b.space_id;
}

interface EntryListProps {
  items: ListingEntry[] | null;
  directory: DirectoryApi;
  fail: (error: unknown) => void;
  clear: () => void;
  onChanged: (entry: ListingEntry) => void;
}

function EntryList({ items, ...rest }: EntryListProps) {
  if (items === null) {
    return <p class="state">{D.loading}</p>;
  }
  if (items.length === 0) {
    return <p>{D.empty}</p>;
  }
  return (
    <ul class="entries">
      {items.map((entry) => (
        <li key={`${entry.server_name} ${entry.space_id}`}>
          <Entry entry={entry} {...rest} />
        </li>
      ))}
    </ul>
  );
}

function Entry({
  entry,
  directory,
  fail,
  clear,
  onChanged,
}: Omit<EntryListProps, "items"> & { entry: ListingEntry }) {
  const [acting, setActing] = useState<Action | null>(null);
  const submit = async (action: Action, note: string) => {
    const body: { v: 1; listed: boolean; note?: string } = {
      v: 1,
      listed: listedFor(action, entry.status),
    };
    if (note !== "" || action === "note") {
      body.note = note;
    }
    try {
      onChanged(await directory.call<ListingEntry>("PATCH", listingPath(entry), body));
      setActing(null);
      clear();
    } catch (error) {
      fail(error);
    }
  };
  return (
    <article class="entry" data-status={entry.status}>
      <ListingSummary entry={entry} />
      {entry.status === "rejected_server" && <p class="hint">{D.rejectedHint}</p>}
      {acting === null ? (
        <p class="actions">
          {actionsFor(entry.status).map((action) => (
            <button key={action} type="button" onClick={() => setActing(action)}>
              {ACTION_LABELS[action]}
            </button>
          ))}
        </p>
      ) : (
        <NoteForm
          label={ACTION_LABELS[acting]}
          initial={acting === "note" ? (entry.note ?? "") : ""}
          onSubmit={(note) => submit(acting, note)}
          onCancel={() => setActing(null)}
        />
      )}
    </article>
  );
}

function ListingSummary({ entry }: { entry: ListingEntry }) {
  const card = entry.card;
  return (
    <Fragment>
      <h3>{card?.name ?? entry.space_id}</h3>
      <p class="ids">
        <span>{entry.server_name}</span> <code>{entry.space_id}</code>
      </p>
      {card?.description !== undefined && <p class="description">{card.description}</p>}
      {card !== undefined && (
        <p class="meta">
          {card.category} · {card.tags.join("、")} · {card.lang} · {D.members(card.member_count)}
        </p>
      )}
      <p class="meta">
        <strong>{STATUS_LABELS[entry.status]}</strong> {D.since(formatTime(entry.status_ts))} ·{" "}
        {D.submitted(formatTime(entry.submitted_ts))}
      </p>
      {entry.review_reason !== undefined && <p>{D.reviewReason(entry.review_reason)}</p>}
      {entry.last_error !== undefined && <p>{D.lastError(entry.last_error)}</p>}
      {entry.approved === true && <p>{D.approved}</p>}
      {entry.note !== undefined && entry.note !== "" && <p class="note">{D.note(entry.note)}</p>}
    </Fragment>
  );
}

function NoteForm({
  label,
  initial,
  onSubmit,
  onCancel,
}: {
  label: string;
  initial: string;
  onSubmit: (note: string) => Promise<void>;
  onCancel: () => void;
}) {
  const [note, setNote] = useState(initial);
  const [busy, setBusy] = useState(false);
  return (
    <form
      class="note-form"
      onSubmit={async (event) => {
        event.preventDefault();
        setBusy(true);
        try {
          await onSubmit(note.trim());
        } finally {
          setBusy(false);
        }
      }}
    >
      <label>
        {D.noteLabel}
        <textarea
          maxLength={MAX_NOTE}
          value={note}
          onInput={(event) => setNote((event.currentTarget as HTMLTextAreaElement).value)}
        />
      </label>
      <p class="actions">
        <button type="submit" disabled={busy}>
          {label}
        </button>
        <button type="button" onClick={onCancel} disabled={busy}>
          {D.cancel}
        </button>
      </p>
    </form>
  );
}

// ---- The directory's reports ---------------------------------------------------------

function Reports({ directory, onSessionEnded }: CallProps) {
  const [state, setState] = useState<"open" | "resolved">("open");
  const [items, setItems] = useState<DirectoryReport[] | null>(null);
  const [next, setNext] = useState<string | null>(null);
  const { failure, fail, clear } = useFailure(onSessionEnded);

  const read = (cursor: string | null) => {
    const query = new URLSearchParams({ state });
    if (cursor !== null) {
      query.set("cursor", cursor);
    }
    return directory.call<Page<DirectoryReport>>("GET", `/reports?${query.toString()}`);
  };

  useEffect(() => {
    let cancelled = false;
    setItems(null);
    clear();
    read(null).then(
      (page) => {
        if (!cancelled) {
          setItems(page.items);
          setNext(page.next_cursor ?? null);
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
  }, [directory, state]);

  const more = async () => {
    if (next === null) {
      return;
    }
    try {
      const page = await read(next);
      setItems([...(items ?? []), ...page.items]);
      setNext(page.next_cursor ?? null);
    } catch (error) {
      fail(error);
    }
  };

  const replace = (report: DirectoryReport) =>
    setItems((items ?? []).map((r) => (r.id === report.id ? report : r)));

  return (
    <Fragment>
      <p class="filters">
        <label>
          {D.state}{" "}
          <select
            value={state}
            onChange={(event) =>
              setState((event.currentTarget as HTMLSelectElement).value as "open" | "resolved")
            }
          >
            <option value="open">{D.open}</option>
            <option value="resolved">{D.resolved}</option>
          </select>
        </label>
      </p>
      <Failure text={failure} />
      {items === null ? (
        <p class="state">{D.loading}</p>
      ) : items.length === 0 ? (
        <p>{D.empty}</p>
      ) : (
        <ul class="entries">
          {items.map((report) => (
            <li key={report.id}>
              <ReportEntry
                report={report}
                directory={directory}
                fail={fail}
                clear={clear}
                onChanged={replace}
              />
            </li>
          ))}
        </ul>
      )}
      {next !== null && (
        <button type="button" onClick={more}>
          {D.more}
        </button>
      )}
    </Fragment>
  );
}

type ReportAction = "resolve" | "reopen" | "note" | "remove";

function ReportEntry({
  report,
  directory,
  fail,
  clear,
  onChanged,
}: {
  report: DirectoryReport;
  directory: DirectoryApi;
  fail: (error: unknown) => void;
  clear: () => void;
  onChanged: (report: DirectoryReport) => void;
}) {
  const [acting, setActing] = useState<ReportAction | null>(null);
  const listing = report.listing;
  const actions: ReportAction[] = [report.state === "open" ? "resolve" : "reopen", "note"];
  if (listing !== undefined && actionsFor(listing.status).includes("remove")) {
    actions.push("remove");
  }
  const labels: Record<ReportAction, string> = {
    resolve: D.resolve,
    reopen: D.reopen,
    note: D.editNote,
    remove: D.removeCommunity,
  };
  const submit = async (action: ReportAction, note: string) => {
    try {
      if (action === "remove" && listing !== undefined) {
        const body: { v: 1; listed: false; note?: string } = { v: 1, listed: false };
        if (note !== "") {
          body.note = note;
        }
        const entry = await directory.call<ListingEntry>("PATCH", listingPath(listing), body);
        onChanged({ ...report, listing: entry });
      } else {
        const body: { v: 1; state: "open" | "resolved"; note?: string } = {
          v: 1,
          state: action === "resolve" ? "resolved" : action === "reopen" ? "open" : report.state,
        };
        if (note !== "" || action === "note") {
          body.note = note;
        }
        const updated = await directory.call<DirectoryReport>(
          "PUT",
          `/reports/${segment(report.id)}`,
          body,
        );
        // The answer has the entry as the directory has it now; keep the old one otherwise.
        onChanged(
          updated.listing === undefined && listing !== undefined
            ? { ...updated, listing }
            : updated,
        );
      }
      setActing(null);
      clear();
    } catch (error) {
      fail(error);
    }
  };
  const details = report.report;
  return (
    <article class="entry" data-state={report.state}>
      <h3>{reasonLabel(details.reason)}</h3>
      <p class="meta">
        {D.received(report.from_server, formatTime(report.received_ts))} ·{" "}
        {D.reported(formatTime(details.created_ts))}
      </p>
      {listing === undefined ? (
        <p>{D.noListing}</p>
      ) : (
        <div class="listing">
          <ListingSummary entry={listing} />
        </div>
      )}
      {details.comment !== undefined && details.comment !== "" && (
        <p class="comment">{D.comment(details.comment)}</p>
      )}
      <EvidenceList evidence={details.evidence} />
      {report.note !== undefined && report.note !== "" && <p class="note">{D.note(report.note)}</p>}
      {acting === null ? (
        <p class="actions">
          {actions.map((action) => (
            <button key={action} type="button" onClick={() => setActing(action)}>
              {labels[action]}
            </button>
          ))}
        </p>
      ) : (
        <NoteForm
          label={labels[acting]}
          initial={acting === "note" ? (report.note ?? "") : ""}
          onSubmit={(note) => submit(acting, note)}
          onCancel={() => setActing(null)}
        />
      )}
    </article>
  );
}

function EvidenceList({ evidence }: { evidence: Evidence[] }) {
  if (evidence.length === 0) {
    return <p>{D.noEvidence}</p>;
  }
  return (
    <details class="evidence">
      <summary>{D.evidence(evidence.length)}</summary>
      <ol>
        {evidence.map((item, index) => (
          <li key={item.event_id ?? index}>
            <p class="meta">
              <strong>{EVIDENCE_LABELS[item.status]}</strong>
              {item.failure !== undefined && ` (${item.failure})`}
              {item.verified_by !== undefined && ` · ${D.evidenceBy(item.verified_by)}`}
              {item.sender !== undefined && ` · ${item.sender}`}
              {item.origin_server_ts !== undefined && ` · ${formatTime(item.origin_server_ts)}`}
            </p>
            {bodyOf(item) !== null && <blockquote>{bodyOf(item)}</blockquote>}
          </li>
        ))}
      </ol>
    </details>
  );
}

/** The text of a reported message, when its content has one. */
function bodyOf(item: Evidence): string | null {
  const body = item.content?.body;
  return typeof body === "string" ? body : null;
}

// ---- Refused servers and keywords ----------------------------------------------------

function StringListPage({
  directory,
  onSessionEnded,
  path,
  kind,
}: CallProps & { path: "/rejected_servers" | "/keywords"; kind: "server" | "keyword" }) {
  const [items, setItems] = useState<string[] | null>(null);
  const [draft, setDraft] = useState("");
  const [problem, setProblem] = useState<string | null>(null);
  const [saved, setSaved] = useState(false);
  const [round, setRound] = useState(0);
  const { failure, fail, clear } = useFailure(onSessionEnded);

  useEffect(() => {
    let cancelled = false;
    setItems(null);
    clear();
    directory.call<StringList>("GET", path).then(
      (list) => {
        if (!cancelled) {
          setItems(list.items);
        }
      },
      (error: unknown) => {
        if (!cancelled) {
          fail(error);
        }
      },
    );
    return () => {
      cancelled = true;
    };
  }, [directory, path, round]);

  const store = async (next: string[]) => {
    setSaved(false);
    try {
      const list = await directory.call<StringList>("PUT", path, { v: 1, items: next });
      setItems(list.items);
      setSaved(true);
      clear();
      return true;
    } catch (error) {
      fail(error);
      return false;
    }
  };

  const add = async (event: Event) => {
    event.preventDefault();
    const item = draft.trim();
    if (items === null) {
      return;
    }
    const valid =
      kind === "server"
        ? item.length <= MAX_ITEM && SERVER_NAME_RE.test(item)
        : item !== "" && [...item].length <= MAX_ITEM;
    if (!valid) {
      setProblem(kind === "server" ? D.badServer : D.badKeyword);
      return;
    }
    if (items.includes(item)) {
      setProblem(D.duplicate);
      return;
    }
    setProblem(null);
    if (await store([...items, item])) {
      setDraft("");
    }
  };

  return (
    <Fragment>
      <p class="hint">{D.listHint}</p>
      <Failure text={failure} />
      {items === null ? (
        failure === null && <p class="state">{D.loading}</p>
      ) : (
        <Fragment>
          <form class="add" onSubmit={add}>
            <input
              value={draft}
              maxLength={MAX_ITEM}
              placeholder={kind === "server" ? D.serverPlaceholder : D.keywordPlaceholder}
              aria-label={kind === "server" ? D.serverPlaceholder : D.keywordPlaceholder}
              onInput={(event) => setDraft((event.currentTarget as HTMLInputElement).value)}
            />{" "}
            <button type="submit">{D.add}</button>{" "}
            <button type="button" onClick={() => setRound(round + 1)}>
              {D.reload}
            </button>
          </form>
          {problem !== null && (
            <p class="notice" role="alert">
              {problem}
            </p>
          )}
          {saved && <p class="state">{D.saved}</p>}
          {items.length === 0 ? (
            <p>{D.empty}</p>
          ) : (
            <ul class="items">
              {items.map((item) => (
                <li key={item}>
                  <span>{item}</span>{" "}
                  <button type="button" onClick={() => store(items.filter((i) => i !== item))}>
                    {D.delete}
                  </button>
                </li>
              ))}
            </ul>
          )}
        </Fragment>
      )}
    </Fragment>
  );
}

// ---- Categories --------------------------------------------------------------------

function CategoriesPage({ directory, onSessionEnded }: CallProps) {
  const [current, setCurrent] = useState<Categories | null>(null);
  const [rows, setRows] = useState<Category[]>([]);
  const [problem, setProblem] = useState<string | null>(null);
  const [saved, setSaved] = useState(false);
  const { failure, fail, clear } = useFailure(onSessionEnded);

  useEffect(() => {
    let cancelled = false;
    directory.call<Categories>("GET", "/categories").then(
      (list) => {
        if (!cancelled) {
          setCurrent(list);
          setRows(list.categories.map(copyCategory));
        }
      },
      (error: unknown) => {
        if (!cancelled) {
          fail(error);
        }
      },
    );
    return () => {
      cancelled = true;
    };
  }, [directory]);

  const change = (index: number, field: "key" | "zh-Hans" | "en", value: string) => {
    setSaved(false);
    setRows(
      rows.map((row, i) => {
        if (i !== index) {
          return row;
        }
        return field === "key"
          ? { ...row, key: value }
          : { ...row, names: { ...row.names, [field]: value } };
      }),
    );
  };

  const save = async (event: Event) => {
    event.preventDefault();
    if (current === null) {
      return;
    }
    const categories = rows.map((row) => ({
      key: row.key.trim(),
      names: Object.fromEntries(
        Object.entries(row.names).map(([lang, name]) => [lang, name.trim()]),
      ),
    }));
    if (!validCategories(categories)) {
      setProblem(D.badCategory);
      return;
    }
    setProblem(null);
    try {
      const list = await directory.call<Categories>("PUT", "/categories", {
        v: 1,
        version: current.version,
        categories,
      });
      setCurrent(list);
      setRows(list.categories.map(copyCategory));
      setSaved(true);
      clear();
    } catch (error) {
      fail(error);
    }
  };

  if (current === null) {
    return (
      <Fragment>
        <Failure text={failure} />
        {failure === null && <p class="state">{D.loading}</p>}
      </Fragment>
    );
  }
  return (
    <form class="categories" onSubmit={save}>
      <p class="hint">{D.categoriesHint}</p>
      <p class="meta">{D.categoriesVersion(current.version)}</p>
      <Failure text={failure} />
      <table>
        <thead>
          <tr>
            <th>{D.categoryKey}</th>
            <th>{D.categoryZh}</th>
            <th>{D.categoryEn}</th>
            <th />
          </tr>
        </thead>
        <tbody>
          {rows.map((row, index) => (
            <tr key={index}>
              <Cell
                value={row.key}
                max={32}
                label={D.categoryKey}
                onInput={(v) => change(index, "key", v)}
              />
              <Cell
                value={row.names["zh-Hans"] ?? ""}
                max={MAX_NAME}
                label={D.categoryZh}
                onInput={(v) => change(index, "zh-Hans", v)}
              />
              <Cell
                value={row.names.en ?? ""}
                max={MAX_NAME}
                label={D.categoryEn}
                onInput={(v) => change(index, "en", v)}
              />
              <td>
                <button
                  type="button"
                  onClick={() => {
                    setSaved(false);
                    setRows(rows.filter((_, i) => i !== index));
                  }}
                >
                  {D.delete}
                </button>
              </td>
            </tr>
          ))}
        </tbody>
      </table>
      <p class="actions">
        <button
          type="button"
          onClick={() => {
            setSaved(false);
            setRows([...rows, { key: "", names: { "zh-Hans": "", en: "" } }]);
          }}
        >
          {D.add}
        </button>
        <button type="submit">{D.save}</button>
      </p>
      {problem !== null && (
        <p class="notice" role="alert">
          {problem}
        </p>
      )}
      {saved && <p class="state">{D.saved}</p>}
    </form>
  );
}

function Cell({
  value,
  max,
  label,
  onInput,
}: {
  value: string;
  max: number;
  label: string;
  onInput: (value: string) => void;
}) {
  return (
    <td>
      <input
        value={value}
        maxLength={max}
        aria-label={label}
        onInput={(event) => onInput((event.currentTarget as HTMLInputElement).value)}
      />
    </td>
  );
}

function copyCategory(category: Category): Category {
  return { key: category.key, names: { ...category.names } };
}

/** directory.yaml Categories, as the directory checks it: 1 to 200, unique keys, two names. */
export function validCategories(categories: Category[]): boolean {
  if (categories.length === 0 || categories.length > 200) {
    return false;
  }
  const keys = new Set(categories.map((c) => c.key));
  return (
    keys.size === categories.length &&
    categories.every(
      (c) =>
        CATEGORY_KEY_RE.test(c.key) &&
        ["zh-Hans", "en"].every((lang) => (c.names[lang] ?? "") !== "") &&
        Object.values(c.names).every((name) => name !== "" && [...name].length <= MAX_NAME),
    )
  );
}
