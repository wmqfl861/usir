// SPDX-License-Identifier: AGPL-3.0-only
// One file, on the files page and in the evidence of a report: looking at it,
// quarantining it, lifting the quarantine and deleting it (admin-governance.yaml).
//
// With a report the module gives the file as it was when the report came in, if it kept it
// then; the page says so, and says it when it did not.
//
// The bytes come only when the operator asks for them, and the module records each look.
// They stay in this page's memory until the operator closes the file. What the page knows
// as a picture, sound or video it shows as that; anything else can only be saved, because
// a file that someone reported may be meant to harm whoever opens it.

import { useEffect, useRef, useState } from "preact/hooks";
import { USIR_GOVERNANCE_MEDIA_NOT_HELD } from "../../shared/error_codes.ts";
import { type AdminApi, ApiError, segment } from "./api.ts";
import {
  type Attachment,
  decryptFile,
  type FileKeys,
  type MediaTarget,
  type Medium,
  mediumOf,
  savedName,
} from "./files.ts";
import {
  COMMON_TEXT as C,
  FILE_TEXT as F,
  formatSize,
  MEDIA_TEXT as M,
  mediaNotice,
  sentences,
} from "./strings.ts";
import { ActionButton, Confirm, Failure, NoteForm, useFailure } from "./ui.tsx";

interface FileProps {
  api: AdminApi;
  onSessionEnded: () => void;
  target: MediaTarget;
  /** The report whose evidence names the file; null for one of the directory, for which
   * this server keeps nothing. Left out on the files page, and for the picture of an account
   * or a community. */
  reportId?: string | null | undefined;
  /** For a file that the operator asked for already, so that it comes at once: what becomes
   * of its place when they close it. */
  onClose?: (() => void) | undefined;
}

function pathOf(target: MediaTarget): string {
  return `/media/${segment(target.serverName)}/${segment(target.mediaId)}`;
}

type Look =
  | { state: "loading" }
  /** Another server's file that this one holds no copy of. */
  | { state: "not_held" }
  /** Not the bytes that the message was sent with. */
  | { state: "other" }
  | { state: "open"; url: string; size: number; medium: Medium | null; note: Note | null };

const LOADING: Look = { state: "loading" };

/** What the operator has to know about where a file comes from. */
interface Note {
  text: string;
  /** It may be another file than the one the message was sent with. */
  doubtful: boolean;
}

/**
 * Another server can hand out another file under the same address at any time. One that was
 * kept is what people on this server got before the report came in, and the page has
 * compared an encrypted one with the hash in the message; of any other nothing is known.
 */
function noteOn(
  keptFor: string | null,
  reportId: FileProps["reportId"],
  { checked, fetched }: { checked: boolean; fetched: boolean },
): Note | null {
  if (keptFor !== null && keptFor === reportId) {
    return { text: F.kept, doubtful: false };
  }
  const doubtful = !checked && (fetched || reportId !== undefined);
  const text = sentences(
    keptFor !== null ? F.keptForOther(keptFor) : typeof reportId === "string" && F.notKept,
    doubtful && F.unchecked,
  );
  return text === "" ? null : { text, doubtful };
}

/** The file itself, once the operator asks; ``keys`` is null for one sent as it is. */
export function FileContent({
  api,
  onSessionEnded,
  target,
  reportId,
  onClose,
  keys,
}: FileProps & { keys: FileKeys | null }) {
  const [look, setLook] = useState<Look | null>(onClose === undefined ? null : LOADING);
  const { failure, fail, clear } = useFailure(onSessionEnded, mediaNotice);
  const asked = useRef<AbortController | null>(null);
  const url = useRef<string | null>(null);

  const letGo = () => {
    asked.current?.abort();
    if (url.current !== null) {
      URL.revokeObjectURL(url.current);
      url.current = null;
    }
  };
  useEffect(() => {
    if (onClose !== undefined) {
      show(false);
    }
    return letGo;
  }, []);

  const close = () => {
    letGo();
    clear();
    setLook(null);
    onClose?.();
  };

  const show = async (fetch: boolean) => {
    const asking = new AbortController();
    asked.current = asking;
    clear();
    setLook(LOADING);
    try {
      const body = {
        v: 1,
        ...(typeof reportId === "string" ? { report_id: reportId } : {}),
        ...(fetch ? { fetch: true } : {}),
      };
      const stored = await api.file(`${pathOf(target)}/view`, body, asking.signal);
      const bytes = keys === null ? stored.bytes : await decryptFile(stored.bytes, keys);
      if (asking.signal.aborted) {
        return;
      }
      if (bytes === null) {
        setLook({ state: "other" });
        return;
      }
      const medium = mediumOf(bytes);
      url.current = URL.createObjectURL(
        new Blob([bytes], { type: medium?.type ?? "application/octet-stream" }),
      );
      setLook({
        state: "open",
        url: url.current,
        size: bytes.length,
        medium,
        note: noteOn(stored.keptFor, reportId, { checked: keys !== null, fetched: fetch }),
      });
    } catch (error) {
      if (asking.signal.aborted) {
        return;
      }
      if (error instanceof ApiError && error.errcode === USIR_GOVERNANCE_MEDIA_NOT_HELD) {
        setLook({ state: "not_held" });
      } else {
        setLook(null);
        fail(error);
      }
    }
  };

  if (look === null) {
    return (
      <>
        <Failure text={failure} />
        <p class="actions">
          <button type="button" onClick={() => show(false)}>
            {F.show}
          </button>
        </p>
      </>
    );
  }
  return (
    <div class="look">
      {look.state === "loading" && <p class="state">{F.loading}</p>}
      {look.state === "not_held" && <p class="confirm">{F.notHeld(target.serverName)}</p>}
      {look.state === "other" && <p class="confirm">{F.other}</p>}
      {look.state === "open" && (
        <Opened look={look} target={target} encrypted={keys !== null} key={look.url} />
      )}
      <p class="actions">
        {look.state === "not_held" && (
          <button type="button" onClick={() => show(true)}>
            {F.fetch(target.serverName)}
          </button>
        )}
        <button type="button" onClick={close}>
          {look.state === "open" || look.state === "other" ? F.close : C.cancel}
        </button>
      </p>
    </div>
  );
}

function Opened({
  look,
  target,
  encrypted,
}: {
  look: Extract<Look, { state: "open" }>;
  target: MediaTarget;
  encrypted: boolean;
}) {
  /** The browser cannot show it, though its first bytes are those of its kind. */
  const [broken, setBroken] = useState(false);
  const { url, medium } = look;
  const refused = () => setBroken(true);
  const name = savedName(target, medium);
  return (
    <>
      {!broken && medium?.shows === "image" && <img src={url} alt={F.picture} onError={refused} />}
      {!broken && medium?.shows === "audio" && (
        // biome-ignore lint/a11y/useMediaCaption: nobody wrote captions for what was reported
        <audio src={url} controls onError={refused} />
      )}
      {!broken && medium?.shows === "video" && (
        // biome-ignore lint/a11y/useMediaCaption: as above
        <video src={url} controls onError={refused} />
      )}
      {broken && <p>{F.broken}</p>}
      {medium === null && <p>{encrypted ? F.unknown : F.unknownOrEncrypted}</p>}
      {look.note !== null && (
        <p class={look.note.doubtful ? "confirm" : "hint"}>{look.note.text}</p>
      )}
      <p>
        <a href={url} download={name}>
          {F.save(name)}
        </a>{" "}
        <span class="meta">{formatSize(look.size)}</span>
      </p>
      {medium === null && <p class="hint">{F.saveHint}</p>}
    </>
  );
}

type FileAction = "quarantine" | "delete";

/**
 * What an operator can do with one file. ``quarantined`` is null when the page does not
 * know (a file given by its address, or by a message): both are offered then.
 */
export function FileActions({
  api,
  onSessionEnded,
  target,
  reportId,
  onClose,
  keys,
  quarantined,
}: FileProps & { keys: Attachment["keys"]; quarantined: boolean | null }) {
  const [action, setAction] = useState<FileAction | null>(null);
  const [state, setState] = useState<boolean | null>(quarantined);
  const [deleted, setDeleted] = useState(false);
  const [done, setDone] = useState<string | null>(null);
  const { failure, fail, clear } = useFailure(onSessionEnded, mediaNotice);
  const path = pathOf(target);

  const run = async (method: "POST" | "DELETE", url: string, body: object | undefined) => {
    clear();
    setDone(null);
    try {
      await api.call<unknown>(method, url, body);
      return true;
    } catch (error) {
      fail(error);
      return false;
    }
  };

  const quarantine = async (note: string) => {
    if (await run("POST", `${path}/quarantine`, note === "" ? { v: 1 } : { v: 1, note })) {
      setAction(null);
      setState(true);
      setDone(M.quarantined);
    }
  };
  const release = async () => {
    if (await run("DELETE", `${path}/quarantine`, undefined)) {
      setState(false);
      setDone(M.unquarantined);
    }
  };
  const remove = async () => {
    if (await run("DELETE", path, undefined)) {
      setAction(null);
      setDeleted(true);
      setDone(M.deleted);
    }
  };

  return (
    <>
      {!deleted && keys !== "incomplete" && (
        <FileContent
          api={api}
          onSessionEnded={onSessionEnded}
          target={target}
          reportId={reportId}
          onClose={onClose}
          keys={keys}
        />
      )}
      {!deleted && keys === "incomplete" && <p>{F.incomplete}</p>}
      {state === true && done === null && <p class="flag">{M.quarantinedFlag}</p>}
      <Failure text={failure} />
      {done !== null && <p class="done">{done}</p>}
      {action === "quarantine" && (
        <NoteForm
          label={M.quarantine}
          initial=""
          onSubmit={quarantine}
          onCancel={() => setAction(null)}
        >
          <p class="hint">{M.quarantineHint}</p>
        </NoteForm>
      )}
      {action === "delete" && (
        <Confirm
          warning={M.deleteHint}
          label={M.confirmDelete}
          onConfirm={remove}
          onCancel={() => setAction(null)}
        />
      )}
      {action === null && !deleted && (
        <p class="actions">
          {state !== true && (
            <button type="button" onClick={() => setAction("quarantine")}>
              {M.quarantine}
            </button>
          )}
          {state !== false && <ActionButton label={M.unquarantine} onPress={release} />}
          <button type="button" onClick={() => setAction("delete")}>
            {M.delete}
          </button>
        </p>
      )}
    </>
  );
}
