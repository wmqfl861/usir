// SPDX-License-Identifier: AGPL-3.0-only
// Who is logged in to this backend (admin-auth.yaml, listAdminSessions), on the first page,
// so that a login nobody knows of is seen; and the button that ends every one of them
// (endAdminSessions). The operator's own ends as well, because it may be the one that
// somebody else has.

import { useState } from "preact/hooks";
import type { AdminApi } from "./api.ts";
import { endAllSessions, type OpenSessions } from "./session.ts";
import {
  adminNotice,
  COMMON_TEXT as C,
  formatTime,
  LOGINS_TEXT as L,
  OVERVIEW_TEXT as O,
} from "./strings.ts";
import { Confirm, Failure, type Read, useFailure } from "./ui.tsx";

export function Logins({
  api,
  read,
  onAllEnded,
  onSessionEnded,
}: {
  api: AdminApi;
  read: Read<OpenSessions>;
  onAllEnded: () => void;
  onSessionEnded: () => void;
}) {
  const [asking, setAsking] = useState(false);
  const { failure, fail, clear } = useFailure(onSessionEnded, adminNotice);

  const endAll = async () => {
    clear();
    try {
      await endAllSessions(api);
    } catch (error) {
      fail(error);
      return;
    }
    onAllEnded();
  };

  return (
    <section class="logins">
      <h3>{L.title}</h3>
      {read === null && <p class="state">{C.loading}</p>}
      {read !== null && "failed" in read && <p>{O.unavailable}</p>}
      {read !== null && "value" in read && (
        <ul>
          {read.value.items.map(({ actor, created_ts, expires_ts, current }) => (
            <li key={`${actor} ${created_ts} ${expires_ts}`}>
              {L.line(actor, formatTime(created_ts), formatTime(expires_ts))}
              {current && <strong>{L.own}</strong>}
            </li>
          ))}
        </ul>
      )}
      <p class="hint">{L.hint}</p>
      <Failure text={failure} />
      {asking ? (
        <Confirm
          warning={L.warning}
          label={L.confirm}
          onConfirm={endAll}
          onCancel={() => setAsking(false)}
        />
      ) : (
        <p class="actions">
          <button type="button" onClick={() => setAsking(true)}>
            {L.end}
          </button>
        </p>
      )}
    </section>
  );
}
