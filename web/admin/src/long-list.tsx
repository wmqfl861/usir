// SPDX-License-Identifier: AGPL-3.0-only
// A list of entries that the server gives whole or a page at a time: the first page once it
// shows and whenever it becomes a list of something else, each further one at the press of a
// button. Whatever is pressed while an answer is on its way, no entry shows twice, none of
// another list comes in, and what was done to an entry meanwhile stays on the page.

import type { ComponentChildren } from "preact";
import { useEffect, useRef, useState } from "preact/hooks";
import { COMMON_TEXT as C } from "./strings.ts";
import { Failure, useFailure } from "./ui.tsx";

interface Page {
  items: readonly unknown[];
  next_cursor?: string;
}

type EntryOf<P extends Page> = P["items"][number];

interface Known<P extends Page> {
  /** The entries read so far; null while the first page is on its way. */
  items: EntryOf<P>[] | null;
  /** Where the next page begins; null when there is none. */
  cursor: string | null;
}

export interface LongList<T> {
  /** The entries read so far; null while the first page is on its way. */
  items: T[] | null;
  /** Whether the server has more of them. */
  unread: boolean;
  /** A page is on its way. */
  reading: boolean;
  /** Why the last page could not be read. */
  failure: string | null;
  keyOf: (item: T) => string;
  readMore: () => void;
  /** Reads the list from the beginning again. */
  reload: () => void;
  /** For what the operator did to an entry: gives the entries as they are now. ``whole`` says
   * that all there are have been read. */
  change: (next: (items: T[], whole: boolean) => T[]) => void;
}

export function useLongList<P extends Page>({
  read,
  of,
  keyOf,
  onSessionEnded,
  noticeOf,
}: {
  /** Reads the page that begins at a cursor, or the first one for null. */
  read: (cursor: string | null) => Promise<P>;
  /** What it is a list of, such as its filters. Once one of them changes, it begins anew. */
  of: readonly unknown[];
  /** What no two entries have in common. */
  keyOf: (item: EntryOf<P>) => string;
  onSessionEnded: () => void;
  noticeOf: (error: unknown) => string;
}): LongList<EntryOf<P>> & {
  /** The last answer that was taken in, for what it says besides the entries. */
  answer: P | null;
} {
  const [{ items, cursor }, setKnown] = useState<Known<P>>({ items: null, cursor: null });
  const [answer, setAnswer] = useState<P | null>(null);
  const [reading, setReading] = useState(false);
  const [round, setRound] = useState(0);
  const { failure, fail, clear } = useFailure(onSessionEnded, noticeOf);
  /** Counts the beginnings: an answer from before the last one stays out. */
  const begun = useRef(0);
  const changes = useRef(0);

  const readFrom = async (from: string | null) => {
    const mine = begun.current;
    const current = () => begun.current === mine;
    setReading(true);
    clear();
    try {
      let page: P;
      let before: number;
      do {
        // What was done while the answer was on its way may not be in it.
        before = changes.current;
        page = await read(from);
      } while (current() && changes.current !== before);
      if (current()) {
        setAnswer(page);
        const { items: more, next_cursor } = page;
        setKnown(({ items }) => ({
          items: [...(items ?? []), ...without(items ?? [], more, keyOf)],
          cursor: next_cursor ?? null,
        }));
        setReading(false);
      }
    } catch (error) {
      if (current()) {
        setKnown((known) => ({ ...known, items: known.items ?? [] }));
        setReading(false);
        fail(error);
      }
    }
  };

  useEffect(() => {
    setKnown({ items: null, cursor: null });
    void readFrom(null);
    return () => {
      begun.current += 1;
    };
  }, [...of, round]);

  return {
    items,
    answer,
    unread: cursor !== null,
    reading,
    failure,
    keyOf,
    readMore: () => void readFrom(cursor),
    reload: () => setRound(round + 1),
    change: (next) => {
      changes.current += 1;
      setKnown((known) =>
        known.items === null
          ? known
          : { ...known, items: next(known.items, known.cursor === null) },
      );
    },
  };
}

/** The entries of ``more`` that are not in ``items``: one that came on top of the list since
 * the last page has moved the others down. */
function without<T>(items: T[], more: readonly T[], keyOf: (item: T) => string): T[] {
  const known = new Set(items.map(keyOf));
  return more.filter((item) => !known.has(keyOf(item)));
}

/** The button that reads a list from the beginning again. */
export function Reload<T>({ list }: { list: LongList<T> }) {
  return (
    <button type="button" onClick={list.reload}>
      {C.reload}
    </button>
  );
}

/** The entries of a list, each shown by ``children``, and the button for more of them. */
export function Entries<T>({
  list: { items, unread, reading, failure, keyOf, readMore },
  none = C.empty,
  children,
}: {
  list: LongList<T>;
  /** What to say when there are none. */
  none?: string;
  children: (item: T) => ComponentChildren;
}) {
  return (
    <>
      {items === null && <p class="state">{C.loading}</p>}
      {items !== null && items.length === 0 && !unread && failure === null && <p>{none}</p>}
      {items !== null && items.length > 0 && (
        <ul class="entries">
          {items.map((item) => (
            <li key={keyOf(item)}>{children(item)}</li>
          ))}
        </ul>
      )}
      {/* Here, as what was pressed is here too: the list may be longer than the window. */}
      <Failure text={failure} />
      {unread && (
        // Not disabled meanwhile: it would lose the focus, and the keyboard its place in the list.
        <button type="button" aria-disabled={reading} onClick={reading ? undefined : readMore}>
          {reading ? C.loading : C.more}
        </button>
      )}
    </>
  );
}
