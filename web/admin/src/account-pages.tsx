// SPDX-License-Identifier: AGPL-3.0-only
// The accounts page: look an account of this server up, list the suspended and the
// deactivated ones, suspend, lift a suspension and deactivate once the appeal period
// is over (admin-governance.yaml). Deactivating cannot be undone, so the operator
// types the account ID again, which the module also asks for (confirm_user_id). For an
// owner who forgot the login passphrase and has no logged-in device left, the operator
// can remove it (admin-auth.yaml), once sure that it is the owner who asks. An account that
// is looked up also shows what became of it before and its communities (subject.tsx).

import { useEffect, useState } from "preact/hooks";
import { type AdminApi, segment } from "./api.ts";
import { type Account, type AccountAnswer, type Listed, validUserId } from "./governance.ts";
import type { Go } from "./places.ts";
import {
  ACCOUNT_TEXT as A,
  ACCOUNT_STATES,
  ACCOUNT_TIERS,
  accountNotice,
  COMMON_TEXT as C,
  formatTime,
  loginGuardNotice,
} from "./strings.ts";
import { Before, Owned } from "./subject.tsx";
import { ToldForm, ToldNote, type Written } from "./told.tsx";
import { ConfirmForm, Failure, NoteForm, useFailure } from "./ui.tsx";

export interface AccountsPageProps {
  api: AdminApi;
  onNavigate: Go;
  onSessionEnded: () => void;
  /** The ID of an account to look up at once. */
  about?: string | undefined;
  /** The time the appeal periods are compared with; Date.now outside tests. */
  now?: () => number;
}

type ListState = "suspended" | "deactivated";

export function AccountsPage({
  api,
  onNavigate,
  onSessionEnded,
  about,
  now = Date.now,
}: AccountsPageProps) {
  const [draft, setDraft] = useState(about ?? "");
  const [problem, setProblem] = useState<string | null>(null);
  const [found, setFound] = useState<Account | null>(null);
  const lookup = useFailure(onSessionEnded, accountNotice);

  const [state, setState] = useState<ListState>("suspended");
  const [items, setItems] = useState<Account[] | null>(null);
  const [cursor, setCursor] = useState<string | null>(null);
  const [round, setRound] = useState(0);
  const listing = useFailure(onSessionEnded, accountNotice);

  const read = (from: string | null) => {
    const query = new URLSearchParams({ state });
    if (from !== null) {
      query.set("cursor", from);
    }
    return api.call<Listed<Account>>("GET", `/accounts?${query.toString()}`);
  };

  useEffect(() => {
    let cancelled = false;
    setItems(null);
    listing.clear();
    read(null).then(
      (page) => {
        if (!cancelled) {
          setItems(page.items);
          setCursor(page.next_cursor ?? null);
        }
      },
      (error: unknown) => {
        if (!cancelled) {
          setItems([]);
          listing.fail(error);
        }
      },
    );
    return () => {
      cancelled = true;
    };
  }, [api, state, round]);

  const more = async () => {
    if (cursor === null) {
      return;
    }
    try {
      const page = await read(cursor);
      setItems((current) => [...(current ?? []), ...page.items]);
      setCursor(page.next_cursor ?? null);
    } catch (error) {
      listing.fail(error);
    }
  };

  const find = async () => {
    const userId = draft.trim();
    lookup.clear();
    setFound(null);
    if (!validUserId(userId)) {
      setProblem(A.badUserId);
      return;
    }
    setProblem(null);
    try {
      setFound((await api.call<AccountAnswer>("GET", `/accounts/${segment(userId)}`)).account);
    } catch (error) {
      lookup.fail(error);
    }
  };

  useEffect(() => {
    if (about !== undefined) {
      void find();
    }
  }, []);

  const changed = (account: Account) => {
    setFound((current) => (current?.user_id === account.user_id ? account : current));
    setItems((current) =>
      (current ?? []).map((item) => (item.user_id === account.user_id ? account : item)),
    );
  };

  const entry = (account: Account, lookedUp = false) => (
    <AccountEntry
      key={account.user_id}
      account={account}
      details={lookedUp}
      api={api}
      onNavigate={onNavigate}
      onSessionEnded={onSessionEnded}
      onChanged={changed}
      now={now}
    />
  );

  return (
    <>
      <section>
        <h3>{A.lookup}</h3>
        <form
          class="add"
          onSubmit={(event) => {
            event.preventDefault();
            void find();
          }}
        >
          <label>
            {A.userIdLabel}{" "}
            <input
              value={draft}
              placeholder={A.userIdPlaceholder}
              autocomplete="off"
              spellcheck={false}
              onInput={(event) => setDraft((event.currentTarget as HTMLInputElement).value)}
            />
          </label>{" "}
          <button type="submit">{A.find}</button>
        </form>
        {problem !== null && (
          <p class="notice" role="alert">
            {problem}
          </p>
        )}
        <Failure text={lookup.failure} />
        {found !== null && <div class="found">{entry(found, true)}</div>}
      </section>
      <section>
        <p class="filters">
          <label>
            {A.list}{" "}
            <select
              value={state}
              onChange={(event) => setState(event.currentTarget.value as ListState)}
            >
              <option value="suspended">{A.suspendedList}</option>
              <option value="deactivated">{A.deactivatedList}</option>
            </select>
          </label>{" "}
          <button type="button" onClick={() => setRound(round + 1)}>
            {C.reload}
          </button>
        </p>
        <Failure text={listing.failure} />
        {items === null && <p class="state">{C.loading}</p>}
        {items !== null && items.length === 0 && listing.failure === null && <p>{C.empty}</p>}
        {items !== null && items.length > 0 && (
          <ul class="entries">
            {items.map((item) => (
              <li key={item.user_id}>{entry(item)}</li>
            ))}
          </ul>
        )}
        {cursor !== null && (
          <button type="button" onClick={more}>
            {C.more}
          </button>
        )}
      </section>
    </>
  );
}

type Action = "suspend" | "note" | "deactivate" | "guard";

function AccountEntry({
  account,
  details,
  api,
  onNavigate,
  onSessionEnded,
  onChanged,
  now,
}: {
  account: Account;
  /** Whether to begin with its communities and what became of it before. */
  details: boolean;
  api: AdminApi;
  onNavigate: Go;
  onSessionEnded: () => void;
  onChanged: (account: Account) => void;
  now: () => number;
}) {
  const [action, setAction] = useState<Action | null>(null);
  const [guardRemoved, setGuardRemoved] = useState(false);
  const [detailed, setDetailed] = useState(details);
  /** What was done to it, by this page too, is read again after each action. */
  const [round, setRound] = useState(0);
  const { failure, fail, clear } = useFailure(onSessionEnded, accountNotice);
  const guard = useFailure(onSessionEnded, loginGuardNotice);
  const path = `/accounts/${segment(account.user_id)}`;

  const clearGuard = () => {
    guard.clear();
    setGuardRemoved(false);
  };
  const open = (next: Action) => {
    clearGuard();
    setAction(next);
  };

  const run = async (method: "PUT" | "DELETE" | "POST", url: string, body?: object) => {
    clear();
    clearGuard();
    try {
      onChanged((await api.call<AccountAnswer>(method, url, body)).account);
      setAction(null);
      setRound(round + 1);
    } catch (error) {
      fail(error);
    }
  };

  const withNote = (note: string): { v: 1; note?: string } =>
    note === "" ? { v: 1 } : { v: 1, note };

  /** For an account that is suspended already, only what is written about it changes. */
  const suspend = (written: Written) => run("PUT", `${path}/suspension`, written);

  const removeGuard = async (note: string) => {
    guard.clear();
    try {
      await api.call("DELETE", `${path}/login_guard`, withNote(note));
      setGuardRemoved(true);
      setAction(null);
      setRound(round + 1);
    } catch (error) {
      guard.fail(error);
    }
  };
  const guardButton = (
    <button type="button" onClick={() => open("guard")}>
      {A.removeGuard}
    </button>
  );

  const inAppeal = account.appeal_until_ts !== undefined && now() < account.appeal_until_ts;
  return (
    <article class="entry">
      <h3>{account.user_id}</h3>
      <p class="meta">
        <strong>{ACCOUNT_STATES[account.state]}</strong>
        {` · ${ACCOUNT_TIERS[account.tier]}`}
        {account.created_ts !== undefined && ` · ${A.created(formatTime(account.created_ts))}`}
        {account.suspended_ts !== undefined &&
          ` · ${A.suspendedAt(formatTime(account.suspended_ts))}`}
        {account.appeal_until_ts !== undefined &&
          ` · ${A.appealUntil(formatTime(account.appeal_until_ts))}`}
        {account.deactivated_ts !== undefined &&
          ` · ${A.deactivatedAt(formatTime(account.deactivated_ts))}`}
        {account.tier_upgrade_ts !== undefined &&
          ` · ${A.tierUpgrade(formatTime(account.tier_upgrade_ts))}`}
      </p>
      {(account.state === "suspended" || account.told !== undefined) && (
        <ToldNote about="account" told={account.told ?? {}} />
      )}
      {account.note !== undefined && <p class="note">{C.note(account.note)}</p>}
      {detailed ? (
        <>
          <Before
            subject={account.user_id}
            here={account.user_id}
            round={round}
            api={api}
            onNavigate={onNavigate}
            onSessionEnded={onSessionEnded}
          />
          {account.state !== "deactivated" && (
            <Owned
              userId={account.user_id}
              api={api}
              onNavigate={onNavigate}
              onSessionEnded={onSessionEnded}
            />
          )}
        </>
      ) : (
        <p class="actions">
          <button type="button" onClick={() => setDetailed(true)}>
            {A.details}
          </button>
        </p>
      )}
      <Failure text={failure} />
      <Failure text={guard.failure} />
      {guardRemoved && <p class="state">{A.guardRemoved}</p>}
      {action === "suspend" && (
        <ToldForm
          about="account"
          label={A.suspend}
          written={account}
          onSubmit={suspend}
          onCancel={() => setAction(null)}
        >
          <Hints of={A.suspendHints} />
        </ToldForm>
      )}
      {action === "note" && (
        <ToldForm
          about="account"
          label={C.confirm}
          written={account}
          onSubmit={suspend}
          onCancel={() => setAction(null)}
        />
      )}
      {action === "deactivate" && (
        <ConfirmForm
          warning={A.deactivateHint}
          expected={account.user_id}
          prompt={A.confirmUserId(account.user_id)}
          label={A.deactivate}
          onSubmit={(note) =>
            run("POST", `${path}/deactivation`, {
              ...withNote(note),
              confirm_user_id: account.user_id,
            })
          }
          onCancel={() => setAction(null)}
        />
      )}
      {action === "guard" && (
        <NoteForm
          label={A.removeGuard}
          initial=""
          onSubmit={removeGuard}
          onCancel={() => setAction(null)}
        >
          <Hints of={A.guardHints} />
        </NoteForm>
      )}
      {action === null && account.state === "active" && (
        <p class="actions">
          <button type="button" onClick={() => open("suspend")}>
            {A.suspend}
          </button>
          {guardButton}
        </p>
      )}
      {action === null && account.state === "suspended" && (
        <>
          <p class="actions">
            <button type="button" onClick={() => run("DELETE", `${path}/suspension`)}>
              {A.unsuspend}
            </button>
            <button type="button" onClick={() => open("note")}>
              {A.editNote}
            </button>
            <button type="button" disabled={inAppeal} onClick={() => open("deactivate")}>
              {A.deactivate}
            </button>
            {guardButton}
          </p>
          {inAppeal && account.appeal_until_ts !== undefined && (
            <p class="hint">{A.inAppeal(formatTime(account.appeal_until_ts))}</p>
          )}
        </>
      )}
      {account.state === "deactivated" && <p class="hint">{A.final}</p>}
    </article>
  );
}

function Hints({ of }: { of: readonly string[] }) {
  return (
    <>
      {of.map((hint) => (
        <p class="hint" key={hint}>
          {hint}
        </p>
      ))}
    </>
  );
}
