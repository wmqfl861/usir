// SPDX-License-Identifier: AGPL-3.0-only
// How users reach the operator (admin-governance.yaml, getContact and setContact). The app
// shows it where it sends somebody to the operator of their server (server_info.contact,
// client-auth.yaml, WP1), and other servers find it where the Matrix specification has it.
// The overview has it as well, so that an operator sees when it is not theirs.

import type { ComponentChildren } from "preact";
import { useState } from "preact/hooks";
import type { AdminApi } from "./api.ts";
import {
  CONTACT_PATH,
  type Contact,
  type ContactField,
  contactOf,
  MAX_EMAIL,
  MAX_PAGE,
} from "./contact.ts";
import { adminNotice, COMMON_TEXT as C, OVERVIEW_TEXT, CONTACT_TEXT as T } from "./strings.ts";
import { Failure, type Read, useFailure, useRead } from "./ui.tsx";

export interface ContactPageProps {
  api: AdminApi;
  onSessionEnded: () => void;
}

export function ContactPage({ api, onSessionEnded }: ContactPageProps) {
  const [round, setRound] = useState(0);
  const read = useRead<Contact>(api, CONTACT_PATH, onSessionEnded, round);
  return (
    <>
      <p class="hint">{T.hint}</p>
      <p class="hint">{T.isPublic}</p>
      {read === null && <p class="state">{C.loading}</p>}
      {read !== null && "failed" in read && (
        <>
          <Failure text={OVERVIEW_TEXT.unavailable} />
          <p class="actions">
            <button type="button" onClick={() => setRound(round + 1)}>
              {C.reload}
            </button>
          </p>
        </>
      )}
      {read !== null && "value" in read && (
        <ContactForm initial={read.value} api={api} onSessionEnded={onSessionEnded} />
      )}
    </>
  );
}

function ContactForm({ initial, api, onSessionEnded }: ContactPageProps & { initial: Contact }) {
  const [email, setEmail] = useState(initial.email ?? "");
  const [page, setPage] = useState(initial.page ?? "");
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<ContactField | null>(null);
  const [saved, setSaved] = useState<string | null>(null);
  const { failure, fail, clear } = useFailure(onSessionEnded, adminNotice);

  const edit = (set: (text: string) => void) => (event: Event) => {
    set((event.currentTarget as HTMLInputElement).value);
    setProblem(null);
    setSaved(null);
  };
  const save = async () => {
    clear();
    setSaved(null);
    const found = contactOf(email, page);
    if ("problem" in found) {
      setProblem(found.problem);
      return;
    }
    setBusy(true);
    try {
      const now = await api.call<Contact>("PUT", CONTACT_PATH, found.contact);
      setEmail(now.email ?? "");
      setPage(now.page ?? "");
      setSaved(isEmpty(now) ? T.removed : T.saved);
    } catch (error) {
      fail(error);
    } finally {
      setBusy(false);
    }
  };
  /** One field; the notice about it stands right below. */
  const field = (
    name: ContactField,
    label: string,
    value: string,
    set: (text: string) => void,
    maxLength: number,
  ) => (
    <>
      <label>
        {label}
        <input
          name={name}
          value={value}
          maxLength={maxLength}
          autocomplete="off"
          autocapitalize="off"
          spellcheck={false}
          inputMode={name === "email" ? "email" : "url"}
          aria-invalid={problem === name}
          onInput={edit(set)}
        />
      </label>
      {problem === name && <Failure text={T.problems[name]} />}
    </>
  );

  return (
    <form
      class="note-form contact-form"
      noValidate
      onSubmit={(event) => {
        event.preventDefault();
        void save();
      }}
    >
      {field("email", T.email, email, setEmail, MAX_EMAIL)}
      {field("page", T.page, page, setPage, MAX_PAGE)}
      <Failure text={failure} />
      {saved !== null && (
        <p class="done" role="status">
          {saved}
        </p>
      )}
      <p class="actions">
        <button type="submit" disabled={busy}>
          {T.save}
        </button>
      </p>
    </form>
  );
}

function isEmpty(contact: Contact): boolean {
  return contact.email === undefined && contact.page === undefined;
}

/** On the overview: what is left there now, or that nothing is. */
export function ContactSection({
  read,
  open,
}: {
  read: Read<Contact>;
  open: (label: string) => ComponentChildren;
}) {
  const none = read !== null && "value" in read && isEmpty(read.value);
  return (
    <section class="contact">
      <h3>{T.title}</h3>
      {read === null && <p class="state">{C.loading}</p>}
      {read !== null && "failed" in read && <p>{OVERVIEW_TEXT.unavailable}</p>}
      {read !== null && "value" in read && !none && (
        <>
          {read.value.email !== undefined && <p>{T.atEmail(read.value.email)}</p>}
          {read.value.page !== undefined && <p>{T.atPage(read.value.page)}</p>}
        </>
      )}
      {none && <p>{T.none}</p>}
      <p class="actions">{open(none ? T.write : T.change)}</p>
    </section>
  );
}
