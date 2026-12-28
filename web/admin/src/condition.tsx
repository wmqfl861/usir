// SPDX-License-Identifier: AGPL-3.0-only
// What stops a server some day unless somebody looks after it: a full disk, backups that
// fail, a certificate that was not renewed, codes that no longer go out by email or SMS
// (admin-governance.yaml, getServerCondition). What needs the operator now is the first thing
// on the first page, with what to do about it; two sections further down say how each of them
// is. Little of it can be put right from here: that takes commands on the server itself. A
// server that install.sh did not set up watches the codes only, and nothing is shown about
// the rest.

import type { ComponentChildren } from "preact";
import type { Sending, ServerCondition } from "./governance.ts";
import {
  CODES_TEXT as C,
  formatSize,
  formatTime,
  OVERVIEW_TEXT as O,
  CONDITION_TEXT as T,
} from "./strings.ts";
import type { Read } from "./ui.tsx";

/** So many recipients that were refused in a row are worth a line. */
const MANY_REFUSED = 3;

export function ConditionNotice({ read }: { read: Read<ServerCondition> }) {
  if (read === null || "failed" in read || read.value.needs.length === 0) {
    return null;
  }
  const { needs, disk, backup, certificates = [], mail, sms } = read.value;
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
          case "mail_failing":
            return (
              <div key={need} data-need={need}>
                <p>
                  <strong>{C.mailFailing}</strong> {failing(mail, C.mailSteps)}
                </p>
                <p>{C.mailFailingWhy}</p>
                <Steps run={C.mailRun} command={C.mailCommand}>
                  <p>{C.mailChange}</p>
                  <pre>{C.mailChangeCommand}</pre>
                  <p>{C.mailTry}</p>
                  <pre>{C.mailTryCommand}</pre>
                </Steps>
              </div>
            );
          case "sms_failing":
            return (
              <div key={need} data-need={need}>
                <p>
                  <strong>{C.smsFailing}</strong> {failing(sms, C.smsSteps)}
                </p>
                <p>{C.smsFailingWhy}</p>
                <Steps run={C.smsRun} command={C.smsCommand} hint={C.smsHint} />
              </div>
            );
          case "sms_spent":
            return (
              <div key={need} data-need={need}>
                <p>
                  <strong>{C.smsSpent}</strong> {sms && C.smsSpentWhy(sms.daily_budget)}
                </p>
                <p>{C.smsSpentHow}</p>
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
                  <pre>{T.backupDailyCommand}</pre>
                </Steps>
              </div>
            );
          case "copy_late":
            return (
              <div key={need} data-need={need}>
                <p>
                  <strong>{T.copyLate}</strong> {lastCopy(backup)}
                </p>
                <p>{T.copyWhy}</p>
                <Steps run={T.copyRun} command={T.copyCommand}>
                  <p>{T.copyChange}</p>
                  <pre>{T.copyChangeCommand}</pre>
                  <p>{T.copyAgain}</p>
                  <pre>{T.copyAgainCommand}</pre>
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

/** Whether codes go out by email and SMS. Where nothing of the condition can be read, the
 * section about the disk says so. */
export function CodesSection({ read }: { read: Read<ServerCondition> }) {
  if (read === null || "failed" in read) {
    return null;
  }
  const { mail, sms } = read.value;
  if (mail === undefined && sms === undefined) {
    return null;
  }
  return (
    <section class="codes">
      <h3>{C.title}</h3>
      <ul>
        {mail !== undefined && (
          <li>{C.mail(going(mail, C.mailWorks, C.mailUntried, C.mailSteps))}</li>
        )}
        {sms !== undefined && (
          <li>
            {C.sms(
              sms.daily_budget === 0
                ? C.smsOff
                : `${going(sms, C.smsWorks, C.smsUntried, C.smsSteps)} ${C.smsDay(sms.used_today, sms.daily_budget)}`,
            )}
          </li>
        )}
      </ul>
      <p class="hint">{C.hint}</p>
    </section>
  );
}

/** What to say about each step that failed, given how. */
type StepTexts = Readonly<Record<string, (detail: string) => string>>;

function going(
  sending: Sending,
  works: (time: string) => string,
  untried: string,
  steps: StepTexts,
): string {
  const { worked_ts, failure, refused } = sending;
  const now =
    failure !== undefined
      ? failing(sending, steps)
      : worked_ts === undefined
        ? untried
        : works(formatTime(worked_ts));
  return refused < MANY_REFUSED ? now : `${now} ${C.refused(refused)}`;
}

/** Since when none have gone out, and what became of the last one. */
function failing(sending: Sending | undefined, steps: StepTexts): string {
  if (sending?.failure === undefined) {
    return "";
  }
  const { step, detail, since_ts, count } = sending.failure;
  const said = steps[step]?.(detail) ?? `${step} (${detail})`;
  return `${C.failure(formatTime(since_ts), count)} ${said}`;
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
          {backup?.copy !== undefined && <> {lastCopy(backup)}</>}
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

function lastCopy(backup: ServerCondition["backup"]): string {
  const made_ts = backup?.copy?.made_ts;
  return made_ts === undefined ? T.copyNever : T.copy(formatTime(made_ts));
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
