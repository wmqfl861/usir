// SPDX-License-Identifier: AGPL-3.0-only
// The directory's pages in the official server's backend (docs/adr/0007, point 6): the
// communities the directory knows, the review queue, the directory's reports, refused
// servers, keywords, categories and what operators did (directory-log.tsx). Each calls the
// directory's /admin/v1 through DirectoryApi (contracts/http/directory.yaml). Text from the
// directory (names, descriptions, notes, reported messages) is only ever rendered as text.
// The files in reported messages come from this server, which asks their own server when it
// has to.

import { Fragment } from "preact";
import { useEffect, useState } from "preact/hooks";
import { ListingAdvice } from "./advice.tsx";
import { type AdminApi, segment } from "./api.ts";
import {
  type Categories,
  type Category,
  type DirectoryApi,
  DirectoryError,
  type DirectoryReport,
  LISTING_STATUSES,
  type ListingEntry,
  type ListingStatus,
  type Page,
  type StringList,
} from "./directory.ts";
import { DirectoryLog } from "./directory-log.tsx";
import { EvidenceList } from "./evidence.tsx";
import { Foreign } from "./foreign.tsx";
import { blockedServerEntry, withoutPort } from "./governance.ts";
import type { Go } from "./places.ts";
import { isReason, type ReportReason } from "./reports.ts";
import type { DirectoryPath } from "./routes.ts";
import {
  DIRECTORY_TEXT as D,
  directoryNotice,
  formatTime,
  reasonLabel,
  STATUS_LABELS,
} from "./strings.ts";
import { ToldForm, ToldNote, type Written } from "./told.tsx";
import { Failure, NoteForm, ReasonFilter, useFailure as useNotice } from "./ui.tsx";

const MAX_ITEM = 255;
const MAX_NAME = 64;
const CATEGORY_KEY_RE = /^[a-z][a-z0-9_]{0,31}$/;

interface CallProps {
  directory: DirectoryApi;
  /** The backend session ended while a call was made: back to the login notice. */
  onSessionEnded: () => void;
}

/** For the pages that lead to others, and that others lead to. */
interface PlaceProps extends CallProps {
  /** The ID of a community or a report, the name of a server or a reason, to begin with. */
  about?: string | undefined;
  onNavigate: Go;
}

export interface DirectoryPageProps extends PlaceProps {
  page: DirectoryPath;
  /** This server's admin API, for the files in reported messages and for the log's names. */
  api: AdminApi;
}

export function DirectoryPage({ page, api, ...props }: DirectoryPageProps) {
  const { directory, onSessionEnded, about } = props;
  switch (page) {
    case "directory":
      return <Listings {...props} review={false} />;
    case "directory/review":
      return <Listings {...props} review={true} />;
    case "directory/reports":
      return <Reports {...props} api={api} />;
    case "directory/servers":
      return (
        <StringListPage
          directory={directory}
          onSessionEnded={onSessionEnded}
          path="/rejected_servers"
          kind="server"
          first={about}
        />
      );
    case "directory/keywords":
      return (
        <StringListPage
          directory={directory}
          onSessionEnded={onSessionEnded}
          path="/keywords"
          kind="keyword"
        />
      );
    case "directory/categories":
      return <CategoriesPage directory={directory} onSessionEnded={onSessionEnded} />;
    case "directory/log":
      return <DirectoryLog {...props} api={api} />;
  }
}

/** The notice of the last failed call to the directory. */
function useFailure(onSessionEnded: () => void) {
  return useNotice(onSessionEnded, directoryNotice);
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

function listingPath(entry: { server_name: string; space_id: string }): string {
  return `/listings/${segment(entry.server_name)}/${segment(entry.space_id)}`;
}

function Listings({
  directory,
  onSessionEnded,
  about,
  onNavigate,
  review,
}: PlaceProps & { review: boolean }) {
  const [status, setStatus] = useState<ListingStatus | "">("");
  const [draft, setDraft] = useState(about ?? "");
  /** What the list is limited to; empty for all. */
  const [find, setFind] = useState(about ?? "");
  const [items, setItems] = useState<ListingEntry[] | null>(null);
  const [next, setNext] = useState<string | null>(null);
  const [round, setRound] = useState(0);
  const { failure, fail, clear } = useFailure(onSessionEnded);

  const read = (cursor: string | null) => {
    const query = new URLSearchParams();
    if (!review && status !== "") {
      query.set("status", status);
    }
    if (!review && find !== "") {
      query.set("find", find);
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
  }, [directory, review, status, find, round]);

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
        <form
          class="add"
          onSubmit={(event) => {
            event.preventDefault();
            setFind(draft.trim());
            setRound(round + 1);
          }}
        >
          <label>
            {D.findLabel}{" "}
            <input
              value={draft}
              maxLength={MAX_ITEM}
              autocomplete="off"
              spellcheck={false}
              onInput={(event) => setDraft(event.currentTarget.value)}
            />
          </label>{" "}
          <button type="submit">{D.find}</button>
        </form>
      )}
      {find !== "" && (
        <p class="filters">
          <span>{D.onlyFound(find)}</span>
          <button
            type="button"
            onClick={() => {
              setDraft("");
              setFind("");
            }}
          >
            {D.showAll}
          </button>
        </p>
      )}
      <p class="filters">
        {!review && (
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
          </label>
        )}{" "}
        <button type="button" onClick={() => setRound(round + 1)}>
          {D.reload}
        </button>
      </p>
      <Failure text={failure} />
      <EntryList
        items={items}
        none={failure !== null ? null : find === "" ? D.empty : D.noMatch}
        directory={directory}
        fail={fail}
        clear={clear}
        onChanged={replace}
        // Back from elsewhere, the review queue shows all of it again, as it is short.
        onGo={(to, what, entry) => onNavigate(to, what, review ? undefined : entry.space_id)}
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
  /** What to say when there are none; null when nobody knows, as they could not be read. */
  none: string | null;
  directory: DirectoryApi;
  fail: (error: unknown) => void;
  clear: () => void;
  onChanged: (entry: ListingEntry) => void;
  /** Opens the page ``to`` about ``what``, which belongs to the entry. */
  onGo: (to: DirectoryPath, what: string, entry: ListingEntry) => void;
}

function EntryList({ items, none, ...rest }: EntryListProps) {
  if (items === null) {
    return <p class="state">{D.loading}</p>;
  }
  if (items.length === 0) {
    return none === null ? null : <p>{none}</p>;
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
  onGo,
}: Omit<EntryListProps, "items" | "none"> & { entry: ListingEntry }) {
  const [acting, setActing] = useState<Action | null>(null);
  const labelOf = (action: Action) =>
    action === "note" && entry.status === "removed" ? D.editRemoval : ACTION_LABELS[action];
  /** What is off, or goes off now: its owner may be told why. */
  const removing = acting === "remove" || (acting === "note" && entry.status === "removed");
  const submit = async (action: Action, note: string) => {
    const body: { v: 1; listed: true; note?: string } = { v: 1, listed: true };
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
              {labelOf(action)}
            </button>
          ))}
          <CommunityLinks
            entry={entry}
            history={D.history}
            onGo={(to, what) => onGo(to, what, entry)}
          />
        </p>
      ) : removing ? (
        <RemovalForm
          entry={entry}
          label={labelOf(acting)}
          directory={directory}
          onDone={(changed) => {
            onChanged(changed);
            setActing(null);
            clear();
          }}
          fail={fail}
          onCancel={() => setActing(null)}
        />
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

/** Takes a community off, or changes what is written about one that is off already: what its
 * owner is told about why, and the note. */
function RemovalForm({
  entry,
  label,
  directory,
  onDone,
  fail,
  onCancel,
}: {
  entry: ListingEntry;
  label: string;
  directory: DirectoryApi;
  onDone: (entry: ListingEntry) => void;
  fail: (error: unknown) => void;
  onCancel: () => void;
}) {
  const isOff = entry.status === "removed";
  const submit = async (written: Written) => {
    // What is left out stays as it is, so what was written before and is empty now is sent.
    const body = { listed: false, ...(isOff && { note: "", told: {} }), ...written };
    try {
      onDone(await directory.call<ListingEntry>("PATCH", listingPath(entry), body));
    } catch (error) {
      fail(error);
    }
  };
  return (
    <ToldForm
      about="listing"
      label={label}
      written={isOff ? entry : {}}
      onSubmit={submit}
      onCancel={onCancel}
    />
  );
}

/** The pages that have more of a community: the list of refused servers, to put its server
 * there, and what operators did with it before (directory.yaml, DirectoryAction). */
function CommunityLinks({
  entry: { server_name, space_id, status },
  history,
  onGo,
}: {
  entry: ListingEntry;
  /** What the button for the latter says. */
  history: string;
  onGo: (to: DirectoryPath, what: string) => void;
}) {
  const server = withoutPort(server_name);
  return (
    <Fragment>
      {status !== "rejected_server" && (
        <button type="button" onClick={() => onGo("directory/servers", server)}>
          {D.refuse(server)}
        </button>
      )}
      <button type="button" onClick={() => onGo("directory/log", `${server_name} ${space_id}`)}>
        {history}
      </button>
    </Fragment>
  );
}

function ListingSummary({ entry }: { entry: ListingEntry }) {
  const card = entry.card;
  return (
    <Fragment>
      <h3>{card === undefined ? entry.space_id : <Foreign text={card.name} />}</h3>
      <p class="ids">
        <span>{entry.server_name}</span> <code>{entry.space_id}</code>
      </p>
      {card?.description !== undefined && (
        <p class="description">
          <Foreign text={card.description} />
        </p>
      )}
      {card !== undefined && (
        <p class="meta">
          {card.category} ·{" "}
          {card.tags.map((tag, index) => (
            <Fragment key={tag}>
              {index > 0 && D.listGap}
              <Foreign text={tag} />
            </Fragment>
          ))}{" "}
          · {card.lang} · {D.members(card.member_count)}
        </p>
      )}
      <p class="meta">
        <strong>{STATUS_LABELS[entry.status]}</strong> {D.since(formatTime(entry.status_ts))} ·{" "}
        {D.submitted(formatTime(entry.submitted_ts))}
      </p>
      {entry.review_reason !== undefined && <p>{D.reviewReason(entry.review_reason)}</p>}
      {entry.last_error !== undefined && <p>{D.lastError(entry.last_error)}</p>}
      {entry.approved === true && <p>{D.approved}</p>}
      {entry.status === "removed" && <ToldNote about="listing" told={entry.told ?? {}} />}
      {entry.told !== undefined && (
        <p class="hint">
          {entry.heard_ts === undefined ? D.notHeard : D.heard(formatTime(entry.heard_ts))}
        </p>
      )}
      {entry.note !== undefined && entry.note !== "" && <p class="note">{D.note(entry.note)}</p>}
    </Fragment>
  );
}

// ---- The directory's reports ---------------------------------------------------------

function Reports({
  directory,
  api,
  onSessionEnded,
  about,
  onNavigate,
}: PlaceProps & { api: AdminApi }) {
  const [state, setState] = useState<"open" | "resolved">("open");
  const [reason, setReason] = useState<ReportReason | "">(isReason(about) ? about : "");
  /** The only report to show, which another page led to. */
  const [only, setOnly] = useState<string | undefined>(isReason(about) ? undefined : about);
  const [items, setItems] = useState<DirectoryReport[] | null>(null);
  const [next, setNext] = useState<string | null>(null);
  const [round, setRound] = useState(0);
  const { failure, fail, clear } = useFailure(onSessionEnded);

  const read = async (cursor: string | null): Promise<Page<DirectoryReport>> => {
    if (only !== undefined) {
      try {
        const report = await directory.call<DirectoryReport>("GET", `/reports/${segment(only)}`);
        return { v: 1, items: [report] };
      } catch (error) {
        // Not a failure: it was resolved some time ago.
        if (error instanceof DirectoryError && error.status === 404 && !error.noDirectory) {
          return { v: 1, items: [] };
        }
        throw error;
      }
    }
    const query = new URLSearchParams({ state });
    if (reason !== "") {
      query.set("reason", reason);
    }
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
  }, [directory, state, reason, only, round]);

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
        {only !== undefined ? (
          <Fragment>
            <span>{D.onlyReport(only)}</span>
            <button type="button" onClick={() => setOnly(undefined)}>
              {D.showAll}
            </button>
          </Fragment>
        ) : (
          <Fragment>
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
            </label>{" "}
            <ReasonFilter value={reason} onChange={setReason} />
          </Fragment>
        )}{" "}
        <button type="button" onClick={() => setRound(round + 1)}>
          {D.reload}
        </button>
      </p>
      <Failure text={failure} />
      {items === null ? (
        <p class="state">{D.loading}</p>
      ) : items.length === 0 ? (
        failure === null && <p>{only === undefined ? D.empty : D.reportGone}</p>
      ) : (
        <ul class="entries">
          {items.map((report) => (
            <li key={report.id}>
              <ReportEntry
                report={report}
                directory={directory}
                api={api}
                onSessionEnded={onSessionEnded}
                fail={fail}
                clear={clear}
                onChanged={replace}
                onGo={(to, what) => onNavigate(to, what, report.id)}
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
  api,
  onSessionEnded,
  fail,
  clear,
  onChanged,
  onGo,
}: {
  report: DirectoryReport;
  directory: DirectoryApi;
  api: AdminApi;
  onSessionEnded: () => void;
  fail: (error: unknown) => void;
  clear: () => void;
  onChanged: (report: DirectoryReport) => void;
  onGo: (to: DirectoryPath, what: string) => void;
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
  const done = (changed: DirectoryReport) => {
    onChanged(changed);
    setActing(null);
    clear();
  };
  const submit = async (action: Exclude<ReportAction, "remove">, note: string) => {
    const body: { v: 1; state: "open" | "resolved"; note?: string } = {
      v: 1,
      state: action === "resolve" ? "resolved" : action === "reopen" ? "open" : report.state,
    };
    if (note !== "" || action === "note") {
      body.note = note;
    }
    try {
      const path = `/reports/${segment(report.id)}`;
      const updated = await directory.call<DirectoryReport>("PUT", path, body);
      // The answer has the entry as the directory has it now; keep the old one otherwise.
      done(
        updated.listing === undefined && listing !== undefined ? { ...updated, listing } : updated,
      );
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
        <blockquote>
          {D.comment}
          <Foreign text={details.comment} />
        </blockquote>
      )}
      {report.state === "open" && <ListingAdvice reason={details.reason} />}
      <EvidenceList
        evidence={details.evidence}
        api={api}
        onSessionEnded={onSessionEnded}
        reportId={null}
        from={report.from_server}
      />
      {report.note !== undefined && report.note !== "" && <p class="note">{D.note(report.note)}</p>}
      {acting === null ? (
        <p class="actions">
          {actions.map((action) => (
            <button key={action} type="button" onClick={() => setActing(action)}>
              {labels[action]}
            </button>
          ))}
          {listing !== undefined && (
            <CommunityLinks entry={listing} history={D.communityHistory} onGo={onGo} />
          )}
          {(report.state === "resolved" || report.note !== undefined) && (
            <button type="button" onClick={() => onGo("directory/log", report.id)}>
              {D.reportHistory}
            </button>
          )}
        </p>
      ) : acting === "remove" ? (
        listing !== undefined && (
          <RemovalForm
            entry={listing}
            label={D.removeCommunity}
            directory={directory}
            onDone={(entry) => done({ ...report, listing: entry })}
            fail={fail}
            onCancel={() => setActing(null)}
          />
        )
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

/** In place of what is being read, or could not be. */
function NotRead({ failure, again }: { failure: string | null; again: () => void }) {
  return failure === null ? (
    <p class="state">{D.loading}</p>
  ) : (
    <button type="button" onClick={again}>
      {D.reload}
    </button>
  );
}

// ---- Refused servers and keywords ----------------------------------------------------

function StringListPage({
  directory,
  onSessionEnded,
  path,
  kind,
  first = "",
}: CallProps & {
  path: "/rejected_servers" | "/keywords";
  kind: "server" | "keyword";
  /** What stands in the form to begin with. */
  first?: string | undefined;
}) {
  const [items, setItems] = useState<string[] | null>(null);
  const [draft, setDraft] = useState(first);
  /** What an entry has to be, and the line that is none if there are others. */
  const [problem, setProblem] = useState<{ text: string; line?: string } | null>(null);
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
    if (items === null) {
      return;
    }
    const read = kind === "server" ? blockedServerEntry : asKeyword;
    const lines = draft.split("\n").filter((line) => line.trim() !== "");
    const wrong = lines.find((line) => read(line) === null);
    if (lines.length === 0 || wrong !== undefined) {
      const text = kind === "server" ? D.badServer : D.badKeyword;
      setProblem(wrong !== undefined && lines.length > 1 ? { text, line: wrong } : { text });
      return;
    }
    const next = [...new Set([...items, ...lines.flatMap((line) => read(line) ?? [])])];
    if (next.length === items.length) {
      setProblem({ text: D.duplicate });
      return;
    }
    setProblem(null);
    if (await store(next)) {
      setDraft("");
    }
  };

  return (
    <Fragment>
      <p class="hint">{kind === "server" ? D.serverHint : D.keywordHint}</p>
      <p class="hint">{D.listHint}</p>
      <Failure text={failure} />
      {items === null ? (
        <NotRead failure={failure} again={() => setRound(round + 1)} />
      ) : (
        <Fragment>
          <form class="add" onSubmit={add}>
            <textarea
              value={draft}
              rows={3}
              spellcheck={false}
              placeholder={kind === "server" ? D.serverPlaceholder : D.keywordPlaceholder}
              aria-label={kind === "server" ? D.serverPlaceholder : D.keywordPlaceholder}
              onInput={(event) => setDraft((event.currentTarget as HTMLTextAreaElement).value)}
            />{" "}
            <button type="submit">{D.add}</button>{" "}
            <button type="button" onClick={() => setRound(round + 1)}>
              {D.reload}
            </button>
          </form>
          {problem !== null && (
            <p class="notice" role="alert">
              {problem.line !== undefined && (
                <Fragment>
                  {D.badLine} <Foreign text={problem.line.trim()} most={60} />
                  <br />
                </Fragment>
              )}
              {problem.text}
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
  const [round, setRound] = useState(0);
  const { failure, fail, clear } = useFailure(onSessionEnded);

  useEffect(() => {
    let cancelled = false;
    clear();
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
  }, [directory, round]);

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
        <NotRead failure={failure} again={() => setRound(round + 1)} />
      </Fragment>
    );
  }
  return (
    <form class="categories" onSubmit={save}>
      <p class="hint">{D.categoriesHint}</p>
      <p class="meta">{D.categoriesVersion(current.version)}</p>
      <Failure text={failure} />
      <div class="table">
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
      </div>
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

/** A typed keyword without the spaces around it, or null when it is none. */
function asKeyword(value: string): string | null {
  const word = value.trim();
  return word !== "" && [...word].length <= MAX_ITEM ? word : null;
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
