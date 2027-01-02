// SPDX-License-Identifier: AGPL-3.0-only
// What stops a server some day unless somebody looks after it: a full disk, backups that
// fail, a certificate that was not renewed, codes that no longer go out by email or SMS, keys
// of Google or Apple that it cannot get, phones that nothing wakes any more, other servers, a
// relay or a directory that it does not reach (connections.tsx)
// (admin-governance.yaml, getServerCondition). What needs the operator now is the first thing
// on the first page, with what to do about it; the sections further down say how each of them
// is. Little of it can be put right from here: that takes commands on the server itself. A
// server that install.sh did not set up watches neither the disk, the backups and the
// certificates nor the relay, and nothing is shown about them. What no server can tell by
// itself is that its clock is wrong: this page compares it with the operator's computer.

import type { JSX } from "preact";
import type { AdminApi } from "./api.ts";
import { failing, Steps, type StepTexts } from "./condition-parts.tsx";
import { DirectoryFailing, RelayFailing, ServersFailing } from "./connections.tsx";
import type { Reminders, Sending, ServerCondition, SigningKeys } from "./governance.ts";
import {
  CODES_TEXT as C,
  formatSize,
  formatTime,
  OIDC_TEXT as K,
  OVERVIEW_TEXT as O,
  PUSH_TEXT as P,
  sentences,
  CONDITION_TEXT as T,
} from "./strings.ts";
import type { Read } from "./ui.tsx";

/** So many recipients that were refused in a row are worth a line. */
const MANY_REFUSED = 3;

const PROVIDERS: Readonly<Record<string, string>> = { google: "Google", apple: "Apple" };

/** From how far apart on two clocks are worth a line. */
export const CLOCKS_APART_MS = 5 * 60_000;

/** That the server's clock and this computer's do not agree, with what each of them says: one
 * is wrong, and the operator can tell which. */
export function ClockNotice({ api }: { api: AdminApi }) {
  if (Math.abs(api.ahead) < CLOCKS_APART_MS) {
    return null;
  }
  return (
    <section class="notice condition" aria-label={T.clocks}>
      <h3>{T.clocks}</h3>
      <p>{T.clocksSay(formatTime(api.now()), formatTime(Date.now()))}</p>
      <p>{T.clocksWhy}</p>
      <Steps run={T.clockRun} command={T.clockCommand} hint={T.clockHint} />
    </section>
  );
}

/** `retry`: the button that has the server try others again (TryAgain). */
export function ConditionNotice({
  read,
  retry,
}: {
  read: Read<ServerCondition>;
  retry: JSX.Element;
}) {
  if (read === null || "failed" in read || read.value.needs.length === 0) {
    return null;
  }
  const { needs, disk, backup, certificates = [], mail, sms, oidc = [], push } = read.value;
  const { servers, relay, directory } = read.value;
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
          case "oidc_failing":
            return (
              <div key={need} data-need={need}>
                <p>
                  <strong>{K.failing}</strong> {K.failingWhy}
                </p>
                <ul>
                  {oidc
                    .filter(({ failing }) => failing)
                    .map((keys) => (
                      <li key={keys.provider}>{fetching(keys)}</li>
                    ))}
                </ul>
                <Steps run={K.run} command={K.command}>
                  <p>{K.off}</p>
                  <pre>{K.offCommand}</pre>
                </Steps>
              </div>
            );
          case "servers_failing":
            return (
              <div key={need} data-need={need}>
                <ServersFailing servers={servers} retry={retry} />
              </div>
            );
          case "relay_failing":
            return (
              <div key={need} data-need={need}>
                <RelayFailing relay={relay} />
              </div>
            );
          case "directory_failing":
            return (
              <div key={need} data-need={need}>
                <DirectoryFailing directory={directory} />
              </div>
            );
          case "push_failing": {
            const gateway = push?.gateway ?? "";
            const asleep = (push?.phones ?? []).filter(({ failing }) => failing);
            const cutOff = asleep.some(({ answer }) =>
              ["silent", "not_gateway"].includes(answer?.said ?? ""),
            );
            return (
              <div key={need} data-need={need}>
                <p>
                  <strong>{P.failing}</strong> {P.failingWhy(gateway)}
                </p>
                <ul>
                  {asleep.map((phones) => (
                    <li key={phones.kind}>{waking(phones)}</li>
                  ))}
                </ul>
                {push?.ours ? (
                  <Steps run={P.ours} command={P.command} hint={P.tell}>
                    <pre>{P.logCommand}</pre>
                  </Steps>
                ) : (
                  <>
                    <p>{sentences(cutOff ? T.cutOff(gateway) : T.behind, T.again)}</p>
                    <p>{P.tell}</p>
                  </>
                )}
              </div>
            );
          }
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
                : sentences(
                    going(sms, C.smsWorks, C.smsUntried, C.smsSteps),
                    C.smsDay(sms.used_today, sms.daily_budget),
                  ),
            )}
          </li>
        )}
      </ul>
      <p class="hint">{C.hint}</p>
    </section>
  );
}

/** Whether the server gets the keys of Google and Apple, where people log in with these. */
export function KeysSection({ read }: { read: Read<ServerCondition> }) {
  if (read === null || "failed" in read || read.value.oidc === undefined) {
    return null;
  }
  return (
    <section class="keys">
      <h3>{K.title}</h3>
      <ul>
        {read.value.oidc.map((keys) => (
          <li key={keys.provider}>{fetching(keys)}</li>
        ))}
      </ul>
      <p class="hint">{K.hint}</p>
    </section>
  );
}

/** Whether the phones hear of new messages, where there are any that the push gateway wakes. */
export function RemindersSection({ read }: { read: Read<ServerCondition> }) {
  if (read === null || "failed" in read || read.value.push === undefined) {
    return null;
  }
  const { gateway, ours, phones } = read.value.push;
  return (
    <section class="reminders">
      <h3>{P.title}</h3>
      <ul>
        {phones.map((some) => (
          <li key={some.kind}>{waking(some)}</li>
        ))}
      </ul>
      <p class="hint">{P.hint(gateway, ours)}</p>
    </section>
  );
}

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
  return sentences(now, refused >= MANY_REFUSED && C.refused(refused));
}

/** Whether the keys of a provider come in and, if they do not, until when people can still log in. */
function fetching(keys: SigningKeys): string {
  const { provider, host, fetched_ts, serve_until_ts, failure } = keys;
  const name = PROVIDERS[provider] ?? provider;
  if (failure === undefined) {
    return K.line(name, fetched_ts === undefined ? K.untried : K.works(formatTime(fetched_ts)));
  }
  const { connect, message } = K.steps;
  const how = failing(keys, {
    connect: (detail) => connect(host, detail),
    message: (detail) => message(host, detail),
  });
  const left =
    serve_until_ts === undefined ? K.none(name) : K.until(name, formatTime(serve_until_ts));
  return K.line(name, sentences(how, left));
}

/** When something last woke such a phone or, if nothing does, since when and why. */
function waking({ kind, people, worked_ts, since_ts, waiting, answer }: Reminders): string {
  const last = worked_ts === undefined ? P.untried : P.works(formatTime(worked_ts));
  const now =
    since_ts === undefined
      ? last
      : sentences(
          P.waiting(formatTime(since_ts), waiting),
          answer !== undefined && P.answers[answer.said](answer.detail ?? ""),
        );
  return P.line(P.kinds[kind] ?? kind, people, now);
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
