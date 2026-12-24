// SPDX-License-Identifier: AGPL-3.0-only
// Where the operator is and was: what a page is about comes back with the browser's back
// button, and is neither in the address nor in the browser's history.
import { afterEach, describe, expect, it, vi } from "vitest";
import { Places } from "../src/places.ts";

const REPORT = `r_${"a".repeat(22)}`;
const ALICE = "@alice:hs1.usir.test";
const BOB = "@bob:hs1.usir.test";
const SPACE = `!${"s".repeat(43)}`;

/** The history of a tab, whose first entry another page left (happy-dom has no way back). */
class Tab {
  #entries: { state: unknown; path: string }[];
  #at = 0;

  constructor(path: string) {
    this.#entries = [{ state: null, path }];
  }

  get location() {
    return { pathname: this.#entries[this.#at]?.path };
  }

  readonly history = (() => {
    const tab = this;
    return {
      get state() {
        return tab.#entries[tab.#at]?.state;
      },
      pushState(state: unknown, _title: string, path: string) {
        // As a browser keeps it: a copy, and nothing of what was ahead.
        tab.#entries = [
          ...tab.#entries.slice(0, tab.#at + 1),
          { state: structuredClone(state), path },
        ];
        tab.#at += 1;
      },
    };
  })();

  move(by: number): void {
    this.#at += by;
  }

  /** Everything that the browser would write down. */
  written(): unknown {
    return this.#entries;
  }
}

function start(path = "/admin/reports") {
  const tab = new Tab(path);
  return { tab, places: new Places(tab as unknown as Window) };
}

afterEach(() => {
  vi.useRealTimers();
});

describe("places", () => {
  it("begin at the page of the address, about nothing", () => {
    expect(start().places.current()).toEqual({ entry: 0, page: "reports", about: undefined });
    expect(start("/admin/").places.current().page).toBe("");
    expect(start("/admin/nothing").places.current().page).toBeNull();
  });

  it("come back as they were left, and forwards too", () => {
    const { tab, places } = start();
    const account = places.go("accounts", ALICE, REPORT);
    expect(account).toMatchObject({ page: "accounts", about: ALICE });
    const community = places.go("communities", SPACE);
    expect(community).toMatchObject({ page: "communities", about: SPACE });

    tab.move(-1);
    expect(places.current()).toEqual(account);
    tab.move(-1);
    // What the page led on from: it opened this report after it had begun with the list.
    expect(places.current()).toEqual({ entry: 0, page: "reports", about: REPORT });
    tab.move(2);
    expect(places.current()).toEqual(community);
  });

  it("are about nothing where the operator chose the page from the list", () => {
    const { tab, places } = start();
    places.go("accounts", ALICE);
    const again = places.go("accounts");
    expect(again.about).toBeUndefined();
    tab.move(-1);
    expect(places.current().about).toBe(ALICE);
  });

  it("have one number each, also at the same moment and when the clock goes back", () => {
    vi.useFakeTimers({ now: 1_765_000_000_000 });
    const { tab, places } = start();
    const numbers = [places.go("accounts", ALICE), places.go("accounts", BOB)];
    vi.setSystemTime(1_764_000_000_000);
    numbers.push(places.go("communities"), places.go("log"));
    const entries = numbers.map(({ entry }) => entry);
    expect(new Set(entries).size).toBe(4);
    expect(entries).toEqual([...entries].sort((a, b) => a - b));

    // Another way from an earlier one: what was ahead of it is gone, and so is its subject.
    tab.move(-2);
    expect(places.current().about).toBe(BOB);
    vi.setSystemTime(0);
    expect(places.go("accounts").about).toBeUndefined();
  });

  it("write a page and a number into the browser's history, and no ID", () => {
    vi.useFakeTimers({ now: 1000 });
    const { tab, places } = start();
    places.go("accounts", ALICE, REPORT);
    places.go("communities", SPACE, BOB);
    places.go("media", "mxc://hs1.usir.test/Abc", SPACE);
    expect(tab.written()).toEqual([
      { state: null, path: "/admin/reports" },
      { state: { entry: 1000 }, path: "/admin/accounts" },
      { state: { entry: 1001 }, path: "/admin/communities" },
      { state: { entry: 1002 }, path: "/admin/media" },
    ]);
  });

  it("are forgotten at the end of the session, and when the console is loaded again", () => {
    const { tab, places } = start();
    const { entry } = places.go("accounts", ALICE, REPORT);
    expect(new Places(tab as unknown as Window).current()).toEqual({
      entry,
      page: "accounts",
      about: undefined,
    });
    places.forget();
    expect(places.current()).toEqual({ entry, page: "accounts", about: undefined });
    tab.move(-1);
    expect(places.current().about).toBeUndefined();
  });

  it("take no notice of what another page left in the history", () => {
    const { tab, places } = start();
    for (const state of [{ entry: "7" }, { entry: null }, "entry", 7]) {
      tab.history.pushState(state, "", "/admin/log");
      expect(places.current()).toEqual({ entry: 0, page: "log", about: undefined });
    }
  });
});
