// SPDX-License-Identifier: AGPL-3.0-only
// The frame of the backend: logging in with the link, the session, the pages, and above
// every page the notice that a security update is missing. On the official server it also
// has the directory's pages (directory-pages.tsx), which it shows once the module has
// signed an assertion for this session.

import { useEffect, useState } from "preact/hooks";
import { AccountsPage } from "./account-pages.tsx";
import { AnnouncementsPage } from "./announcement-pages.tsx";
import { type AdminApi, ApiError } from "./api.ts";
import { CommunitiesPage } from "./community-pages.tsx";
import { RetentionPage, SettingsPage, StoragePage } from "./config-pages.tsx";
import { ContactPage } from "./contact-page.tsx";
import type { DirectoryApi } from "./directory.ts";
import { DirectoryPage } from "./directory-pages.tsx";
import { Guard } from "./guard.tsx";
import { InvitesPage } from "./invite-pages.tsx";
import { chooseLanguage, LANG_TAG, LANGUAGE, type Language } from "./language.ts";
import { LogPage } from "./log-page.tsx";
import { MediaPage } from "./media-pages.tsx";
import { OverviewPage } from "./overview-page.tsx";
import { type Go, type Place, Places } from "./places.ts";
import { ReportsPage } from "./report-pages.tsx";
import { hrefOf, isDirectoryPage, type PagePath, titleOf } from "./routes.ts";
import { ServersPage } from "./server-pages.tsx";
import { currentSession, hasLink, logIn, logOut, type Session, takeLinkToken } from "./session.ts";
import {
  DIRECTORY_PAGES,
  DIRECTORY_TEXT,
  formatTime,
  LANG_LABELS,
  NOTICES,
  type Notice,
  noticeFor,
  PAGES,
  TEXT,
} from "./strings.ts";
import { ActionButton, Failure, type Read } from "./ui.tsx";
import { UpdateNotice } from "./update-notice.tsx";
import { type Updates, useUpdates } from "./updates.ts";

/** When to ask again whether this backend manages the directory: so long after the first
 * time without an answer, then twice as long each time, up to the second number. */
export const ASK_AGAIN_MS = 5_000;
export const ASK_AT_LEAST_EVERY_MS = 60_000;

type State =
  | { kind: "checking" }
  | { kind: "signed-out"; notice: Notice | null }
  | { kind: "signed-in"; session: Session };

export interface AppProps {
  api: AdminApi;
  directory: DirectoryApi;
  window: Window;
}

export function App({ api, directory, window }: AppProps) {
  const [state, setState] = useState<State>({ kind: "checking" });
  const [places] = useState(() => new Places(window));
  const [place, setPlace] = useState<Place>(() => places.current());
  /** Whether this backend manages the directory; null while that is being asked. */
  const [hasDirectory, setHasDirectory] = useState<boolean | null>(null);
  /** Whether the list of pages is open where it hides behind a button (styles.css). */
  const [menu, setMenu] = useState(false);
  /** Whether the server did not end the session when it was last asked to. */
  const [stillIn, setStillIn] = useState(false);

  /** Shows a place, and no longer what was open or said at the last one. */
  const show = (next: Place) => {
    setPlace(next);
    setMenu(false);
    setStillIn(false);
  };

  /** What belongs to the session until now goes: the assertion for the directory, and which
   * accounts and communities its pages were about. */
  const leave = (next: State) => {
    directory.forget();
    places.forget();
    show(places.current());
    setHasDirectory(null);
    setState(next);
  };
  const signOut = (notice: Notice) => leave({ kind: "signed-out", notice });

  useEffect(() => {
    let latest = 0;
    const begin = async () => {
      latest += 1;
      const mine = latest;
      const next = await start(api, window);
      if (mine === latest) {
        setState(next);
      }
    };
    void begin();
    // A new link in the tab that the console is open in: only what follows the "#" differs,
    // so the browser does not load the page again.
    const onHashChange = () => {
      if (hasLink(window.location)) {
        leave({ kind: "checking" });
        void begin();
      }
    };
    const onPopState = () => show(places.current());
    window.addEventListener("hashchange", onHashChange);
    window.addEventListener("popstate", onPopState);
    return () => {
      latest += 1;
      window.removeEventListener("hashchange", onHashChange);
      window.removeEventListener("popstate", onPopState);
    };
  }, [api, window]);

  useEffect(() => {
    if (state.kind !== "signed-in") {
      return;
    }
    // The session ends on the server at expires_ts, by the clock there; show it here too.
    const left = Math.max(0, state.session.expiresTs - api.now());
    const timer = window.setTimeout(() => signOut("sessionEnded"), Math.min(left, 2 ** 31 - 1));
    return () => window.clearTimeout(timer);
  }, [api, state, window]);

  const signedIn = state.kind === "signed-in";
  useEffect(() => {
    if (!signedIn) {
      return;
    }
    let cancelled = false;
    let timer: number | undefined;
    const ask = (wait: number): void => {
      directory.available().then(
        (available) => {
          if (!cancelled) {
            setHasDirectory(available);
          }
        },
        (error: unknown) => {
          if (cancelled) {
            return;
          }
          if (error instanceof ApiError && error.needsLogin) {
            signOut("sessionEnded");
            return;
          }
          // Nobody knows, and nothing on the other pages would say that some are missing.
          timer = window.setTimeout(() => ask(Math.min(2 * wait, ASK_AT_LEAST_EVERY_MS)), wait);
        },
      );
    };
    ask(ASK_AGAIN_MS);
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [directory, signedIn]);

  const { updates, readUpdates } = useUpdates(api, signedIn, () => signOut("sessionEnded"));

  const navigate: Go = (to, about, here) => {
    show(places.go(to, about, here));
    window.scrollTo(0, 0);
  };

  const onLogOut = async () => {
    setStillIn(false);
    try {
      await logOut(api);
    } catch {
      // The page cannot take the cookie away itself: whoever opens the console here next is in.
      setStillIn(true);
      return;
    }
    signOut("loggedOut");
  };

  if (state.kind === "checking") {
    return <p class="status">{TEXT.checking}</p>;
  }
  if (state.kind === "signed-out") {
    return <SignedOut notice={state.notice} window={window} />;
  }
  const link = (p: { path: PagePath; title: string }) => (
    <li key={p.path}>
      <a
        href={hrefOf(p.path)}
        aria-current={p.path === place.page ? "page" : undefined}
        onClick={(event) => {
          event.preventDefault();
          navigate(p.path);
        }}
      >
        {p.title}
      </a>
    </li>
  );
  return (
    <div class="frame">
      <header>
        <h1>{TEXT.title}</h1>
        <button
          type="button"
          class="menu"
          aria-expanded={menu}
          aria-controls="pages"
          onClick={() => setMenu(!menu)}
        >
          {TEXT.menu}
        </button>
        <p class="who">
          {TEXT.signedInAs(state.session.actor, formatTime(state.session.expiresTs))}
        </p>
        <LanguageButton window={window} />
        <ActionButton label={TEXT.logOut} onPress={onLogOut} />
      </header>
      <nav id="pages" class={menu ? "open" : undefined}>
        <ul>{PAGES.map(link)}</ul>
        {hasDirectory === true && (
          <section aria-label={DIRECTORY_TEXT.group}>
            <h2>{DIRECTORY_TEXT.group}</h2>
            <ul>{DIRECTORY_PAGES.map(link)}</ul>
          </section>
        )}
      </nav>
      <main>
        {stillIn && <Failure text={TEXT.stillSignedIn(formatTime(state.session.expiresTs))} />}
        <UpdateNotice updates={updates} />
        {/* Each entry of the history begins its page anew, about what it is about. */}
        <Guard key={place.entry}>
          <Page
            page={place.page}
            about={place.about}
            api={api}
            updates={updates}
            readUpdates={readUpdates}
            hasDirectory={hasDirectory}
            directory={directory}
            onSessionEnded={() => signOut("sessionEnded")}
            onAllEnded={() => signOut("allEnded")}
            onNavigate={navigate}
          />
        </Guard>
      </main>
    </div>
  );
}

/** Changes to the other language, which it names in that language's own words. */
function LanguageButton({ window }: { window: Window }) {
  const other: Language = LANGUAGE === "zh" ? "en" : "zh";
  return (
    <button
      type="button"
      class="language"
      lang={LANG_TAG[other]}
      onClick={() => chooseLanguage(other, window)}
    >
      {LANG_LABELS[other]}
    </button>
  );
}

function SignedOut({ notice, window }: { notice: Notice | null; window: Window }) {
  return (
    <main class="signed-out">
      <h1>{TEXT.title}</h1>
      {notice !== null && (
        <p class="notice" role="alert">
          {NOTICES[notice]}
        </p>
      )}
      <h2>{TEXT.signedOutTitle}</h2>
      <p>{TEXT.signedOutBody}</p>
      <p>
        <LanguageButton window={window} />
      </p>
    </main>
  );
}

function Page({
  page,
  about,
  api,
  updates,
  readUpdates,
  hasDirectory,
  directory,
  onSessionEnded,
  onAllEnded,
  onNavigate,
}: {
  page: PagePath | null;
  about: string | undefined;
  api: AdminApi;
  updates: Read<Updates>;
  readUpdates: () => void;
  hasDirectory: boolean | null;
  directory: DirectoryApi;
  onSessionEnded: () => void;
  onAllEnded: () => void;
  onNavigate: Go;
}) {
  const title = titleOf(page);
  if (page === null || title === null) {
    return <p>{TEXT.notFound}</p>;
  }
  const props = { api, onSessionEnded };
  const subject = { ...props, about, onNavigate };
  if (isDirectoryPage(page)) {
    return (
      <section>
        <h2>{title}</h2>
        {hasDirectory === null && <p class="state">{DIRECTORY_TEXT.checking}</p>}
        {hasDirectory === false && <p>{DIRECTORY_TEXT.noDirectory}</p>}
        {hasDirectory === true && <DirectoryPage page={page} directory={directory} {...subject} />}
      </section>
    );
  }
  return (
    <section>
      <h2>{title}</h2>
      {page === "" && (
        <OverviewPage
          {...props}
          directory={directory}
          hasDirectory={hasDirectory}
          updates={updates}
          readUpdates={readUpdates}
          onAllEnded={onAllEnded}
          onNavigate={onNavigate}
        />
      )}
      {page === "reports" && <ReportsPage {...subject} />}
      {page === "accounts" && <AccountsPage {...subject} />}
      {page === "communities" && (
        <CommunitiesPage {...subject} directory={directory} hasDirectory={hasDirectory} />
      )}
      {page === "media" && <MediaPage {...props} about={about} />}
      {page === "servers" && <ServersPage {...props} about={about} />}
      {page === "announcements" && <AnnouncementsPage {...props} />}
      {page === "contact" && <ContactPage {...props} />}
      {page === "invites" && <InvitesPage {...props} />}
      {page === "retention" && <RetentionPage {...props} />}
      {page === "storage" && <StoragePage {...props} />}
      {page === "settings" && <SettingsPage {...props} />}
      {page === "log" && <LogPage {...subject} />}
    </section>
  );
}

/** The first state: exchange a login link if the address has one, then ask for the session. */
async function start(api: AdminApi, window: Window): Promise<State> {
  const token = takeLinkToken(window.location, window.history);
  if (token === "") {
    return { kind: "signed-out", notice: "linkInvalid" };
  }
  if (token !== null) {
    try {
      await logIn(api, token);
    } catch (error) {
      return { kind: "signed-out", notice: noticeFor(error, "login") };
    }
  }
  try {
    const session = await currentSession(api);
    return session === null ? { kind: "signed-out", notice: null } : { kind: "signed-in", session };
  } catch (error) {
    return { kind: "signed-out", notice: noticeFor(error, "session") };
  }
}
