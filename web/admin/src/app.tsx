// SPDX-License-Identifier: AGPL-3.0-only
// The frame of the backend: logging in with the link, the session, the pages.

import { useEffect, useState } from "preact/hooks";
import type { AdminApi } from "./api.ts";
import { hrefOf, type PagePath, pageOf } from "./routes.ts";
import { currentSession, logIn, logOut, type Session, takeLinkToken } from "./session.ts";
import { formatTime, NOTICES, type Notice, noticeFor, PAGES, TEXT } from "./strings.ts";

type State =
  | { kind: "checking" }
  | { kind: "signed-out"; notice: Notice | null }
  | { kind: "signed-in"; session: Session };

export interface AppProps {
  api: AdminApi;
  window: Window;
}

export function App({ api, window }: AppProps) {
  const [state, setState] = useState<State>({ kind: "checking" });
  const [page, setPage] = useState<PagePath | null>(pageOf(window.location.pathname));

  useEffect(() => {
    let cancelled = false;
    start(api, window).then((next) => {
      if (!cancelled) {
        setState(next);
      }
    });
    const onPopState = () => setPage(pageOf(window.location.pathname));
    window.addEventListener("popstate", onPopState);
    return () => {
      cancelled = true;
      window.removeEventListener("popstate", onPopState);
    };
  }, [api, window]);

  useEffect(() => {
    if (state.kind !== "signed-in") {
      return;
    }
    // The session ends on the server at expires_ts; show it here too.
    const left = Math.max(0, state.session.expiresTs - Date.now());
    const timer = window.setTimeout(
      () => setState({ kind: "signed-out", notice: "sessionEnded" }),
      Math.min(left, 2 ** 31 - 1),
    );
    return () => window.clearTimeout(timer);
  }, [state, window]);

  const navigate = (to: PagePath) => {
    window.history.pushState(null, "", hrefOf(to));
    setPage(to);
  };

  const onLogOut = async () => {
    try {
      await logOut(api);
      setState({ kind: "signed-out", notice: "loggedOut" });
    } catch (error) {
      setState({ kind: "signed-out", notice: noticeFor(error, "session") });
    }
  };

  if (state.kind === "checking") {
    return <p class="status">{TEXT.checking}</p>;
  }
  if (state.kind === "signed-out") {
    return <SignedOut notice={state.notice} />;
  }
  return (
    <div class="frame">
      <header>
        <h1>{TEXT.title}</h1>
        <p class="who">
          {TEXT.signedInAs(state.session.actor, formatTime(state.session.expiresTs))}
        </p>
        <button type="button" onClick={onLogOut}>
          {TEXT.logOut}
        </button>
      </header>
      <nav>
        <ul>
          {PAGES.map((p) => (
            <li key={p.path}>
              <a
                href={hrefOf(p.path)}
                aria-current={p.path === page ? "page" : undefined}
                onClick={(event) => {
                  event.preventDefault();
                  navigate(p.path);
                }}
              >
                {p.title}
              </a>
            </li>
          ))}
        </ul>
      </nav>
      <main>
        <Page page={page} />
      </main>
    </div>
  );
}

function SignedOut({ notice }: { notice: Notice | null }) {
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
    </main>
  );
}

function Page({ page }: { page: PagePath | null }) {
  const found = PAGES.find((p) => p.path === page);
  if (found === undefined) {
    return <p>{TEXT.notFound}</p>;
  }
  return (
    <section>
      <h2>{found.title}</h2>
      <p>{TEXT.pending}</p>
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
