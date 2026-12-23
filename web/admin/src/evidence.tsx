// SPDX-License-Identifier: AGPL-3.0-only
// The checked evidence of a report, on the reports page and in the directory's queue.
// What senders wrote is only ever rendered as text, never as markup, and the pictures and
// files in their messages come only when the operator asks for them (file-entry.tsx).

import { Fragment } from "preact";
import type { AdminApi } from "./api.ts";
import { FileActions } from "./file-entry.tsx";
import { type Attachment, asRecord, attachmentsOf } from "./files.ts";
import {
  COMMON_TEXT as C,
  EVIDENCE_LABELS,
  FILE_TEXT as F,
  failureLabel,
  formatSize,
  formatTime,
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

interface EvidenceProps {
  /** This server's admin API, which gives the files; also for reports of the directory. */
  api: AdminApi;
  onSessionEnded: () => void;
  /** The report, when this server keeps the files with it; null for one of the directory. */
  reportId: string | null;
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

function Evidence({ item, ...props }: EvidenceProps & { item: EvidenceItem }) {
  const original = editOf(item);
  const body = bodyOf(item);
  const files = attachmentsOf(item.content);
  return (
    <>
      <p class="meta">
        <strong>{EVIDENCE_LABELS[item.status]}</strong>
        {item.failure !== undefined && `：${failureLabel(item.failure)}`}
        {item.verified_by !== undefined && ` · ${C.evidenceBy(item.verified_by)}`}
        {item.from !== undefined &&
          ` · ${item.from === "reported" ? C.fromReported : C.fromReporter}`}
        {item.sender !== undefined && ` · ${item.sender}`}
        {item.origin_server_ts !== undefined && ` · ${formatTime(item.origin_server_ts)}`}
        {item.ts !== undefined && ` · ${formatTime(item.ts)}`}
        {item.event_type !== undefined && ` · ${item.event_type}`}
      </p>
      {item.event_id !== undefined && <p class="ids">{item.event_id}</p>}
      {original !== null && <p class="ids">{C.editOf(original)}</p>}
      {body !== null && <blockquote>{body}</blockquote>}
      {files.length > 0 && (
        <div class="attachments">
          <p>{F.inMessage(files.length)}</p>
          <p class="hint">
            {F.inMessageHint}
            {props.reportId !== null && F.keptHint}
            {files.some((file) => file.part === "thumbnail") && F.thumbnailHint}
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
          <pre>{JSON.stringify(item.content, null, 2)}</pre>
        </details>
      )}
    </>
  );
}

/** Longer claims than this are cut; the whole content has all of them. */
const MAX_CLAIM = 80;

/** The name, the type and the size of a file, as far as its sender states them. */
function claimsOf(file: Attachment): string[] {
  const size = file.size === undefined ? undefined : formatSize(file.size);
  return [file.name, file.type, size]
    .filter((claim) => claim !== undefined)
    .map((claim) => {
      const letters = [...claim];
      return letters.length > MAX_CLAIM ? `${letters.slice(0, MAX_CLAIM).join("")}…` : claim;
    });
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
            // In an element of its own: a name can hold characters that turn the text around it.
            <Fragment key={`${index} ${claim}`}>
              {index > 0 && " "}
              <bdi>{claim}</bdi>
            </Fragment>
          ))}
        </p>
      )}
      <p class="ids">{file.uri}</p>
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
function bodyOf(item: EvidenceItem): string | null {
  const edited = editOf(item) === null ? null : asRecord(item.content?.["m.new_content"]);
  const body = (edited ?? item.content)?.body;
  return typeof body === "string" ? body : null;
}
