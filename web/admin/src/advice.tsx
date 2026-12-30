// SPDX-License-Identifier: AGPL-3.0-only
// What to look at first and what to do about a report, by the reason that it was made for:
// whoever runs a server may never have dealt with one. It says the same as the rules of use,
// the child safety standards and the page about suspended accounts of the official website
// (web/site/content/*/rules.md, child-safety.md, appeals.md), for a server of anybody's. The
// guide to running a server, which the pages with reports link to, has the rest.

import { serverOf } from "./governance.ts";
import { isReason, type Report } from "./reports.ts";
import { ADVICE_TEXT as A, reasonLabel } from "./strings.ts";

/** About a report that nobody has dealt with yet. */
export function ReportAdvice({ report }: { report: Report }) {
  const { target, evidence_count, verified_here_count = 0 } = report;
  return (
    <Advice
      reason={report.reason}
      act={A.reasons[wordOf(report.reason)].act}
      more={[
        target.kind === "community"
          ? isElsewhere(report, target.community.server_name) &&
            A.communityElsewhere(target.community.server_name)
          : isElsewhere(report, serverOf(target.user_id))
            ? A.accountElsewhere(serverOf(target.user_id))
            : A.privateChat,
        evidence_count > 0 && verified_here_count === 0 && A.unconfirmed,
      ]}
    />
  );
}

/** Another server hands a report over only to the ``server`` of what was reported. */
function isElsewhere({ origin, from_server }: Report, server: string): boolean {
  return origin === "local" && server !== from_server;
}

/** About a report on a community in the directory, which can only take it off. */
export function ListingAdvice({ reason }: { reason: string }) {
  return <Advice reason={reason} act={A.listing} more={[reason === "minors" && A.minorsListing]} />;
}

function Advice({
  reason,
  act,
  more,
}: {
  reason: string;
  act: string;
  more: readonly (string | false)[];
}) {
  return (
    // What not to do with evidence of this has to be read before looking at it.
    <details class="advice" open={reason === "minors"}>
      <summary>{A.summary(reasonLabel(reason))}</summary>
      <dl>
        <dt>{A.look}</dt>
        <dd>{A.reasons[wordOf(reason)].look}</dd>
        <dt>{A.act}</dt>
        <dd>
          <p>{act}</p>
          {more.map((line) => line !== false && <p key={line}>{line}</p>)}
        </dd>
      </dl>
    </details>
  );
}

/** A reason that only a later version has is "other" here, as reasonLabel has it. */
function wordOf(reason: string) {
  return isReason(reason) ? reason : "other";
}
