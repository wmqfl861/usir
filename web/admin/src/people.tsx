// SPDX-License-Identifier: AGPL-3.0-only
// What people see of an account or a community: the name and the picture that it chose
// (Nickname and Picture of admin-governance.yaml). A report can be about nothing else, and
// whoever wrote it knows the other one by their name alone. Both can be others by now, so a
// report keeps what they were.
//
// A name can be made to pass for an ID or for words of this page, so it stands in a box of
// its own, next to the ID that says who it is. A picture may be the very thing that was
// reported: like any file it comes only when the operator asks for it (file-entry.tsx).

import { Fragment } from "preact";
import { useState } from "preact/hooks";
import type { AdminApi } from "./api.ts";
import { FileActions, FileContent } from "./file-entry.tsx";
import { Foreign } from "./foreign.tsx";
import { parseMxc } from "./governance.ts";
import type { Person } from "./reports.ts";
import { FILE_TEXT as F, REPORT_TEXT as R } from "./strings.ts";

interface CallProps {
  /** This server's admin API, which gives the files. */
  api: AdminApi;
  onSessionEnded: () => void;
}

/** The name that somebody gave themselves. */
export function Nickname({ name, most }: { name: string; most?: number }) {
  return (
    <span class="nickname">
      <Foreign text={name} most={most} />
    </span>
  );
}

interface PictureProps extends CallProps {
  uri: string;
  /** Whether its file can be quarantined and deleted here as well. */
  act?: boolean;
  /** The report that keeps it, for one from back then. */
  reportId?: string | undefined;
}

/**
 * The picture of an account or a community. Whoever shows one that can change meanwhile
 * gives its address as the key too: another picture is another thing to look at.
 */
export function Picture({ uri, act = true, reportId, api, onSessionEnded }: PictureProps) {
  const [open, setOpen] = useState(false);
  const target = parseMxc(uri);
  if (target === null) {
    return <p class="hint">{F.badAddress}</p>;
  }
  if (!open) {
    return (
      <p class="actions">
        <button type="button" onClick={() => setOpen(true)}>
          {F.showPicture}
        </button>
      </p>
    );
  }
  const onClose = () => setOpen(false);
  const file = { api, onSessionEnded, target, reportId, keys: null, onClose };
  return (
    <div class="picture">
      {act ? <FileActions {...file} quarantined={null} /> : <FileContent {...file} />}
      <p class="hint">{F.pictureHint}</p>
    </div>
  );
}

/** The people in a report, as they are now and as they were. */
export function People({
  people,
  reportId,
  ...props
}: CallProps & { people: readonly Person[]; reportId: string }) {
  return (
    <div class="people">
      <p>{R.people}</p>
      <ul>
        {people.map(({ user_id, name, avatar, before = [] }) => (
          <Fragment key={user_id}>
            <li>
              <span>
                {name !== undefined && (
                  <>
                    <Nickname name={name} />{" "}
                  </>
                )}
                <span class="ids">
                  <Foreign id text={user_id} />
                </span>
              </span>
              {avatar !== undefined && <Picture key={avatar} uri={avatar} {...props} />}
            </li>
            {before.map((look) => (
              <li key={`${look.avatar} ${look.name}`} class="then">
                <span>
                  {R.backThen}
                  {look.name !== undefined && <Nickname name={look.name} />}
                </span>
                {look.avatar !== undefined && (
                  <Picture uri={look.avatar} reportId={reportId} {...props} />
                )}
              </li>
            ))}
          </Fragment>
        ))}
      </ul>
      {people.some(({ before }) => before !== undefined) && <p class="hint">{R.backThenHint}</p>}
    </div>
  );
}
