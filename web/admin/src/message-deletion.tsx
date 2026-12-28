// SPDX-License-Identifier: AGPL-3.0-only
// Deleting the messages of a report from the channels they are in (admin-governance.yaml,
// deleteReportedMessages). It cannot be undone, so the operator picks them among those whose
// content they have just looked at, and reads first what becomes of them. Above that are the
// ones that are deleted already, with what was written about each: the note, and what its
// sender is told (told.tsx). That can still be changed.

import { useState } from "preact/hooks";
import { type AdminApi, segment } from "./api.ts";
import { bodyOf, type EvidenceItem } from "./evidence.tsx";
import { Foreign } from "./foreign.tsx";
import type { Told } from "./governance.ts";
import {
  type DeletedMessage,
  type DeletionAnswer,
  deletable,
  isReason,
  type Message,
  type Report,
} from "./reports.ts";
import {
  COMMON_TEXT as C,
  DELETION_TEXT as D,
  deletionNotice,
  formatTime,
  sentences,
} from "./strings.ts";
import { ToldForm, ToldNote, type Written } from "./told.tsx";
import { Failure, useFailure } from "./ui.tsx";

interface DeletionProps {
  report: Report;
  api: AdminApi;
  onSessionEnded: () => void;
  /** Reads the report again. */
  onDeleted: () => Promise<void>;
}

/** Sends a request, and has the report read again whatever comes of it: an error can leave
 * some of the messages deleted. */
function useDeletion({ report, api, onSessionEnded, onDeleted }: DeletionProps) {
  const { failure, fail, clear } = useFailure(onSessionEnded, deletionNotice);
  /** The messages that were gone already, or null when the request failed. */
  const send = async (event_ids: string[], written: Written): Promise<string[] | null> => {
    clear();
    let gone: string[] | null = null;
    try {
      const path = `/reports/${segment(report.report_id)}/deletions`;
      const body = { ...written, event_ids };
      gone = (await api.call<DeletionAnswer>("POST", path, body)).gone;
    } catch (error) {
      fail(error);
    }
    await onDeleted();
    return gone;
  };
  return { failure, clear, send };
}

const idsOf = (messages: readonly Message[]) => messages.map(({ event_id }) => event_id);

export function MessageDeletion({
  shown,
  ...props
}: DeletionProps & {
  /** The evidence with its content; null while the operator has not looked at it. */
  shown: readonly EvidenceItem[] | null;
}) {
  const { report } = props;
  const { failure, clear, send } = useDeletion(props);
  const [gone, setGone] = useState<readonly string[]>([]);
  /** The messages picked so far, by their IDs; null while there is nothing to pick. */
  const [picked, setPicked] = useState<readonly string[] | null>(null);
  const deleted = report.deleted_messages ?? [];
  const messages = deletable(report, shown ?? []).filter(
    ({ event_id }) => !gone.includes(event_id),
  );
  const chosen = messages.filter(({ event_id }) => picked?.includes(event_id));

  const remove = async (written: Written) => {
    const answer = await send(idsOf(chosen), written);
    if (answer !== null) {
      setGone([...gone, ...answer]);
      setPicked(null);
    }
  };

  return (
    <>
      {deleted.length > 0 && (
        <section class="deleted">
          <h4>{D.title}</h4>
          <ul>
            {deleted.map((message) => (
              <li key={message.event_id}>
                <Deleted message={message} {...props} />
              </li>
            ))}
          </ul>
        </section>
      )}
      {gone.length > 0 && <p>{D.gone(gone.length)}</p>}
      <Failure text={failure} />
      {messages.length > 0 && picked === null && (
        <p class="actions">
          <button
            type="button"
            onClick={() => {
              clear();
              setPicked(messages.length === 1 ? idsOf(messages) : []);
            }}
          >
            {D.open}
          </button>
        </p>
      )}
      {messages.length > 0 && picked !== null && (
        <ToldForm
          about="message"
          label={D.submit}
          warning={whatBecomesOf(chosen.length > 0 ? chosen : messages)}
          written={firstWords(report.reason)}
          ready={chosen.length > 0}
          onSubmit={remove}
          onCancel={() => setPicked(null)}
        >
          <fieldset>
            <legend>{D.which}</legend>
            {messages.map((message) => (
              <Choice
                key={message.event_id}
                message={message}
                picked={picked.includes(message.event_id)}
                onPick={(yes) => {
                  const others = picked.filter((id) => id !== message.event_id);
                  setPicked(yes ? [...others, message.event_id] : others);
                }}
              />
            ))}
            {chosen.length < messages.length && (
              <p class="actions">
                <button type="button" onClick={() => setPicked(idsOf(messages))}>
                  {D.all}
                </button>
              </p>
            )}
          </fieldset>
        </ToldForm>
      )}
    </>
  );
}

/** What the form begins with: the rule that was reported, if it says anything. */
function firstWords(reason: string): { told?: Told } {
  return isReason(reason) && reason !== "other" ? { told: { reason } } : {};
}

function whatBecomesOf(messages: readonly Message[]): string {
  return sentences(
    D.forGood,
    messages.some(({ type }) => type === "room") && D.plain,
    messages.some(({ type }) => type === "megolm") && D.encrypted,
  );
}

/** As much of a message as tells it from the others. */
const MAX_EXCERPT = 80;

function Choice({
  message,
  picked,
  onPick,
}: {
  message: Message;
  picked: boolean;
  onPick: (picked: boolean) => void;
}) {
  const body = bodyOf(message);
  return (
    <label>
      <input
        type="checkbox"
        value={message.event_id}
        checked={picked}
        onChange={(event) => onPick(event.currentTarget.checked)}
      />{" "}
      <Sent message={message} />
      {body !== null && (
        <>
          {" · "}
          <Foreign text={body} most={MAX_EXCERPT} />
        </>
      )}
    </label>
  );
}

/** Who sent a message, and when. */
function Sent({ message: { sender, origin_server_ts } }: { message: EvidenceItem }) {
  return (
    <>
      {sender !== undefined && <Foreign id text={sender} />}
      {origin_server_ts !== undefined && ` · ${formatTime(origin_server_ts)}`}
    </>
  );
}

function Deleted({ message, ...props }: DeletionProps & { message: DeletedMessage }) {
  const { failure, clear, send } = useDeletion(props);
  const [editing, setEditing] = useState(false);
  const { event_id, deleted_ts, note, told } = message;
  const evidence = props.report.evidence.find((item) => item.event_id === event_id);
  return (
    <>
      <p class="meta">
        {evidence !== undefined && (
          <>
            <Sent message={evidence} />
            {" · "}
          </>
        )}
        {D.deletedAt(formatTime(deleted_ts))}
      </p>
      <p class="ids">{event_id}</p>
      <ToldNote about="message" told={told ?? {}} />
      {note !== undefined && <p class="note">{C.note(note)}</p>}
      <Failure text={failure} />
      {editing ? (
        <ToldForm
          about="message"
          label={C.confirm}
          written={message}
          onSubmit={async (written) => {
            if ((await send([event_id], written)) !== null) {
              setEditing(false);
            }
          }}
          onCancel={() => setEditing(false)}
        />
      ) : (
        <p class="actions">
          <button
            type="button"
            onClick={() => {
              clear();
              setEditing(true);
            }}
          >
            {D.edit}
          </button>
        </p>
      )}
    </>
  );
}
