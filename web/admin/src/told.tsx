// SPDX-License-Identifier: AGPL-3.0-only
// Why an operator suspends an account, closes a community, takes one off the directory or
// deletes a message (admin-governance.yaml, directory.yaml): what its owner, or whoever
// wrote it, reads in the app about it, which is a rule and a few words, and the note, which
// only the operators read. The form for both, with a few words to begin with in either
// language (letters.ts), and how the pages and the governance log show the first.

import type { ComponentChildren } from "preact";
import { useState } from "preact/hooks";
import type { Told } from "./governance.ts";
import { hasBlanks, withLetter } from "./letters.ts";
import { REPORT_REASONS } from "./reports.ts";
import { LANG_LABELS, LANGUAGES, reasonLabel, TOLD_TEXT } from "./strings.ts";
import { ConfirmForm, MAX_NOTE } from "./ui.tsx";

/** What it is about: its owner is told, or whoever wrote the message. A ``listing`` is a
 * community in the directory. */
export type About = "account" | "community" | "message" | "listing";

/** What is written about it, as in the body of the request that does it. */
export interface Written {
  v: 1;
  note?: string;
  told?: Told;
}

/** Begins with what is ``written`` already. What comes first, such as a ``warning`` and the
 * ID to type again, and whether it is ``ready``, is as in ConfirmForm. */
export function ToldForm({
  about,
  label,
  written,
  onSubmit,
  onCancel,
  ready = true,
  children,
  ...confirm
}: {
  about: About;
  label: string;
  written: { note?: string; told?: Told };
  onSubmit: (written: Written) => Promise<void>;
  onCancel: () => void;
  children?: ComponentChildren;
  warning?: string;
  expected?: string;
  prompt?: string;
  ready?: boolean;
}) {
  const T = TOLD_TEXT[about];
  const [reason, setReason] = useState(written.told?.reason ?? "");
  const [message, setMessage] = useState(written.told?.message ?? "");

  const submit = (note: string) => {
    const words = message.trim();
    const told: Told = {
      ...(reason !== "" && { reason }),
      ...(words !== "" && { message: words }),
    };
    return onSubmit({
      v: 1,
      ...(note !== "" && { note }),
      ...(Object.keys(told).length > 0 && { told }),
    });
  };

  return (
    <ConfirmForm
      {...confirm}
      ready={ready && !hasBlanks(message)}
      label={label}
      initial={written.note ?? ""}
      onSubmit={submit}
      onCancel={onCancel}
    >
      {children}
      <label>
        {T.reason}
        <select
          name="reason"
          value={reason}
          onChange={(event) => setReason(event.currentTarget.value)}
        >
          <option value="">{TOLD_TEXT.noReason}</option>
          {REPORT_REASONS.map((known) => (
            <option key={known} value={known}>
              {reasonLabel(known)}
            </option>
          ))}
        </select>
      </label>
      <label>
        {T.message}
        <textarea
          name="message"
          rows={6}
          maxLength={MAX_NOTE}
          value={message}
          onInput={(event) => setMessage(event.currentTarget.value)}
        />
      </label>
      {reason === "minors" ? (
        <p class="hint">{TOLD_TEXT.onlyReason}</p>
      ) : (
        <p class="actions">
          <span>{TOLD_TEXT.ready}</span>
          {LANGUAGES.map((language) => (
            <button
              key={language}
              type="button"
              lang={language}
              onClick={() => setMessage(withLetter(message, language, about))}
            >
              {LANG_LABELS[language]}
            </button>
          ))}
        </p>
      )}
      {hasBlanks(message) && <p class="confirm">{TOLD_TEXT.fillIn}</p>}
      <p class="hint">{T.hint}</p>
    </ConfirmForm>
  );
}

export function ToldNote({ about, told: { reason, message } }: { about: About; told: Told }) {
  const T = TOLD_TEXT[about];
  if (reason === undefined && message === undefined) {
    return <p class="hint">{T.nothing}</p>;
  }
  return (
    <>
      {reason !== undefined && <p class="note">{T.why(reasonLabel(reason))}</p>}
      {message !== undefined && <p class="note">{T.words(message)}</p>}
    </>
  );
}
