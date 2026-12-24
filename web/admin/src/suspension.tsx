// SPDX-License-Identifier: AGPL-3.0-only
// Why an account is suspended (admin-governance.yaml): what its owner reads in the app about
// it, which is a rule and a few words, and the note, which only the operators read. The form
// for both, and how the account and the governance log show the first.

import type { ComponentChildren } from "preact";
import { useState } from "preact/hooks";
import type { Account, Told } from "./governance.ts";
import { REPORT_REASONS } from "./reports.ts";
import { ACCOUNT_TEXT as A, reasonLabel } from "./strings.ts";
import { MAX_NOTE, NoteForm } from "./ui.tsx";

export interface Suspension {
  v: 1;
  note?: string;
  told?: Told;
}

/** Begins with what is written on ``account`` already. */
export function SuspensionForm({
  label,
  account,
  onSubmit,
  onCancel,
  children,
}: {
  label: string;
  account: Account;
  onSubmit: (suspension: Suspension) => Promise<void>;
  onCancel: () => void;
  children?: ComponentChildren;
}) {
  const [reason, setReason] = useState(account.told?.reason ?? "");
  const [message, setMessage] = useState(account.told?.message ?? "");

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
    <NoteForm label={label} initial={account.note ?? ""} onSubmit={submit} onCancel={onCancel}>
      {children}
      <label>
        {A.tellReason}
        <select
          name="reason"
          value={reason}
          onChange={(event) => setReason(event.currentTarget.value)}
        >
          <option value="">{A.tellNoReason}</option>
          {REPORT_REASONS.map((known) => (
            <option key={known} value={known}>
              {reasonLabel(known)}
            </option>
          ))}
        </select>
      </label>
      <label>
        {A.tellMessage}
        <textarea
          name="message"
          maxLength={MAX_NOTE}
          value={message}
          onInput={(event) => setMessage(event.currentTarget.value)}
        />
      </label>
      <p class="hint">{A.tellHint}</p>
    </NoteForm>
  );
}

export function ToldNote({ told: { reason, message } }: { told: Told }) {
  if (reason === undefined && message === undefined) {
    return <p class="hint">{A.toldNothing}</p>;
  }
  return (
    <>
      {reason !== undefined && <p class="note">{A.toldReason(reasonLabel(reason))}</p>}
      {message !== undefined && <p class="note">{A.toldMessage(message)}</p>}
    </>
  );
}
