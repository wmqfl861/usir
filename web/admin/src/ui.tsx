// SPDX-License-Identifier: AGPL-3.0-only
// Pieces several pages share: the notice of a failed call, the note form and the list
// of checked evidence. Text from servers and the directory (notes, reported messages)
// is only ever rendered as text, never as markup.

import type { ComponentChildren } from "preact";
import { useState } from "preact/hooks";
import { ApiError } from "./api.ts";
import { COMMON_TEXT as C, EVIDENCE_LABELS, formatTime } from "./strings.ts";

/** Notes of operators, common.yaml and admin-governance.yaml alike. */
export const MAX_NOTE = 1000;

/**
 * The notice of the last failed call, worded by ``noticeOf``. An ended backend session
 * leaves the page instead: the login notice says what to do.
 */
export function useFailure(onSessionEnded: () => void, noticeOf: (error: unknown) => string) {
  const [failure, setFailure] = useState<string | null>(null);
  const fail = (error: unknown) => {
    if (error instanceof ApiError && error.needsLogin) {
      onSessionEnded();
      return;
    }
    setFailure(noticeOf(error));
  };
  return { failure, fail, clear: () => setFailure(null) };
}

export function Failure({ text }: { text: string | null }) {
  return text === null ? null : (
    <p class="notice" role="alert">
      {text}
    </p>
  );
}

/** A note of at most MAX_NOTE characters, trimmed; ``children`` go before it. */
export function NoteForm({
  label,
  initial,
  onSubmit,
  onCancel,
  children,
}: {
  label: string;
  initial: string;
  onSubmit: (note: string) => Promise<void>;
  onCancel: () => void;
  children?: ComponentChildren;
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
      {children}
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
          {label}
        </button>
        <button type="button" onClick={onCancel} disabled={busy}>
          {C.cancel}
        </button>
      </p>
    </form>
  );
}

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
 * The evidence of a report: each item's check result, and its content where the
 * answer has one. A message's body shows as a quote; the whole content, which may
 * hold anything the sender chose, only as JSON text.
 */
export function EvidenceList({
  evidence,
  open = false,
}: {
  evidence: EvidenceItem[];
  open?: boolean;
}) {
  if (evidence.length === 0) {
    return <p>{C.noEvidence}</p>;
  }
  return (
    <details class="evidence" open={open}>
      <summary>{C.evidence(evidence.length)}</summary>
      <ol>
        {evidence.map((item, index) => (
          <li key={item.event_id ?? index}>
            <p class="meta">
              <strong>{EVIDENCE_LABELS[item.status]}</strong>
              {item.failure !== undefined && ` (${item.failure})`}
              {item.verified_by !== undefined && ` · ${C.evidenceBy(item.verified_by)}`}
              {item.from !== undefined &&
                ` · ${item.from === "reported" ? C.fromReported : C.fromReporter}`}
              {item.sender !== undefined && ` · ${item.sender}`}
              {item.origin_server_ts !== undefined && ` · ${formatTime(item.origin_server_ts)}`}
              {item.ts !== undefined && ` · ${formatTime(item.ts)}`}
              {item.event_type !== undefined && ` · ${item.event_type}`}
            </p>
            {item.event_id !== undefined && <p class="ids">{item.event_id}</p>}
            {bodyOf(item) !== null && <blockquote>{bodyOf(item)}</blockquote>}
            {item.content !== undefined && item.type !== "direct" && (
              <details class="content">
                <summary>{C.wholeContent}</summary>
                <pre>{JSON.stringify(item.content, null, 2)}</pre>
              </details>
            )}
          </li>
        ))}
      </ol>
    </details>
  );
}

/** The text of a reported message, when its content has one. */
function bodyOf(item: EvidenceItem): string | null {
  const body = item.content?.body;
  return typeof body === "string" ? body : null;
}
