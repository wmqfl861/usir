// SPDX-License-Identifier: AGPL-3.0-only
// Pieces several pages share: the notice of a failed call, the note form and the list
// of checked evidence. Text from servers and the directory (notes, reported messages)
// is only ever rendered as text, never as markup.

import type { ComponentChildren } from "preact";
import { useState } from "preact/hooks";
import { ApiError } from "./api.ts";
import { COMMON_TEXT as C, EVIDENCE_LABELS, failureLabel, formatTime } from "./strings.ts";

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

/**
 * A note of at most MAX_NOTE characters, trimmed; ``children`` go before it. The button
 * works only while ``ready``.
 */
export function NoteForm({
  label,
  initial,
  onSubmit,
  onCancel,
  ready = true,
  children,
}: {
  label: string;
  initial: string;
  onSubmit: (note: string) => Promise<void>;
  onCancel: () => void;
  ready?: boolean;
  children?: ComponentChildren;
}) {
  const [note, setNote] = useState(initial);
  const [busy, setBusy] = useState(false);
  return (
    <form
      class="note-form"
      onSubmit={async (event) => {
        event.preventDefault();
        if (!ready) {
          return;
        }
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
        <button type="submit" disabled={busy || !ready}>
          {label}
        </button>
        <button type="button" onClick={onCancel} disabled={busy}>
          {C.cancel}
        </button>
      </p>
    </form>
  );
}

/**
 * An action that cannot be undone: the warning comes first, and with ``expected`` the
 * operator has to type it again (an account or space ID) before the button works.
 */
export function ConfirmForm({
  warning,
  expected,
  prompt,
  label,
  onSubmit,
  onCancel,
}: {
  warning: string;
  expected?: string;
  prompt?: string;
  label: string;
  onSubmit: (note: string) => Promise<void>;
  onCancel: () => void;
}) {
  const [typed, setTyped] = useState("");
  return (
    <NoteForm
      label={label}
      initial=""
      onSubmit={onSubmit}
      onCancel={onCancel}
      ready={expected === undefined || typed.trim() === expected}
    >
      <p class="confirm">{warning}</p>
      {expected !== undefined && (
        <label>
          {prompt}
          <input
            class="confirm-input"
            autocomplete="off"
            spellcheck={false}
            value={typed}
            onInput={(event) => setTyped((event.currentTarget as HTMLInputElement).value)}
          />
        </label>
      )}
    </NoteForm>
  );
}

/** A step without a note, such as lifting a block, taken once the operator read ``warning``. */
export function Confirm({
  warning,
  label,
  onConfirm,
  onCancel,
}: {
  warning: string;
  label: string;
  onConfirm: () => Promise<void>;
  onCancel: () => void;
}) {
  const [busy, setBusy] = useState(false);
  return (
    <div class="note-form">
      <p class="confirm">{warning}</p>
      <p class="actions">
        <button
          type="button"
          disabled={busy}
          onClick={async () => {
            setBusy(true);
            try {
              await onConfirm();
            } finally {
              setBusy(false);
            }
          }}
        >
          {label}
        </button>
        <button type="button" onClick={onCancel} disabled={busy}>
          {C.cancel}
        </button>
      </p>
    </div>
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
 * answer has one. A message's body shows as a quote, of an edit the text after it; the
 * whole content, which may hold anything the sender chose, only as JSON text.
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
            <Evidence item={item} />
          </li>
        ))}
      </ol>
    </details>
  );
}

function Evidence({ item }: { item: EvidenceItem }) {
  const original = editOf(item);
  const body = bodyOf(item);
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
      {item.content !== undefined && item.type !== "direct" && (
        <details class="content">
          <summary>{C.wholeContent}</summary>
          <pre>{JSON.stringify(item.content, null, 2)}</pre>
        </details>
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

/** The sender chose the content: any part of it can be of any type. */
function asRecord(value: unknown): Record<string, unknown> | null {
  return typeof value === "object" && value !== null ? (value as Record<string, unknown>) : null;
}
