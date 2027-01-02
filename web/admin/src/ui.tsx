// SPDX-License-Identifier: AGPL-3.0-only
// Pieces several pages share: what a page reads for one of its parts, the notice of a failed
// call, the link to the guide, the choice of a report's reason, the note form and the step
// that has to be confirmed.

import type { ComponentChildren } from "preact";
import { useEffect, useState } from "preact/hooks";
import { type AdminApi, ApiError } from "./api.ts";
import { type GuideSection, guideUrl } from "./guide.ts";
import { LANGUAGE } from "./language.ts";
import { REPORT_REASONS, type ReportReason } from "./reports.ts";
import { COMMON_TEXT as C, GUIDE_SECTIONS, reasonLabel } from "./strings.ts";

/** What a page reads for one of its parts; null while it is being read. ``missing``: the
 * server has nothing under that name. */
export type Read<T> = { value: T } | { failed: true; missing?: boolean } | null;

/**
 * Reads ``path`` of the admin API once the part shows, and again for each new ``round``, when
 * the old answer stays until the new one is there. Nothing is read for null. One part reads
 * one path as long as it is there: give it a key where that changes.
 */
export function useRead<T>(
  api: AdminApi,
  path: string | null,
  onSessionEnded: () => void,
  round = 0,
): Read<T> {
  const [read, setRead] = useState<Read<T>>(null);
  useEffect(() => {
    if (path === null) {
      return;
    }
    let cancelled = false;
    api.call<T>("GET", path).then(
      (value) => {
        if (!cancelled) {
          setRead({ value });
        }
      },
      (error: unknown) => {
        if (cancelled) {
          return;
        }
        if (error instanceof ApiError && error.needsLogin) {
          onSessionEnded();
        } else {
          setRead({ failed: true, missing: error instanceof ApiError && error.status === 404 });
        }
      },
    );
    return () => {
      cancelled = true;
    };
  }, [api, path, round]);
  return read;
}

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
    <p class="notice failure" role="alert">
      {text}
    </p>
  );
}

/** A section of the guide to running a server, which opens beside the console. */
export function GuideLink({ section }: { section: GuideSection }) {
  return (
    <a href={guideUrl(LANGUAGE, section)} target="_blank" rel="noreferrer">
      {C.guide(GUIDE_SECTIONS[section])}
    </a>
  );
}

/** For a list of reports: only those made for one reason, or all. */
export function ReasonFilter({
  value,
  onChange,
}: {
  value: ReportReason | "";
  onChange: (reason: ReportReason | "") => void;
}) {
  return (
    <label>
      {C.reason}{" "}
      <select
        name="reason"
        value={value}
        onChange={(event) => onChange(event.currentTarget.value as ReportReason | "")}
      >
        <option value="">{C.all}</option>
        {REPORT_REASONS.map((reason) => (
          <option key={reason} value={reason}>
            {reasonLabel(reason)}
          </option>
        ))}
      </select>
    </label>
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
          name="note"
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
 * operator has to type it again (an account or space ID) before the button works, which it
 * does not either while it is not ``ready``. What else it asks for, ``children``, comes
 * after that.
 */
export function ConfirmForm({
  warning,
  expected,
  prompt,
  label,
  initial = "",
  onSubmit,
  onCancel,
  ready = true,
  children,
}: {
  warning?: string;
  expected?: string;
  prompt?: string;
  label: string;
  initial?: string;
  onSubmit: (note: string) => Promise<void>;
  onCancel: () => void;
  ready?: boolean;
  children?: ComponentChildren;
}) {
  const [typed, setTyped] = useState("");
  return (
    <NoteForm
      label={label}
      initial={initial}
      onSubmit={onSubmit}
      onCancel={onCancel}
      ready={ready && (expected === undefined || typed.trim() === expected)}
    >
      {warning !== undefined && <p class="confirm">{warning}</p>}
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
      {children}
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

/** The button for a step that is taken at once, and can be taken back: it does not work again
 * before the answer is there. */
export function ActionButton({ label, onPress }: { label: string; onPress: () => Promise<void> }) {
  const [busy, setBusy] = useState(false);
  return (
    <button
      type="button"
      disabled={busy}
      onClick={async () => {
        setBusy(true);
        try {
          await onPress();
        } finally {
          setBusy(false);
        }
      }}
    >
      {label}
    </button>
  );
}
