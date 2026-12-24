// SPDX-License-Identifier: AGPL-3.0-only
// What stops a server some day unless somebody looks after it: a full disk, backups that
// fail, a certificate that was not renewed (admin-governance.yaml, getServerCondition).
// What needs the operator now is the first thing on the first page, with what to do about
// it; a section further down says how each of them is. Nothing of it can be put right from
// here: that takes commands on the server itself. A server that install.sh did not set up
// does not watch them, and nothing is shown.

import type { ComponentChildren } from "preact";
import type { ServerCondition } from "./governance.ts";
import { formatSize, formatTime, OVERVIEW_TEXT as O, CONDITION_TEXT as T } from "./strings.ts";
import type { Read } from "./ui.tsx";

export function ConditionNotice({ read }: { read: Read<ServerCondition> }) {
  if (read === null || "failed" in read || read.value.needs.length === 0) {
    return null;
  }
  const { needs, disk, backup, certificates = [] } = read.value;
  const left = disk && T.disk(formatSize(disk.free_bytes), formatSize(disk.total_bytes));
  return (
    <section class="notice condition" aria-label={T.needs}>
      <h3>{T.needs}</h3>
      {needs.map((need) => {
        switch (need) {
          case "disk_full":
          case "disk_low":
            return (
              <div key={need} data-need={need}>
                <p>
                  <strong>{need === "disk_full" ? T.diskFull : T.diskLow}</strong> {left}
                </p>
                <p>{need === "disk_full" ? T.diskFullWhy : T.diskLowWhy}</p>
                <Steps run={T.diskRun} command={T.diskCommand} hint={T.diskHint} />
              </div>
            );
          case "certificate_late":
            return (
              <div key={need} data-need={need}>
                <p>
                  <strong>{T.certificateLate}</strong> {T.certificateWhy}
                </p>
                <ul>
                  {certificates
                    .filter(({ late }) => late)
                    .map(({ name, expires_ts }) => (
                      <li key={name}>{T.expires(name, formatTime(expires_ts))}</li>
                    ))}
                </ul>
                <Steps run={T.certificateRun} command={T.certificateCommand} />
              </div>
            );
          case "backup_late":
            return (
              <div key={need} data-need={need}>
                <p>
                  <strong>{T.backupLate}</strong> {lastBackup(backup)}
                </p>
                <p>{T.backupWhy}</p>
                <Steps run={T.backupRun} command={T.backupCommand} hint={T.backupHint}>
                  <p>{T.backupDaily}</p>
                  <pre>{T.backupCron}</pre>
                </Steps>
              </div>
            );
          default:
            return (
              <p key={need} data-need={need}>
                {need}
              </p>
            );
        }
      })}
    </section>
  );
}

/** How the disk, the backups and the certificates are, whether or not one needs somebody. */
export function ConditionSection({ read }: { read: Read<ServerCondition> }) {
  if (read === null || ("value" in read && read.value.backup === undefined)) {
    return null;
  }
  return (
    <section class="condition">
      <h3>{T.title}</h3>
      {"failed" in read ? <p>{O.unavailable}</p> : <Facts condition={read.value} />}
    </section>
  );
}

function Facts({ condition: { disk, backup, certificates = [] } }: { condition: ServerCondition }) {
  return (
    <>
      <ul>
        {disk !== undefined && (
          <li>{T.disk(formatSize(disk.free_bytes), formatSize(disk.total_bytes))}</li>
        )}
        <li>
          {lastBackup(backup)}
          {backup?.days === 0 && <> {T.backupUnwatched}</>}
        </li>
        {certificates.map(({ name, expires_ts, late }) => (
          <li key={name}>{(late ? T.notRenewed : T.certificate)(name, formatTime(expires_ts))}</li>
        ))}
      </ul>
      <p class="hint">{T.hint}</p>
    </>
  );
}

function lastBackup(backup: ServerCondition["backup"]): string {
  return backup?.made_ts === undefined ? T.backupNever : T.backup(formatTime(backup.made_ts));
}

function Steps({
  run,
  command,
  hint,
  children,
}: {
  run: string;
  command: string;
  hint?: string;
  children?: ComponentChildren;
}) {
  return (
    <details class="steps">
      <summary>{T.how}</summary>
      <p>{run}</p>
      <pre>{command}</pre>
      {children}
      {hint !== undefined && <p>{hint}</p>}
    </details>
  );
}
