// SPDX-License-Identifier: AGPL-3.0-only
// What an operator sees of a community or an account before they decide about it
// (admin-governance.yaml): which community an ID stands for, which ones an account owns, how
// often it was reported and what was done to it before. Each leads to the page that has more
// of it. Names and descriptions are the words of whoever owns the community (foreign.tsx).

import { type AdminApi, segment } from "./api.ts";
import { Foreign } from "./foreign.tsx";
import type { Action, KnownCommunity, Listed } from "./governance.ts";
import { Nickname, Picture } from "./people.tsx";
import type { Go } from "./places.ts";
import type { Report, ReportPage } from "./reports.ts";
import {
  COMMON_TEXT as C,
  CLOSING_TEXT,
  COMMUNITY_TEXT,
  formatTime,
  JOIN_MODES,
  REPORT_TEXT as R,
  SUBJECT_TEXT as S,
} from "./strings.ts";
import { type Read, useRead } from "./ui.tsx";

/** Longer descriptions are cut: the app shows all of it. */
const MAX_DESCRIPTION = 300;

interface SubjectProps {
  api: AdminApi;
  onNavigate: Go;
  onSessionEnded: () => void;
}

/** What is special about its state, if anything is. */
function stateOf({ state, dissolves_ts, blocked }: KnownCommunity): string | null {
  switch (state) {
    case "dissolved":
      return S.dissolved;
    case "closing":
      return dissolves_ts === undefined
        ? S.closing
        : S.closing + CLOSING_TEXT.line(formatTime(dissolves_ts));
    default:
      return blocked ? S.blocked : null;
  }
}

/** The name of a community, with what is special about its state. */
export function CommunityName({ community }: { community: KnownCommunity }) {
  const state = stateOf(community);
  return (
    <>
      {community.name === undefined ? S.unnamed : <Foreign text={community.name} />}
      {state !== null && (
        <>
          {" "}
          <span class="flag">{state}</span>
        </>
      )}
    </>
  );
}

/** What else there is to know of a community, in a few lines. */
export function CommunityFacts({
  community,
  api,
  onSessionEnded,
}: Omit<SubjectProps, "onNavigate"> & { community: KnownCommunity }) {
  const { description, avatar, owner, join_mode, created_ts, listed } = community;
  const facts = [
    S.members(community.member_count, community.local_member_count),
    join_mode !== undefined && JOIN_MODES[join_mode],
    created_ts !== undefined && S.created(formatTime(created_ts)),
    listed && S.listed,
  ];
  return (
    <>
      <p class="meta">{facts.filter((fact) => fact !== false).join(" · ")}</p>
      {owner !== undefined && <p class="ids">{S.owner(owner)}</p>}
      {description !== undefined && (
        <blockquote>
          <Foreign text={description} most={MAX_DESCRIPTION} />
        </blockquote>
      )}
      {avatar !== undefined && (
        <Picture key={avatar} uri={avatar} api={api} onSessionEnded={onSessionEnded} />
      )}
    </>
  );
}

/** What the community of a report was called and looked like when the report came in. */
export function CommunityThen({
  before,
  reportId,
  ...props
}: Omit<SubjectProps, "onNavigate"> & {
  before: NonNullable<Report["community_before"]>;
  reportId: string;
}) {
  const { name, description, avatar } = before;
  return (
    <div class="then">
      <p>
        {R.communityThen}
        {name !== undefined && <Nickname name={name} />}
      </p>
      {description !== undefined && (
        <blockquote>
          <Foreign text={description} most={MAX_DESCRIPTION} />
        </blockquote>
      )}
      {avatar !== undefined && <Picture uri={avatar} reportId={reportId} {...props} />}
    </div>
  );
}

/**
 * How often an account or a community was reported and dealt with before. ``here``: what the
 * page is about when the operator comes back to it; ``reportOnIt`` when that is a report on
 * this very account or community.
 */
export function Before({
  subject,
  here,
  reportOnIt = false,
  round = 0,
  api,
  onNavigate,
  onSessionEnded,
}: SubjectProps & { subject: string; here: string; reportOnIt?: boolean; round?: number }) {
  const about = new URLSearchParams({ about: subject }).toString();
  const target = new URLSearchParams({ target: subject }).toString();
  const reports = useRead<ReportPage>(api, `/reports?${about}`, onSessionEnded, round);
  const actions = useRead<Listed<Action>>(api, `/actions?${target}`, onSessionEnded, round);
  const only =
    reportOnIt && reports !== null && "value" in reports && reports.value.items.length === 1;
  return (
    <ul class="before">
      <li>
        <span>{S.reports + (only ? S.onlyThis : count(reports))}</span>
        {!only && some(reports) && <Look onClick={() => onNavigate("reports", subject, here)} />}
      </li>
      <li>
        <span>{S.actions + count(actions)}</span>
        {some(actions) && <Look onClick={() => onNavigate("log", subject, here)} />}
      </li>
    </ul>
  );
}

type FirstPage = Read<{ items: unknown[]; next_cursor?: string }>;

const some = (read: FirstPage): boolean =>
  read !== null && "value" in read && read.value.items.length > 0;

function count(read: FirstPage): string {
  if (read === null) {
    return C.loading;
  }
  if ("failed" in read) {
    return S.unavailable;
  }
  const { items, next_cursor } = read.value;
  return items.length === 0 ? S.none : S.count(items.length, next_cursor !== undefined);
}

function Look({ onClick }: { onClick: () => void }) {
  return (
    <button type="button" onClick={onClick}>
      {S.look}
    </button>
  );
}

/** The communities of an account of this server, which stand in the way of deactivating it. */
export function Owned({
  userId,
  api,
  onNavigate,
  onSessionEnded,
}: SubjectProps & { userId: string }) {
  const path = `/accounts/${segment(userId)}/communities`;
  const read = useRead<Listed<KnownCommunity>>(api, path, onSessionEnded);
  return (
    <div class="owned">
      <p>{some(read) ? S.owned : S.owned + count(read)}</p>
      {read !== null && "value" in read && (
        <ul>
          {read.value.items.map((community) => {
            const { space_id, server_name, local } = community;
            return (
              <li key={space_id}>
                <span>
                  <CommunityName community={community} />
                  {!local && C.aside(COMMUNITY_TEXT.createdOn(server_name))}
                </span>
                <Look onClick={() => onNavigate("communities", space_id, userId)} />
              </li>
            );
          })}
        </ul>
      )}
    </div>
  );
}
