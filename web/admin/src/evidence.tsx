// SPDX-License-Identifier: AGPL-3.0-only
// The checked evidence of a report, on the reports page and in the directory's queue.
// What senders wrote is only ever rendered as text, never as markup, what stands among the
// page's own words cannot turn or hide them (foreign.tsx), and the pictures and files in
// their messages come only when the operator asks for them (file-entry.tsx).

import { Fragment } from "preact";
import type { AdminApi } from "./api.ts";
import { FileActions } from "./file-entry.tsx";
import { type Attachment, asRecord, attachmentsOf } from "./files.ts";
import { Foreign, jsonText } from "./foreign.tsx";
import { Nickname } from "./people.tsx";
import type { Person } from "./reports.ts";
import {
  COMMON_TEXT as C,
  DELETION_TEXT as D,
  EVIDENCE_LABELS,
  FILE_TEXT as F,
  failureLabel,
  formatSize,
  formatTime,
  sentences,
} from "./strings.ts";

/** public-governance.yaml EvidenceResult, as far as the pages show it. */
export interface EvidenceItem {
  type: "megolm" | "room" | "direct";
  status: keyof typeof EVIDENCE_LABELS;
  verified_by?: string;
  room_id?: string;
  event_id?: string;
  sender?: string;
  origin_server_ts?: number;
  event_type?: string;
  content?: Record<string, unknown>;
  failure?: string;
  from?: "reported" | "reporter";
  ts?: number;
}

/**
 * The types of the messages that people write, in communities and in private chats. Their
 * names say nothing to an operator; that of anything else does say that it is no message.
 */
const MESSAGES: ReadonlySet<string> = new Set(["m.room.message", "org.usir.dm.msg"]);

/** Longer names are cut here: the whole stands among the people of the report. */
const MAX_NAME = 80;

interface EvidenceProps {
  /** This server's admin API, which gives the files; also for reports of the directory. */
  api: AdminApi;
  onSessionEnded: () => void;
  /** The report, when this server keeps the files with it; null for one of the directory. */
  reportId: string | null;
  /** The server that handed the report over; null for a report made on this server. */
  from: string | null;
  /** The messages that an operator deleted, by their IDs. */
  deleted?: ReadonlySet<string>;
  /** What is known of the senders. */
  people?: readonly Person[] | undefined;
}

/**
 * The evidence of a report: each item's check result, and its content where the
 * answer has one. A message's body shows as a quote, of an edit the text after it; the
 * whole content, which may hold anything the sender chose, only as JSON text.
 */
export function EvidenceList({
  evidence,
  open = false,
  ...props
}: EvidenceProps & { evidence: EvidenceItem[]; open?: boolean }) {
  if (evidence.length === 0) {
    return <p>{C.noEvidence}</p>;
  }
  return (
    <details class="evidence" open={open}>
      <summary>{C.evidence(evidence.length)}</summary>
      <ol>
        {evidence.map((item, index) => (
          <li key={item.event_id ?? index}>
            <Evidence item={item} {...props} />
          </li>
        ))}
      </ol>
    </details>
  );
}

function Evidence({ item, deleted, people, ...props }: EvidenceProps & { item: EvidenceItem }) {
  const original = editOf(item);
  const name = people?.find(({ user_id }) => user_id === item.sender)?.name;
  const body = bodyOf(item);
  const files = attachmentsOf(item.content);
  return (
    <>
      <p class="meta">
        <Result item={item} from={props.from} directory={props.reportId === null} />
        {item.from !== undefined &&
          ` · ${item.from === "reported" ? C.fromReported : C.fromReporter}`}
        {item.sender !== undefined && (
          <>
            {" · "}
            <Foreign id text={item.sender} />
            {name !== undefined && (
              <>
                {C.called[0]}
                <Nickname name={name} most={MAX_NAME} />
                {C.called[1]}
              </>
            )}
          </>
        )}
        {item.origin_server_ts !== undefined && ` · ${formatTime(item.origin_server_ts)}`}
        {item.ts !== undefined && ` · ${formatTime(item.ts)}`}
        {item.event_type !== undefined && !MESSAGES.has(item.event_type) && (
          <>
            {" · "}
            <Foreign id text={item.event_type} />
          </>
        )}
        {item.event_id !== undefined && deleted?.has(item.event_id) && ` · ${D.deleted}`}
      </p>
      {item.event_id !== undefined && <p class="ids">{item.event_id}</p>}
      {original !== null && (
        <p class="ids">
          {C.editOf}
          <Foreign id text={original} most={MAX_ID} />
        </p>
      )}
      {body !== null && <blockquote>{body}</blockquote>}
      {item.type === "direct" && body !== null && <p class="hint">{C.directHint}</p>}
      {files.length > 0 && (
        <div class="attachments">
          <p>{F.inMessage(files.length)}</p>
          <p class="hint">
            {sentences(
              F.inMessageHint,
              props.reportId !== null && F.keptHint,
              files.some((file) => file.part === "thumbnail") && F.thumbnailHint,
            )}
          </p>
          <ul>
            {files.map((file, index) => (
              <li key={`${index} ${file.uri}`}>
                <AttachedFile file={file} {...props} />
              </li>
            ))}
          </ul>
        </div>
      )}
      {item.content !== undefined && item.type !== "direct" && (
        <details class="content">
          <summary>{C.wholeContent}</summary>
          {/* biome-ignore lint/a11y/noNoninteractiveTabindex: it scrolls, by the arrow keys too */}
          <pre tabIndex={0}>{jsonText(item.content)}</pre>
        </details>
      )}
    </>
  );
}

/**
 * What the check found, and whose check it was. The server that handed the report over may
 * side with its own user, so what it says never looks like a check of this server. The
 * directory has no messages to check: for it everything is that server's word, whatever
 * the report names in verified_by.
 */
function Result({
  item,
  from,
  directory,
}: {
  item: EvidenceItem;
  from: string | null;
  directory: boolean;
}) {
  const label = EVIDENCE_LABELS[item.status];
  const why = item.failure === undefined ? "" : C.because(failureLabel(item.failure));
  if (item.type === "direct") {
    return <strong>{label}</strong>;
  }
  if (from !== null && (directory || item.verified_by === undefined || item.verified_by === from)) {
    const unchecked = directory ? C.directoryCannotCheck : C.notCheckedHere;
    return <>{`${C.said(from, `${label}${why}`)}${C.aside(unchecked)}`}</>;
  }
  return (
    <>
      <strong>{label}</strong>
      {`${why} · ${C.checkedHere}`}
    </>
  );
}

/** Longer claims and IDs than these are cut; the whole content has all of them. */
const MAX_CLAIM = 80;
const MAX_ID = 600;

/** The name, the type and the size of a file, as far as its sender states them. */
function claimsOf(file: Attachment): string[] {
  const size = file.size === undefined ? undefined : formatSize(file.size);
  return [file.name, file.type, size].filter((claim) => claim !== undefined);
}

function AttachedFile({ file, ...props }: EvidenceProps & { file: Attachment }) {
  const claims = claimsOf(file);
  return (
    <>
      <p>
        <strong>{F.parts[file.part]}</strong>
        {` · ${file.keys === null ? F.plain : F.encrypted}`}
      </p>
      {claims.length > 0 && (
        <p class="meta">
          {F.stated}
          {claims.map((claim, index) => (
            <Fragment key={`${index} ${claim}`}>
              {index > 0 && " "}
              <Foreign text={claim} most={MAX_CLAIM} />
            </Fragment>
          ))}
        </p>
      )}
      <p class="ids">
        <Foreign id text={file.uri} most={MAX_ID} />
      </p>
      {file.target === null ? (
        <p>{F.badAddress}</p>
      ) : (
        <FileActions {...props} target={file.target} keys={file.keys} quarantined={null} />
      )}
    </>
  );
}

/** The message a reported edit replaces the text of; null for any other message. */
function editOf(item: EvidenceItem): string | null {
  const relation = asRecord(item.content?.["m.relates_to"]);
  const original = relation?.rel_type === "m.replace" ? relation.event_id : null;
  return typeof original === "string" ? original : null;
}

/** The text of a reported message, when its content has one; of an edit, the new text. */
export function bodyOf(item: EvidenceItem): string | null {
  const edited = editOf(item) === null ? null : asRecord(item.content?.["m.new_content"]);
  const body = (edited ?? item.content)?.body;
  return typeof body === "string" ? body : null;
}
