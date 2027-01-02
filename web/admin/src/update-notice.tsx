// SPDX-License-Identifier: AGPL-3.0-only
// The version of the server (updates.ts): a notice that stays on every page while a
// security update is missing, and a section of the overview that says it either way.
// Neither can upgrade: that is a command on the server itself.

import { COMMON_TEXT as C, formatTime, OVERVIEW_TEXT as O, UPDATE_TEXT as U } from "./strings.ts";
import type { Read } from "./ui.tsx";
import type { Updates } from "./updates.ts";

/** The server asks once a day, and every six hours while it gets no answer. */
export const STALE_MS = 3 * 24 * 60 * 60 * 1000;

export function UpdateNotice({ updates }: { updates: Read<Updates> }) {
  if (updates === null || "failed" in updates || updates.value.newer?.security !== true) {
    return null;
  }
  const { release, newer } = updates.value;
  return (
    <section class="notice update" aria-label={U.missing}>
      <p role="alert">
        <strong>{U.missing}</strong> {U.missingWhy(release, newer.release, newer.date)}
      </p>
      <Upgrade />
      <Releases />
    </section>
  );
}

/** `now`: by the server's clock, as the time it looked last. */
export function ServerVersion({ updates, now }: { updates: Read<Updates>; now: number }) {
  return (
    <section class="version">
      <h3>{U.title}</h3>
      {updates === null && <p class="state">{C.loading}</p>}
      {updates !== null && "failed" in updates && <p>{O.unavailable}</p>}
      {updates !== null && "value" in updates && (
        <>
          <p>{U.installed(updates.value.release, updates.value.date)}</p>
          <p>{newest(updates.value, now)}</p>
          {updates.value.newer?.security === false && <Upgrade />}
        </>
      )}
      <Releases />
    </section>
  );
}

function newest({ checking, checked_ts, newer }: Updates, now: number): string {
  if (newer !== undefined) {
    return newer.security ? U.insecure : U.newer(newer.release, newer.date);
  }
  if (!checking) {
    return U.unwatched;
  }
  if (checked_ts === undefined) {
    return U.unknown;
  }
  const checked = formatTime(checked_ts);
  return now - checked_ts > STALE_MS ? U.stale(checked) : U.newest(checked);
}

function Upgrade() {
  return (
    <details class="upgrade">
      <summary>{U.how}</summary>
      <p>{U.run}</p>
      <pre>{U.command}</pre>
      <p>{U.runHint}</p>
    </details>
  );
}

function Releases() {
  return (
    <p>
      <a href={U.releasesUrl} target="_blank" rel="noreferrer">
        {U.releases}
      </a>
    </p>
  );
}
