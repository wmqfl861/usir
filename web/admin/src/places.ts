// SPDX-License-Identifier: AGPL-3.0-only
// Where the operator is and was in this tab: the page, and what it is about, such as the
// account that a report led to. The address has the page alone, and the entry in the
// browser's history only a number: an account ID in either would stay in the browser when
// the session is over, for others to find, and some browsers copy their history to other
// devices. What a page is about stands here, in memory, and is gone once the session ends
// or the console is loaded again.

import { hrefOf, type PagePath, pageOf } from "./routes.ts";

/** One entry of the tab's history. */
export interface Place {
  /** Tells the entries apart; 0 for one that the console did not make. */
  entry: number;
  /** null for a path that is no page. */
  page: PagePath | null;
  /** The ID of an account, a community or a report, a file's address, a server's name, or
   * what the reports were made for. */
  about?: string | undefined;
}

/**
 * Goes to a page that is ``about`` something. ``here`` is what the page that the operator
 * leaves is to be about when they come back to it.
 */
export type Go = (to: PagePath, about?: string, here?: string) => void;

export class Places {
  readonly #window: Window;
  readonly #about = new Map<number, string>();

  constructor(window: Window) {
    this.#window = window;
  }

  /** The entry that the tab shows. */
  current(): Place {
    const entry = this.#entry();
    return { entry, page: pageOf(this.#window.location.pathname), about: this.#about.get(entry) };
  }

  /** Adds an entry after the current one, and gives it. */
  go(...[to, about, here]: Parameters<Go>): Place {
    const from = this.#entry();
    if (here !== undefined) {
      this.#about.set(from, here);
    }
    // The time, so that it is none of the numbers from before the console was loaded again.
    const entry = Math.max(from + 1, Date.now());
    this.#window.history.pushState({ entry }, "", hrefOf(to));
    this.#about.delete(entry);
    if (about !== undefined) {
      this.#about.set(entry, about);
    }
    return this.current();
  }

  /** For the end of the session. */
  forget(): void {
    this.#about.clear();
  }

  #entry(): number {
    const entry: unknown = this.#window.history.state?.entry;
    return typeof entry === "number" ? entry : 0;
  }
}
