// SPDX-License-Identifier: AGPL-3.0-only
// The reports page: the reports of this server's users and those other servers handed
// over (admin-governance.yaml). Details and resolutions come from the module; the
// content of the evidence only on the operator's explicit request, which the module
// records, and it stays in this component's state until the entry is closed; so do the
// pictures and files in it, each on a request of its own (evidence.tsx). What reporters,
// senders and operators wrote is only ever rendered as text.
// Whoever reported something gets its number from the app, the only trace that they have
// of it, and asks the operator with it: so a report can be looked up by its number.

import { useEffect, useState } from "preact/hooks";
import { type AdminApi, segment } from "./api.ts";
import { type EvidenceItem, EvidenceList } from "./evidence.tsx";
import {
  type EvidenceAnswer,
  type HandedOver,
  REPORT_OUTCOMES,
  type Report,
  type ReportAnswer,
  type ReportOrigin,
  type ReportOutcome,
  type ReportPage,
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
} from "./strings.ts";
import { Failure, GuideLink, NoteForm, useFailure } from "./ui.tsx";

export interface ReportsPageProps {
  api: AdminApi;
  /** The backend session ended while a call was made: back to the login notice. */
  onSessionEnded: () => void;
}

interface Filters {
  state: ReportState;
  origin: ReportOrigin | "";
}

export function ReportsPage({ api, onSessionEnded }: ReportsPageProps) {
  const [filters, setFilters] = useState<Filters>({ state: "open", origin: "" });
  const [found, setFound] = useState<Report | null>(null);
  return (
    <>
      <p class="hint">
        {R.guide}
        {C.sentenceGap}
        <GuideLink section="reports" />
      </p>
      <ReportLookup api={api} onSessionEnded={onSessionEnded} onFound={setFound} />
      {found === null ? (
        <ReportList
          api={api}
          onSessionEnded={onSessionEnded}
          filters={filters}
          onFilters={setFilters}
        />
      ) : (
        <section class="found">
          <ReportEntry
            key={found.report_id}
            summary={found}
            opened={found}
            api={api}
            onSessionEnded={onSessionEnded}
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
  api,
  onSessionEnded,
  onFound,
}: {
  api: AdminApi;
  onSessionEnded: () => void;
  /** The report with the number, or null while there is none. */
  onFound: (report: Report | null) => void;
}) {
  const [draft, setDraft] = useState("");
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
  api,
  onSessionEnded,
  filters: { state, origin },
  onFilters,
}: ReportsPageProps & { filters: Filters; onFilters: (filters: Filters) => void }) {
  const [items, setItems] = useState<ReportSummary[] | null>(null);
  const [cursor, setCursor] = useState<string | null>(null);
  const [round, setRound] = useState(0);
  const { failure, fail, clear } = useFailure(onSessionEnded, adminNotice);

  const read = (from: string | null) => {
    const query = new URLSearchParams({ state });
    if (origin !== "") {
      query.set("origin", origin);
    }
    if (from !== null) {
      query.set("cursor", from);
    }
    return api.call<ReportPage>("GET", `/reports?${query.toString()}`);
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
  }, [api, state, origin, round]);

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
      <p class="filters">
        <label>
          {C.state}{" "}
          <select
            value={state}
            onChange={(event) =>
              onFilters({ state: event.currentTarget.value as ReportState, origin })
            }
          >
            <option value="open">{C.open}</option>
            <option value="resolved">{C.resolved}</option>
          </select>
        </label>{" "}
        <label>
          {R.origin}{" "}
          <select
            value={origin}
            onChange={(event) =>
              onFilters({ state, origin: event.currentTarget.value as ReportOrigin | "" })
            }
          >
            <option value="">{C.all}</option>
            <option value="local">{ORIGIN_LABELS.local}</option>
            <option value="inbound">{ORIGIN_LABELS.inbound}</option>
          </select>
        </label>{" "}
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
              <ReportEntry
                summary={item}
                api={api}
                onSessionEnded={onSessionEnded}
                onChanged={changed}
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
    </>
  );
}

function ReportEntry({
  summary,
  opened = null,
  api,
  onSessionEnded,
  onChanged,
}: {
  summary: ReportSummary;
  /** Its details, to begin with these open. */
  opened?: Report | null;
  api: AdminApi;
  onSessionEnded: () => void;
  onChanged: (report: Report) => void;
}) {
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
          api={api}
          onSessionEnded={onSessionEnded}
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
  onSessionEnded,
  fail,
  clear,
  onChanged,
}: {
  report: Report;
  path: string;
  api: AdminApi;
  onSessionEnded: () => void;
  fail: (error: unknown) => void;
  clear: () => void;
  onChanged: (report: Report) => void;
}) {
  const [asking, setAsking] = useState(false);
  const [shown, setShown] = useState<EvidenceItem[] | null>(null);
  const [resolving, setResolving] = useState(false);
  const [outcome, setOutcome] = useState<ReportOutcome>(report.resolution?.outcome ?? "no_action");

  const showContent = async () => {
    clear();
    try {
      const answer = await api.call<EvidenceAnswer>("POST", `${path}/decrypt`, { v: 1 });
      setShown(answer.evidence);
      setAsking(false);
      // The module recorded the view: read the time it keeps.
      onChanged((await api.call<ReportAnswer>("GET", path)).report);
    } catch (error) {
      fail(error);
    }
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
  return (
    <div class="details">
      <p class="ids">{R.id(report.report_id)}</p>
      {report.origin === "local" && (
        <p>{report.reporter === undefined ? R.reporterGone : R.reporter(report.reporter)}</p>
      )}
      {report.target.kind === "dm" && report.target.room_id === undefined && <p>{R.roomGone}</p>}
      {report.source_report_id !== undefined && (
        <p class="ids">{R.sourceId(report.source_report_id)}</p>
      )}
      {report.comment !== undefined && <blockquote>{C.comment(report.comment)}</blockquote>}
      {report.handed_over !== undefined && <HandedOverList items={report.handed_over} />}
      <EvidenceList
        evidence={shown ?? report.evidence}
        open={shown !== null}
        api={api}
        onSessionEnded={onSessionEnded}
        reportId={report.report_id}
        from={report.origin === "local" ? null : report.from_server}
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
          <p class="hint">{R.resolveHint}</p>
        </NoteForm>
      ) : (
        <p class="actions">
          <button
            type="button"
            onClick={() => {
              setOutcome(report.resolution?.outcome ?? "no_action");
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
