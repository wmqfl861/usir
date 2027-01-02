// SPDX-License-Identifier: AGPL-3.0-only
// The invite codes page (admin-auth.yaml, WP1): whether registering needs a code, issuing
// one with an optional number of uses and expiry, and the list of all codes, where a code
// can be revoked. Registrations already made with a code stay.

import { useState } from "preact/hooks";
import { type AdminApi, segment } from "./api.ts";
import {
  INVITE_REQUIRED,
  type InviteCode,
  type InvitePage,
  inviteState,
  MAX_INVITE_USES,
} from "./config.ts";
import { ConfigEditor } from "./config-pages.tsx";
import { Entries, Reload, useLongList } from "./long-list.tsx";
import { formatTime, INVITE_TEXT as I, INVITE_STATES, inviteNotice } from "./strings.ts";
import { Confirm, Failure, useFailure } from "./ui.tsx";

export interface InvitesPageProps {
  api: AdminApi;
  onSessionEnded: () => void;
  /** The time expiries are compared with; Date.now outside tests. */
  now?: () => number;
}

export function InvitesPage({ api, onSessionEnded, now = Date.now }: InvitesPageProps) {
  const list = useLongList({
    read: (from) => {
      const query = from === null ? "" : `?${new URLSearchParams({ cursor: from }).toString()}`;
      return api.call<InvitePage>("GET", `/invite_codes${query}`);
    },
    of: [api],
    keyOf: (invite) => invite.code,
    onSessionEnded,
    noticeOf: inviteNotice,
  });

  /** The list is ordered by code: a new one goes where it belongs among those read. */
  const issued = (invite: InviteCode) =>
    list.change((items, whole) => {
      const at = items.findIndex((item) => item.code > invite.code);
      if (at === -1) {
        // Past the codes read so far: the next pages bring it, unless this was the last.
        return whole ? [...items, invite] : items;
      }
      return [...items.slice(0, at), invite, ...items.slice(at)];
    });
  const changed = (invite: InviteCode) =>
    list.change((items) => items.map((item) => (item.code === invite.code ? invite : item)));

  return (
    <>
      <section>
        <h3>{I.required}</h3>
        <ConfigEditor api={api} onSessionEnded={onSessionEnded} keys={[INVITE_REQUIRED]} />
      </section>
      <IssueInvite api={api} onSessionEnded={onSessionEnded} onIssued={issued} now={now} />
      <section>
        <h3>{I.list}</h3>
        <p class="hint">{I.listHint}</p>
        <p class="filters">
          <Reload list={list} />
        </p>
        <Entries list={list}>
          {(item) => (
            <InviteEntry
              invite={item}
              api={api}
              onSessionEnded={onSessionEnded}
              onChanged={changed}
              now={now}
            />
          )}
        </Entries>
      </section>
    </>
  );
}

function IssueInvite({
  api,
  onSessionEnded,
  onIssued,
  now,
}: {
  api: AdminApi;
  onSessionEnded: () => void;
  onIssued: (invite: InviteCode) => void;
  now: () => number;
}) {
  const [uses, setUses] = useState("");
  const [expires, setExpires] = useState("");
  const [problem, setProblem] = useState<string | null>(null);
  const [issued, setIssued] = useState<InviteCode | null>(null);
  const [busy, setBusy] = useState(false);
  const { failure, fail, clear } = useFailure(onSessionEnded, inviteNotice);

  const issue = async () => {
    clear();
    setIssued(null);
    const body: { v: 1; max_uses?: number; expires_ts?: number } = { v: 1 };
    const count = uses.trim();
    if (count !== "") {
      const n = /^\d+$/.test(count) ? Number(count) : Number.NaN;
      if (!Number.isSafeInteger(n) || n < 1 || n > MAX_INVITE_USES) {
        setProblem(I.badUses);
        return;
      }
      body.max_uses = n;
    }
    if (expires !== "") {
      // A datetime-local value, read in the operator's time zone.
      const ts = new Date(expires).getTime();
      if (!Number.isFinite(ts) || ts <= now()) {
        setProblem(I.badExpiry);
        return;
      }
      body.expires_ts = ts;
    }
    setProblem(null);
    setBusy(true);
    try {
      const invite = await api.call<InviteCode>("POST", "/invite_codes", body);
      setIssued(invite);
      onIssued(invite);
      setUses("");
      setExpires("");
    } catch (error) {
      fail(error);
    } finally {
      setBusy(false);
    }
  };

  return (
    <section>
      <h3>{I.create}</h3>
      <form
        class="note-form"
        onSubmit={(event) => {
          event.preventDefault();
          void issue();
        }}
      >
        <label>
          {I.maxUses}
          <input
            inputMode="numeric"
            autocomplete="off"
            value={uses}
            onInput={(event) => setUses((event.currentTarget as HTMLInputElement).value)}
          />
        </label>
        <label>
          {I.expires}
          <input
            type="datetime-local"
            value={expires}
            onInput={(event) => setExpires((event.currentTarget as HTMLInputElement).value)}
          />
        </label>
        <p class="actions">
          <button type="submit" disabled={busy}>
            {I.issue}
          </button>
        </p>
      </form>
      {problem !== null && (
        <p class="notice" role="alert">
          {problem}
        </p>
      )}
      <Failure text={failure} />
      {issued !== null && (
        <div class="issued">
          <p>
            {I.issued}
            <code class="code">{issued.code}</code>
          </p>
          <p class="hint">{I.issuedHint}</p>
        </div>
      )}
    </section>
  );
}

function InviteEntry({
  invite,
  api,
  onSessionEnded,
  onChanged,
  now,
}: {
  invite: InviteCode;
  api: AdminApi;
  onSessionEnded: () => void;
  onChanged: (invite: InviteCode) => void;
  now: () => number;
}) {
  const [confirming, setConfirming] = useState(false);
  const { failure, fail, clear } = useFailure(onSessionEnded, inviteNotice);
  const state = inviteState(invite, now());

  const revoke = async () => {
    clear();
    try {
      await api.call<unknown>("DELETE", `/invite_codes/${segment(invite.code)}`);
      setConfirming(false);
      onChanged({ ...invite, revoked: true });
    } catch (error) {
      fail(error);
    }
  };

  return (
    <article class="entry">
      <h3>
        <code class="code">{invite.code}</code>
      </h3>
      <p class="meta">
        <strong>{INVITE_STATES[state]}</strong>
        {` · ${invite.max_uses === undefined ? I.uses(invite.uses) : I.usesOf(invite.uses, invite.max_uses)}`}
        {invite.expires_ts !== undefined && ` · ${I.expiresAt(formatTime(invite.expires_ts))}`}
        {` · ${I.createdAt(formatTime(invite.created_ts))}`}
      </p>
      <Failure text={failure} />
      {confirming && (
        <Confirm
          warning={I.revokeHint}
          label={I.revoke}
          onConfirm={revoke}
          onCancel={() => setConfirming(false)}
        />
      )}
      {!confirming && state !== "revoked" && (
        <p class="actions">
          <button type="button" onClick={() => setConfirming(true)}>
            {I.revoke}
          </button>
        </p>
      )}
    </article>
  );
}
