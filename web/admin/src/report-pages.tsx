// SPDX-License-Identifier: AGPL-3.0-only
// The reports page: the reports of this server's users and those other servers handed
// over (admin-governance.yaml). Details and resolutions come from the module; the
// content of the evidence only on the operator's explicit request, which the module
// records, and it stays in this component's state until the entry is closed; so do the
// pictures and files in it, each on a request of its own (evidence.tsx). What reporters,
// senders and operators wrote is only ever rendered as text. Messages in a community of this
// server can be deleted from here (message-deletion.tsx).
// Whoever reported something gets its number from the app, the only trace that they have
// of it, and asks the operator with it: so a report can be looked up by its number.
// A report on a community says which one it is, how often what was reported was reported
// before (subject.tsx), what is usually done about such a thing (advice.tsx), and leads to the
// pages where something can be done about it.

import { useEffect, useState } from "preact/hooks";
import { ReportAdvice } from "./advice.tsx";
import { type AdminApi, segment } from "./api.ts";
import { type EvidenceItem, EvidenceList } from "./evidence.tsx";
import { Foreign } from "./foreign.tsx";
import type { KnownCommunityAnswer } from "./governance.ts";
import { MessageDeletion } from "./message-deletion.tsx";
import type { Go } from "./places.ts";
import {
  type EvidenceAnswer,
  type HandedOver,
  type Involved,
  involved,
  isReason,
  REPORT_OUTCOMES,
  type Report,
  type ReportAnswer,
  type ReportOrigin,
  type ReportOutcome,
  type ReportPage,
  type ReportReason,
  type ReportState,
  type ReportSummary,
  validReportId,
} from "./reports.ts";
import {
  adminNotice,
  COMMON_TEXT as C,
  formatTime,
  HANDED_OVER_KINDS,
  HANDED_OVER_STATES,
  ORIGIN_LABELS,
  OUTCOME_LABELS,
  REPORT_TEXT as R,
  reasonLabel,
  reportLookupNotice,
  SUBJECT_TEXT as S,
} from "./strings.ts";
import { Before, CommunityFacts, CommunityName } from "./subject.tsx";
import { Failure, GuideLink, NoteForm, ReasonFilter, useFailure, useRead } from "./ui.tsx";

interface ReportProps {
  api: AdminApi;
  onNavigate: Go;
  /** The backend session ended while a call was made: back to the login notice. */
  onSessionEnded: () => void;
}

export interface ReportsPageProps extends ReportProps {
  /**
   * The number of a report to open, an account or a community: only reports about it, or a
   * reason: the open reports made for it.
   */
  about?: string | undefined;
}

interface Filters {
  state: ReportState | "";
  origin: ReportOrigin | "";
  reason: ReportReason | "";
  about: string | null;
}

const OPEN_ONES: Filters = { state: "open", origin: "", reason: "", about: null };

function filtersFor(about: string | undefined): Filters {
  if (about === undefined || validReportId(about)) {
    return OPEN_ONES;
  }
  return isReason(about) ? { ...OPEN_ONES, reason: about } : { ...OPEN_ONES, state: "", about };
}

export function ReportsPage({ about, ...props }: ReportsPageProps) {
  const { api, onSessionEnded } = props;
  const number = about !== undefined && validReportId(about) ? about : null;
  const [filters, setFilters] = useState<Filters>(filtersFor(about));
  const [found, setFound] = useState<Report | null>(null);
  /** Until the report that the page was opened for is there. */
  const [opening, setOpening] = useState(number !== null);
  return (
    <>
      <p class="hint">
        {R.guide}
        {C.sentenceGap}
        <GuideLink section="reports" />
      </p>
      <ReportLookup
        first={number}
        api={api}
        onSessionEnded={onSessionEnded}
        onFound={setFound}
        onTried={() => setOpening(false)}
      />
      {opening && <p class="state">{C.loading}</p>}
      {!opening && found === null && (
        <ReportList {...props} filters={filters} onFilters={setFilters} />
      )}
      {found !== null && (
        <section class="found">
          <ReportEntry
            key={found.report_id}
            summary={found}
            opened={found}
            {...props}
            onChanged={setFound}
          />
          <p class="actions">
            <button type="button" onClick={() => setFound(null)}>
              {R.backToList}
            </button>
          </p>
        </section>
      )}
    </>
  );
}

function ReportLookup({
  first,
  api,
  onSessionEnded,
  onFound,
  onTried,
}: {
  /** The number to begin with, if there is one; ``onTried`` once it was looked up. */
  first: string | null;
  onTried: () => void;
  api: AdminApi;
  onSessionEnded: () => void;
  /** The report with the number, or null while there is none. */
  onFound: (report: Report | null) => void;
}) {
  const [draft, setDraft] = useState(first ?? "");
  const [problem, setProblem] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const { failure, fail, clear } = useFailure(onSessionEnded, reportLookupNotice);

  const find = async () => {
    const id = draft.trim();
    clear();
    onFound(null);
    if (!validReportId(id)) {
      setProblem(R.badId);
      return;
    }
    setProblem(null);
    setBusy(true);
    try {
      onFound((await api.call<ReportAnswer>("GET", `/reports/${segment(id)}`)).report);
    } catch (error) {
      fail(error);
    } finally {
      setBusy(false);
    }
  };

  useEffect(() => {
    if (first !== null) {
      void find().finally(onTried);
    }
  }, []);

  return (
    <section>
      <h3>{R.lookup}</h3>
      <form
        class="add"
        onSubmit={(event) => {
          event.preventDefault();
          void find();
        }}
      >
        <label>
          {R.idLabel}{" "}
          <input
            value={draft}
            placeholder={R.idPlaceholder}
            autocomplete="off"
            spellcheck={false}
            onInput={(event) => setDraft((event.currentTarget as HTMLInputElement).value)}
          />
        </label>{" "}
        <button type="submit" disabled={busy}>
          {R.find}
        </button>
      </form>
      <Failure text={problem ?? failure} />
    </section>
  );
}

function ReportList({
  filters,
  onFilters,
  ...props
}: ReportProps & { filters: Filters; onFilters: (filters: Filters) => void }) {
  const { api, onSessionEnded } = props;
  const { state, origin, reason, about } = filters;
  const [items, setItems] = useState<ReportSummary[] | null>(null);
  const [cursor, setCursor] = useState<string | null>(null);
  const [round, setRound] = useState(0);
  const { failure, fail, clear } = useFailure(onSessionEnded, adminNotice);

  const read = (from: string | null) => {
    const query = new URLSearchParams();
    if (state !== "") {
      query.set("state", state);
    }
    if (origin !== "") {
      query.set("origin", origin);
    }
    if (reason !== "") {
      query.set("reason", reason);
    }
    if (about !== null) {
      query.set("about", about);
    }
    if (from !== null) {
      query.set("cursor", from);
    }
    const search = query.toString();
    return api.call<ReportPage>("GET", search === "" ? "/reports" : `/reports?${search}`);
  };

  useEffect(() => {
    let cancelled = false;
    setItems(null);
    clear();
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
          fail(error);
        }
      },
    );
    return () => {
      cancelled = true;
    };
  }, [api, state, origin, reason, about, round]);

  const more = async () => {
    if (cursor === null) {
      return;
    }
    try {
      const page = await read(cursor);
      setItems((current) => [...(current ?? []), ...page.items]);
      setCursor(page.next_cursor ?? null);
    } catch (error) {
      fail(error);
    }
  };

  const changed = (report: Report) =>
    setItems((current) =>
      (current ?? []).map((item) => (item.report_id === report.report_id ? report : item)),
    );

  return (
    <>
      {about !== null && (
        <p class="filters">
          <span>{R.onlyAbout(about)}</span>
          <button type="button" onClick={() => onFilters(OPEN_ONES)}>
            {C.showAll}
          </button>
        </p>
      )}
      <p class="filters">
        <label>
          {C.state}{" "}
          <select
            value={state}
            onChange={(event) =>
              onFilters({ ...filters, state: event.currentTarget.value as ReportState | "" })
            }
          >
            <option value="open">{C.open}</option>
            <option value="resolved">{C.resolved}</option>
            <option value="">{C.all}</option>
          </select>
        </label>{" "}
        <label>
          {R.origin}{" "}
          <select
            value={origin}
            onChange={(event) =>
              onFilters({ ...filters, origin: event.currentTarget.value as ReportOrigin | "" })
            }
          >
            <option value="">{C.all}</option>
            <option value="local">{ORIGIN_LABELS.local}</option>
            <option value="inbound">{ORIGIN_LABELS.inbound}</option>
          </select>
        </label>{" "}
        <ReasonFilter
          value={reason}
          onChange={(chosen) => onFilters({ ...filters, reason: chosen })}
        />{" "}
        <button type="button" onClick={() => setRound(round + 1)}>
          {C.reload}
        </button>
      </p>
      <Failure text={failure} />
      {items === null && <p class="state">{C.loading}</p>}
      {items !== null && items.length === 0 && failure === null && <p>{C.empty}</p>}
      {items !== null && items.length > 0 && (
        <ul class="entries">
          {items.map((item) => (
            <li key={item.report_id}>
              <ReportEntry summary={item} {...props} onChanged={changed} />
            </li>
          ))}
        </ul>
      )}
      {cursor !== null && (
        <button type="button" onClick={more}>
          {C.more}
        </button>
      )}
    </>
  );
}

function ReportEntry({
  summary,
  opened = null,
  onChanged,
  ...props
}: ReportProps & {
  summary: ReportSummary;
  /** Its details, to begin with these open. */
  opened?: Report | null;
  onChanged: (report: Report) => void;
}) {
  const { api, onSessionEnded } = props;
  const [report, setReport] = useState<Report | null>(opened);
  const [open, setOpen] = useState(opened !== null);
  const { failure, fail, clear } = useFailure(onSessionEnded, adminNotice);
  const path = `/reports/${segment(summary.report_id)}`;

  const show = async () => {
    setOpen(true);
    clear();
    try {
      const answer = await api.call<ReportAnswer>("GET", path);
      setReport(answer.report);
    } catch (error) {
      fail(error);
    }
  };

  const hide = () => {
    setOpen(false);
    setReport(null);
    clear();
  };

  const update = (next: Report) => {
    setReport(next);
    onChanged(next);
  };

  return (
    <article class="entry">
      <ReportHeading summary={summary} />
      <p class="actions">
        {open ? (
          <button type="button" onClick={hide}>
            {R.hideDetails}
          </button>
        ) : (
          <button type="button" onClick={show}>
            {R.details}
          </button>
        )}
      </p>
      <Failure text={failure} />
      {open && report === null && failure === null && <p class="state">{C.loading}</p>}
      {open && report !== null && (
        <ReportDetails
          report={report}
          path={path}
          {...props}
          fail={fail}
          clear={clear}
          onChanged={update}
        />
      )}
    </article>
  );
}

function ReportHeading({ summary }: { summary: ReportSummary }) {
  const { target } = summary;
  const here = summary.verified_here_count ?? 0;
  const said = (summary.verified_count ?? 0) - here;
  return (
    <>
      <h3>
        {target.kind === "community" ? R.community : R.dm} · {reasonLabel(summary.reason)}
      </h3>
      <p class="meta">
        {summary.origin === "local"
          ? `${R.received(formatTime(summary.received_ts))} · ${ORIGIN_LABELS.local}`
          : `${R.receivedFrom(formatTime(summary.received_ts), summary.from_server)} · ${ORIGIN_LABELS.inbound}`}
        {" · "}
        {summary.state === "open" ? C.open : C.resolved}
        {" · "}
        {summary.evidence_count === 0 ? R.noEvidence : R.counts(summary.evidence_count, here)}
        {said > 0 && R.countsSaid(said, summary.from_server)}
        {summary.listed === true &&
          ` · ${summary.origin === "local" ? R.listed : R.listedSaid(summary.from_server)}`}
      </p>
      {target.kind === "community" ? (
        <p class="ids">
          {target.community.space_id} · {R.communityOn(target.community.server_name)}
        </p>
      ) : (
        <p class="ids">
          {R.reportedUser(target.user_id)}
          {target.room_id !== undefined && ` · ${target.room_id}`}
        </p>
      )}
    </>
  );
}

function ReportDetails({
  report,
  path,
  api,
  onNavigate,
  onSessionEnded,
  fail,
  clear,
  onChanged,
}: ReportProps & {
  report: Report;
  path: string;
  fail: (error: unknown) => void;
  clear: () => void;
  onChanged: (report: Report) => void;
}) {
  const deleted = new Set(report.deleted_messages?.map(({ event_id }) => event_id));
  const [asking, setAsking] = useState(false);
  const [shown, setShown] = useState<EvidenceItem[] | null>(null);
  const [resolving, setResolving] = useState(false);
  const outcomeSoFar =
    report.resolution?.outcome ?? (deleted.size > 0 ? "action_taken" : "no_action");
  const [outcome, setOutcome] = useState<ReportOutcome>(outcomeSoFar);

  const readAgain = async () => {
    try {
      onChanged((await api.call<ReportAnswer>("GET", path)).report);
    } catch (error) {
      fail(error);
    }
  };

  const showContent = async () => {
    clear();
    try {
      const answer = await api.call<EvidenceAnswer>("POST", `${path}/decrypt`, { v: 1 });
      setShown(answer.evidence);
      setAsking(false);
    } catch (error) {
      fail(error);
      return;
    }
    // The module recorded the view: read the time it keeps.
    await readAgain();
  };

  const resolve = async (note: string) => {
    clear();
    const body: { v: 1; outcome: ReportOutcome; note?: string } = { v: 1, outcome };
    if (note !== "") {
      body.note = note;
    }
    try {
      onChanged((await api.call<ReportAnswer>("PUT", `${path}/resolution`, body)).report);
      setResolving(false);
    } catch (error) {
      fail(error);
    }
  };

  const reopen = async () => {
    clear();
    try {
      onChanged((await api.call<ReportAnswer>("DELETE", `${path}/resolution`)).report);
    } catch (error) {
      fail(error);
    }
  };

  const hasContent = shown?.some((item) => item.content !== undefined) ?? false;

  const { target } = report;
  const space = target.kind === "community" ? target.community.space_id : null;
  const read = useRead<KnownCommunityAnswer>(
    api,
    space === null ? null : `/communities/${segment(space)}`,
    onSessionEnded,
  );
  const community = read !== null && "value" in read ? read.value.community : null;
  return (
    <div class="details">
      {community !== null && (
        <>
          <p>
            <strong>
              <CommunityName community={community} />
            </strong>
          </p>
          <CommunityFacts community={community} />
        </>
      )}
      {read !== null && "failed" in read && read.missing && <p>{S.unknown}</p>}
      <Before
        subject={target.kind === "community" ? target.community.space_id : target.user_id}
        here={report.report_id}
        reportOnIt
        api={api}
        onNavigate={onNavigate}
        onSessionEnded={onSessionEnded}
      />
      <p class="ids">{R.id(report.report_id)}</p>
      {report.origin === "local" && (
        <p>{report.reporter === undefined ? R.reporterGone : R.reporter(report.reporter)}</p>
      )}
      {report.target.kind === "dm" && report.target.room_id === undefined && <p>{R.roomGone}</p>}
      {report.source_report_id !== undefined && (
        <p class="ids">{R.sourceId(report.source_report_id)}</p>
      )}
      {report.comment !== undefined && (
        <blockquote>
          {C.comment}
          <Foreign text={report.comment} />
        </blockquote>
      )}
      {report.handed_over !== undefined && <HandedOverList items={report.handed_over} />}
      {report.state === "open" && <ReportAdvice report={report} />}
      <EvidenceList
        evidence={shown ?? report.evidence}
        open={shown !== null}
        api={api}
        onSessionEnded={onSessionEnded}
        reportId={report.report_id}
        from={report.origin === "local" ? null : report.from_server}
        deleted={deleted}
      />
      {report.evidence_viewed_ts !== undefined && (
        <p class="meta">{R.viewed(formatTime(report.evidence_viewed_ts))}</p>
      )}
      {shown !== null && !hasContent && <p>{R.noContent}</p>}
      {shown === null && report.evidence.length > 0 && !asking && (
        <p class="actions">
          <button type="button" onClick={() => setAsking(true)}>
            {R.showContent}
          </button>
        </p>
      )}
      {asking && (
        <div class="confirm">
          <p>{R.contentHint}</p>
          <p class="actions">
            <button type="button" onClick={showContent}>
              {R.showNow}
            </button>
            <button type="button" onClick={() => setAsking(false)}>
              {C.cancel}
            </button>
          </p>
        </div>
      )}
      <MessageDeletion
        report={report}
        shown={shown}
        api={api}
        onSessionEnded={onSessionEnded}
        onDeleted={readAgain}
      />
      <GoTo report={report} owner={community?.owner} onNavigate={onNavigate} />
      {report.resolution !== undefined && (
        <p class="resolution">
          <strong>{OUTCOME_LABELS[report.resolution.outcome]}</strong>
          {` · ${R.resolvedAt(formatTime(report.resolution.ts))}`}
          {report.resolution.note !== undefined && ` · ${C.note(report.resolution.note)}`}
        </p>
      )}
      {resolving ? (
        <NoteForm
          label={C.confirm}
          initial={report.resolution?.note ?? ""}
          onSubmit={resolve}
          onCancel={() => setResolving(false)}
        >
          <fieldset>
            <legend>{R.outcome}</legend>
            {REPORT_OUTCOMES.map((value) => (
              <label key={value}>
                <input
                  type="radio"
                  name={`outcome-${report.report_id}`}
                  value={value}
                  checked={outcome === value}
                  onChange={() => setOutcome(value)}
                />{" "}
                {OUTCOME_LABELS[value]}
              </label>
            ))}
          </fieldset>
          <p class="hint">{report.reporter === undefined ? R.resolveHintUntold : R.resolveHint}</p>
        </NoteForm>
      ) : (
        <p class="actions">
          <button
            type="button"
            onClick={() => {
              setOutcome(outcomeSoFar);
              setResolving(true);
            }}
          >
            {report.state === "open" ? C.resolve : R.changeResolution}
          </button>
          {report.state === "resolved" && (
            <button type="button" onClick={reopen}>
              {C.reopen}
            </button>
          )}
        </p>
      )}
    </div>
  );
}

/** The pages where something can be done about what was reported, before it is resolved. */
function GoTo({
  report,
  owner,
  onNavigate,
}: {
  report: Report;
  owner: string | undefined;
  onNavigate: Go;
}) {
  const { target, report_id } = report;
  const { accounts, servers } = involved(report, owner);
  return (
    <p class="actions">
      <span>{R.goTo}</span>
      {target.kind === "community" && (
        <button
          type="button"
          onClick={() => onNavigate("communities", target.community.space_id, report_id)}
        >
          {R.goToCommunity}
        </button>
      )}
      {accounts.map((account) => (
        <button
          key={account.userId}
          type="button"
          onClick={() => onNavigate("accounts", account.userId, report_id)}
        >
          {R.goToAccount(account.userId)}
          {C.aside(partOf(account))}
        </button>
      ))}
      {servers.map((server) => (
        <button key={server} type="button" onClick={() => onNavigate("servers", server, report_id)}>
          {R.goToServer(server)}
        </button>
      ))}
    </p>
  );
}

function partOf({ reported, owner, sent }: Involved): string {
  return [reported && R.isReported, owner && R.isOwner, sent > 0 && R.hasSent(sent)]
    .filter((part) => part !== false)
    .join(C.listGap);
}

function HandedOverList({ items }: { items: HandedOver[] }) {
  if (items.length === 0) {
    return <p>{R.notHandedOver}</p>;
  }
  return (
    <div>
      <p>{R.handedOver}</p>
      <ul>
        {items.map((item) => (
          <li key={`${item.kind} ${item.server_name}`}>
            {HANDED_OVER_KINDS[item.kind]} {item.server_name} · {HANDED_OVER_STATES[item.state]}
          </li>
        ))}
      </ul>
    </div>
  );
}
